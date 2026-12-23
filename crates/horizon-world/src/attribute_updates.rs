//! Consequences of LivingEntity attribute changes, preserving virtual call order.
//!
//! Live in production: `src/server.rs` SetAttribute arm ->
//! `Player::on_attribute_updated` (`src/player.rs`) ->
//! `live_attribute_updates::bedrock_refresh` -> `bedrock_updated`
//! here; output effects are the clamped health/absorption fields,
//! refreshed `dimensions` (sent as WIDTH/HEIGHT/SCALE actor data),
//! and the state-only `waypoint_tracked` flag (Bedrock 1.21.50 has
//! no locator-bar packet). No local duplicate: classification is
//! owned by `bedrock_kind` below, clamping by `living_health`.
use crate::living_health::{self, HealthWorld};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatedAttribute {
    MaxHealth,
    MaxAbsorption,
    Scale,
    WaypointRange,
    Other,
}
pub trait UpdateWorld<H>: HealthWorld {
    type Level: Copy;
    type Manager: Copy;
    type Attributes: Copy;
    fn attribute_kind(&self, attribute: &H) -> UpdatedAttribute;
    fn absorption(&mut self) -> Result<f32, Self::Error>;
    /// Virtual `setAbsorptionAmount` dispatch, mirroring
    /// `HealthWorld::dispatch_set_health`: Horizon's
    /// max-absorption consequence calls the virtual method, so a
    /// subclass override must observe (and may replace) the
    /// clamp instead of the base body running unconditionally.
    /// The default is the base `LivingEntity` body.
    fn dispatch_set_absorption(&mut self, value: f32) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        living_health::set_absorption(self, value)
    }
    fn refresh_dimensions(&mut self) -> Result<(), Self::Error>;
    fn level(&mut self) -> Result<Self::Level, Self::Error>;
    fn is_server_level(&self, level: Self::Level) -> bool;
    fn waypoint_manager(&mut self, level: Self::Level) -> Result<Self::Manager, Self::Error>;
    /// Direct attributes field, read after obtaining the waypoint manager.
    fn attributes_field(&self) -> Self::Attributes;
    fn attribute_value_in(
        &mut self,
        attributes: Self::Attributes,
        attribute: H,
    ) -> Result<f64, Self::Error>;
    fn track_waypoint(&mut self, manager: Self::Manager, track: bool) -> Result<(), Self::Error>;
}
pub fn updated<H, W: UpdateWorld<H>>(world: &mut W, attribute: H) -> Result<(), W::Error> {
    let kind = world.attribute_kind(&attribute);
    updated_kind(world, attribute, kind)
}

/// The single dispatch body, with the classification supplied by
/// the caller: `bedrock_updated` already classified the name for
/// its f64 absorption/health corrections, and classifying again
/// here (and again for the health check) repeated the
/// classification three times per update.
fn updated_kind<H, W: UpdateWorld<H>>(
    world: &mut W,
    attribute: H,
    kind: UpdatedAttribute,
) -> Result<(), W::Error> {
    match kind {
        UpdatedAttribute::MaxHealth => {
            // Horizon evaluates getHealth() before getMaxHealth(),
            // and compares the float health against the double
            // maximum (Java widens the float, it does not narrow
            // the maximum): narrowing first rounds a maximum just
            // below health up to health and skips the setHealth
            // dispatch entirely.
            let health = world.health()?;
            let maximum = world.max_health_attribute()?;
            if f64::from(health) > maximum {
                world.dispatch_set_health(maximum as f32)?;
            }
        }
        UpdatedAttribute::MaxAbsorption => {
            // Same widening as max health: float absorption
            // against the double maximum, narrowed only for the
            // setAbsorptionAmount argument.
            let absorption = world.absorption()?;
            let maximum = world.max_absorption_attribute()?;
            if f64::from(absorption) > maximum {
                world.dispatch_set_absorption(maximum as f32)?;
            }
        }
        UpdatedAttribute::Scale => world.refresh_dimensions()?,
        UpdatedAttribute::WaypointRange => {
            let level = world.level()?;
            if world.is_server_level(level) {
                let manager = world.waypoint_manager(level)?;
                let attributes = world.attributes_field();
                let range = world.attribute_value_in(attributes, attribute)?;
                world.track_waypoint(manager, range > 0.0)?;
            }
        }
        UpdatedAttribute::Other => {}
    }
    Ok(())
}

/// Single owner of Bedrock update-dispatch classification: match
/// the enumerated spellings below instead of stripping any
/// namespace. Horizon's short name, its `minecraft:` form, and
/// the Bedrock wire aliases (`minecraft:health`,
/// `minecraft:absorption`) classify, case-insensitively, while a
/// foreign namespace (`custom:max_health`) is a different attribute
/// and must not trigger consequences. Callers canonicalizing pending
/// names must go through this, never a local suffix match, or the
/// foreign-namespace guard is bypassed before dispatch.
pub fn bedrock_kind(name: &str) -> UpdatedAttribute {
    // Fast path for the exact canonical spellings of the four
    // consequence attributes (short name, `minecraft:` form,
    // empty-namespace form, and the bare/namespaced Bedrock wire
    // aliases for health/absorption): resolving these through
    // `bedrock_player_attribute` allocated a lowercased copy of
    // the name and linearly scanned the player-attribute table
    // on every update. The second tier answers the same
    // spellings in any ASCII case (the table lookup is
    // case-insensitive, so `MINECRAFT:ABSORPTION` classified
    // only after that allocation and scan): dispatching on
    // length first means a name pays at most the one or two
    // same-length `eq_ignore_ascii_case` comparisons, and a
    // name whose length matches no canonical spelling pays
    // none. Every other spelling (foreign or double namespace,
    // unrelated attribute) is `Other` outright: the spellings
    // below are exactly the ones the player-attribute table
    // resolves to these rows, so falling through to that lookup
    // could only ever answer `Other`, after paying its
    // lowercased-copy allocation and linear scan on every
    // unrelated update (e.g. `movement_speed`). If the table
    // ever gains a new alias for one of these rows, its
    // spelling must be added here.
    match name {
        "max_health" | "minecraft:max_health" | ":max_health" | "health"
        | "minecraft:health" | ":health" => return UpdatedAttribute::MaxHealth,
        "max_absorption" | "minecraft:max_absorption" | ":max_absorption"
        | "absorption" | "minecraft:absorption" | ":absorption" => {
            return UpdatedAttribute::MaxAbsorption;
        }
        "scale" | "minecraft:scale" | ":scale" => return UpdatedAttribute::Scale,
        "waypoint_transmit_range" | "minecraft:waypoint_transmit_range"
        | ":waypoint_transmit_range" => return UpdatedAttribute::WaypointRange,
        _ => {}
    }
    let insensitive = match name.len() {
        5 if name.eq_ignore_ascii_case("scale") => Some(UpdatedAttribute::Scale),
        6 if name.eq_ignore_ascii_case("health") => Some(UpdatedAttribute::MaxHealth),
        6 if name.eq_ignore_ascii_case(":scale") => Some(UpdatedAttribute::Scale),
        7 if name.eq_ignore_ascii_case(":health") => Some(UpdatedAttribute::MaxHealth),
        10 if name.eq_ignore_ascii_case("max_health") => {
            Some(UpdatedAttribute::MaxHealth)
        }
        10 if name.eq_ignore_ascii_case("absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        11 if name.eq_ignore_ascii_case(":max_health") => {
            Some(UpdatedAttribute::MaxHealth)
        }
        11 if name.eq_ignore_ascii_case(":absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        14 if name.eq_ignore_ascii_case("max_absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        15 if name.eq_ignore_ascii_case(":max_absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        15 if name.eq_ignore_ascii_case("minecraft:scale") => {
            Some(UpdatedAttribute::Scale)
        }
        16 if name.eq_ignore_ascii_case("minecraft:health") => {
            Some(UpdatedAttribute::MaxHealth)
        }
        20 if name.eq_ignore_ascii_case("minecraft:max_health") => {
            Some(UpdatedAttribute::MaxHealth)
        }
        20 if name.eq_ignore_ascii_case("minecraft:absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        23 if name.eq_ignore_ascii_case("waypoint_transmit_range") => {
            Some(UpdatedAttribute::WaypointRange)
        }
        24 if name.eq_ignore_ascii_case("minecraft:max_absorption") => {
            Some(UpdatedAttribute::MaxAbsorption)
        }
        24 if name.eq_ignore_ascii_case(":waypoint_transmit_range") => {
            Some(UpdatedAttribute::WaypointRange)
        }
        33 if name.eq_ignore_ascii_case("minecraft:waypoint_transmit_range") => {
            Some(UpdatedAttribute::WaypointRange)
        }
        _ => None,
    };
    insensitive.unwrap_or(UpdatedAttribute::Other)
}

/// Bedrock harmonization of Horizon's `LivingEntity.onAttributeUpdated`
/// dispatch over the live player fields. The caller has already stored
/// the new attribute value (Horizon's AttributeMap does the same before
/// notifying); this adapter only carries the consequences: health and
/// absorption clamp down to a lowered maximum, scale refreshes the
/// stored entity dimensions (vanilla `refreshDimensions`: pose dims
/// scaled by the scale attribute, here the standing 0.6 x 1.8 player
/// box the pose heights derive from), and a positive waypoint transmit
/// range marks the entity tracked. Bedrock 1.21.50 has no locator-bar
/// waypoint packet, so tracking is state-only on this boundary.
pub struct BedrockAttributeUpdate<'a> {
    pub health: &'a mut f32,
    pub absorption: &'a mut f64,
    pub max_health: f64,
    pub max_absorption: f64,
    pub scale: f64,
    pub waypoint_range: f64,
    /// Stored (width, height), refreshed only on a scale update.
    pub dimensions: &'a mut (f64, f64),
    pub waypoint_tracked: &'a mut bool,
}

impl HealthWorld for BedrockAttributeUpdate<'_> {
    type Error = std::convert::Infallible;
    type Data = ();
    fn health(&mut self) -> Result<f32, Self::Error> {
        Ok(*self.health)
    }
    fn health_data(&self) -> Self::Data {}
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(self.max_health)
    }
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(self.max_absorption)
    }
    fn store_health(&mut self, _data: Self::Data, value: f32) -> Result<(), Self::Error> {
        *self.health = value;
        Ok(())
    }
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
        *self.absorption = value as f64;
        Ok(())
    }
    fn dead_flag(&self) -> bool {
        *self.health <= 0.0
    }
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
        living_health::set_health(self, value)
    }
}

impl UpdateWorld<&str> for BedrockAttributeUpdate<'_> {
    type Level = ();
    type Manager = ();
    type Attributes = ();
    fn attribute_kind(&self, attribute: &&str) -> UpdatedAttribute {
        bedrock_kind(attribute)
    }
    fn absorption(&mut self) -> Result<f32, Self::Error> {
        Ok(*self.absorption as f32)
    }
    fn refresh_dimensions(&mut self) -> Result<(), Self::Error> {
        // Vanilla scale attribute range is 0.0625..=16; sanitize a
        // corrupt override exactly as Horizon's ranged attributes
        // do (`attributes::Definition::sanitize`): NaN and anything
        // below the minimum (including -infinity) take the minimum,
        // +infinity takes the maximum. Resetting non-finite values
        // to 1.0 instead would silently un-scale the entity.
        let scale = if self.scale.is_nan() || self.scale < 0.0625 {
            0.0625
        } else {
            self.scale.min(16.0)
        };
        *self.dimensions = (0.6 * scale, 1.8 * scale);
        Ok(())
    }
    fn level(&mut self) -> Result<Self::Level, Self::Error> {
        Ok(())
    }
    fn is_server_level(&self, _level: Self::Level) -> bool {
        true
    }
    fn waypoint_manager(
        &mut self,
        _level: Self::Level,
    ) -> Result<Self::Manager, Self::Error> {
        Ok(())
    }
    fn attributes_field(&self) -> Self::Attributes {}
    fn attribute_value_in(
        &mut self,
        _attributes: Self::Attributes,
        _attribute: &str,
    ) -> Result<f64, Self::Error> {
        Ok(self.waypoint_range)
    }
    fn track_waypoint(
        &mut self,
        _manager: Self::Manager,
        track: bool,
    ) -> Result<(), Self::Error> {
        *self.waypoint_tracked = track;
        Ok(())
    }
}

/// Production entry: run Horizon's updated-attribute consequences for
/// one already-stored Bedrock attribute change by short, namespaced,
/// or Bedrock wire name (`max_health`, `minecraft:health`,
/// `minecraft:scale`, ...).
pub fn bedrock_updated(name: &str, world: &mut BedrockAttributeUpdate<'_>) {
    // Absorption is handled in f64 here, not through the generic
    // float dispatch: this adapter stores absorption and its
    // maximum as f64, and narrowing either to f32 corrupts the
    // clamp in both directions. Narrowing can round absorption
    // down to the maximum and skip the clamp (2.0000000001
    // against a 2.0 maximum), overflow a maximum beyond f32
    // range to infinity so the clamp stores infinity, or round
    // absorption up past a maximum it is actually below
    // (2.9999999999 under 2.99999999995, or any finite absorption
    // beyond f32 range under a still larger maximum), firing a
    // dispatch that inflates absorption up to the maximum.
    // Horizon's consequence is only "clamp down to a lowered
    // maximum", so apply exactly that to the stored f64 fields:
    // at or below the maximum absorption is untouched, above it
    // stores the maximum, and a negative maximum stores 0, as
    // `setAbsorptionAmount`'s lower clamp does (a -0.0 maximum,
    // or a negative maximum that narrows to -0.0, stores -0.0,
    // matching `Mth.clamp` and the health clamp below).
    // Classification goes
    // through `bedrock_kind`, so a foreign namespace still does
    // nothing, and a NaN maximum or absorption compares false
    // and is left untouched, matching the generic dispatch.
    // Classify once and reuse for the dispatch and the health
    // correction below instead of re-matching the name.
    let kind = bedrock_kind(name);
    if kind == UpdatedAttribute::MaxAbsorption {
        if *world.absorption > world.max_absorption {
            *world.absorption = if world.max_absorption < 0.0 {
                // A negative maximum that narrows to -0.0
                // stores -0.0 (see above); one that narrows
                // below zero still lower-clamps to +0.0.
                if world.max_absorption as f32 == 0.0 {
                    -0.0
                } else {
                    0.0
                }
            } else {
                world.max_absorption
            };
        }
        return;
    }
    // No kind needs the generic dispatch on this concrete
    // adapter. For max health it is dead work: at or below the
    // maximum its comparison fires no dispatch, and above the
    // maximum the dispatch's only effect here (`set_health`
    // clamping into `store_health`, a plain field assignment)
    // is unconditionally overwritten by the f64 correction
    // below, which keys on the same excess. Running it anyway
    // paid the trait dispatch, the float clamp, and a dead
    // store on every max-health update -- and could store a
    // wrong intermediate (a tiny positive maximum narrows to
    // 0.0) that only the correction repaired. Scale and
    // waypoint likewise paid the generic sequence (level,
    // server check, manager, attributes field, value lookup)
    // whose every step is a dummy on this adapter: the level
    // is always a server level and the looked-up value is
    // always `waypoint_range`, so the consequences are the
    // direct field writes below. `Other` is a no-op. One
    // match on the already-classified kind replaces the
    // dispatch call plus the second kind comparison the
    // health correction used to re-pay.
    match kind {
        UpdatedAttribute::Scale => {
            let _ = world.refresh_dimensions();
            return;
        }
        UpdatedAttribute::WaypointRange => {
            *world.waypoint_tracked = world.waypoint_range > 0.0;
            return;
        }
        UpdatedAttribute::MaxHealth => {}
        _ => return,
    }
    let health_before = *world.health;
    // The narrowing hazard on the health side: a maximum just
    // below the stored health (9.9999999 under 10.0) narrows up
    // to that health, so storing the narrowed maximum would
    // leave health strictly above the lowered maximum; a
    // maximum beyond f32 range narrows to infinity, so an
    // infinite health would clamp to infinity instead of down.
    // Apply the clamp against the f64 maximum, storing the
    // largest f32 that does not exceed it. A NaN maximum or
    // health compares false and is left untouched, as above.
    if f64::from(health_before) > world.max_health {
        let narrowed = world.max_health as f32;
        let clamped = if narrowed == 0.0 && world.max_health < 0.0 {
            // A negative maximum that narrows to -0.0 stores
            // -0.0, as `Mth.clamp` does for a -0.0 maximum;
            // stepping down from -0.0 and lower-clamping would
            // flip it to +0.0.
            narrowed
        } else if f64::from(narrowed) > world.max_health {
            narrowed.next_down()
        } else {
            narrowed
        };
        // A negative maximum stores 0 (setHealth's lower clamp);
        // a -0.0 maximum keeps its sign, as `Mth.clamp` does. A
        // tiny positive maximum saturates to the smallest
        // positive subnormal instead of 0, matching
        // `living_health`'s bound saturation: narrowing it to
        // 0.0 (or stepping down to 0.0 from the smallest
        // subnormal) would kill a living entity whose maximum
        // is still positive.
        *world.health = if clamped < 0.0 {
            0.0
        } else if clamped == 0.0 && world.max_health > 0.0 {
            f32::from_bits(1)
        } else {
            clamped
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(
        name: &str,
        health: &mut f32,
        absorption: &mut f64,
        dimensions: &mut (f64, f64),
        tracked: &mut bool,
    ) {
        let mut world = BedrockAttributeUpdate {
            health,
            absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 2.0,
            waypoint_range: 32.0,
            dimensions,
            waypoint_tracked: tracked,
        };
        bedrock_updated(name, &mut world);
    }

    #[test]
    fn bedrock_consequences_clamp_refresh_and_track() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        run("max_health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(health, 10.0);
        run("minecraft:max_absorption", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0);
        run("scale", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(dimensions, (1.2, 3.6));
        run("waypoint_transmit_range", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert!(tracked);
        run("movement_speed", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!((health, absorption), (10.0, 2.0));
    }

    #[test]
    fn bedrock_wire_aliases_classify_and_foreign_namespace_does_not() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        // A foreign namespace is a different attribute: no clamp,
        // no dimension refresh, even though the path matches.
        run("custom:max_health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        run("custom:scale", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(health, 20.0);
        assert_eq!(dimensions, (0.6, 1.8));
        // Bedrock wire aliases classify as Horizon's attributes.
        run("minecraft:health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(health, 10.0);
        run("MINECRAFT:ABSORPTION", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0);
        // The shared classifier callers canonicalize through agrees:
        // foreign namespaces and double namespaces never classify.
        assert_eq!(bedrock_kind("custom:health"), UpdatedAttribute::Other);
        assert_eq!(bedrock_kind("custom:scale"), UpdatedAttribute::Other);
        assert_eq!(
            bedrock_kind("minecraft:minecraft:scale"),
            UpdatedAttribute::Other
        );
        assert_eq!(bedrock_kind("minecraft:health"), UpdatedAttribute::MaxHealth);
    }

    #[test]
    fn maximum_just_below_health_still_dispatches_clamp() {
        // 9.9999999 narrows to 10.0f32; comparing after narrowing
        // would see 10.0 > 10.0 and skip the dispatch. Horizon
        // widens the float health to double against the double
        // maximum, so setHealth fires. A counting world observes
        // the dispatch the stored-fields adapter cannot.
        #[derive(Default)]
        struct Counting {
            dispatches: u32,
            stored_absorption: Option<f32>,
        }
        impl HealthWorld for Counting {
            type Error = std::convert::Infallible;
            type Data = ();
            fn health(&mut self) -> Result<f32, Self::Error> { Ok(10.0) }
            fn health_data(&self) -> Self::Data {}
            fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
                Ok(9.9999999)
            }
            fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
                Ok(1.99999999)
            }
            fn store_health(&mut self, _d: Self::Data, _v: f32)
                -> Result<(), Self::Error> { Ok(()) }
            fn store_absorption(&mut self, v: f32) -> Result<(), Self::Error> {
                self.stored_absorption = Some(v);
                Ok(())
            }
            fn dead_flag(&self) -> bool { false }
            fn dispatch_set_health(&mut self, _v: f32)
                -> Result<(), Self::Error> {
                self.dispatches += 1;
                Ok(())
            }
        }
        impl UpdateWorld<&str> for Counting {
            type Level = ();
            type Manager = ();
            type Attributes = ();
            fn attribute_kind(&self, a: &&str) -> UpdatedAttribute {
                bedrock_kind(a)
            }
            fn absorption(&mut self) -> Result<f32, Self::Error> { Ok(2.0) }
            fn refresh_dimensions(&mut self) -> Result<(), Self::Error> { Ok(()) }
            fn level(&mut self) -> Result<Self::Level, Self::Error> { Ok(()) }
            fn is_server_level(&self, _l: Self::Level) -> bool { true }
            fn waypoint_manager(&mut self, _l: Self::Level)
                -> Result<Self::Manager, Self::Error> { Ok(()) }
            fn attributes_field(&self) -> Self::Attributes {}
            fn attribute_value_in(&mut self, _a: Self::Attributes, _at: &str)
                -> Result<f64, Self::Error> { Ok(0.0) }
            fn track_waypoint(&mut self, _m: Self::Manager, _t: bool)
                -> Result<(), Self::Error> { Ok(()) }
        }
        let mut world = Counting::default();
        updated(&mut world, "max_health").unwrap();
        updated(&mut world, "max_absorption").unwrap();
        assert_eq!(world.dispatches, 1);
        assert_eq!(world.stored_absorption, Some(2.0));
    }

    #[test]
    fn bedrock_absorption_clamp_uses_the_f64_fields() {
        // 2.0000000001 narrows to 2.0f32, so the float dispatch
        // alone sees no excess over the 2.0 maximum and skips the
        // clamp; the stored f64 must still come down to it.
        let (mut health, mut absorption) = (20.0f32, 2.0000000001f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        run("custom:max_absorption", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0000000001);
        run("max_absorption", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0);
        // A maximum beyond f32 range narrows to infinity in the
        // float dispatch; the clamp must store the f64 maximum,
        // not infinity.
        let (mut health, mut absorption) = (20.0f32, 2.0e300f64);
        let mut dimensions = (0.6, 1.8);
        let mut tracked = false;
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 20.0,
            max_absorption: 1.0e300,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        bedrock_updated("minecraft:absorption", &mut world);
        assert_eq!(absorption, 1.0e300);
    }

    #[test]
    fn bedrock_absorption_below_the_maximum_is_never_inflated() {
        // Absorption below the maximum must be untouched even
        // when narrowing it to f32 would round it up past the
        // maximum or overflow it to infinity: the float dispatch
        // alone fired in both cases and stored the maximum,
        // raising absorption on an update that should not change
        // it.
        for (before, maximum) in [
            (2.9999999999f64, 2.99999999995f64),
            (3.5e38, 4.0e38),
        ] {
            let (mut health, mut absorption) = (20.0f32, before);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: 20.0,
                max_absorption: maximum,
                scale: 1.0,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("max_absorption", &mut world);
            assert_eq!(absorption, before);
        }
        // A -0.0 maximum stores -0.0, matching `Mth.clamp`, not
        // the +0.0 a plain `.max(0.0)` would produce. A negative
        // maximum that narrows to -0.0 (-1.0e-320) does the
        // same, as the health clamp already did; the plain
        // negative-maximum branch flipped it to +0.0. A negative
        // maximum that narrows below zero still lower-clamps
        // to +0.0.
        for (maximum, expected) in [
            (-0.0f64, -0.0f64),
            (-1.0e-320, -0.0),
            (-1.0e-45, 0.0),
            (-5.0, 0.0),
        ] {
            let (mut health, mut absorption) = (20.0f32, 5.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: 20.0,
                max_absorption: maximum,
                scale: 1.0,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("max_absorption", &mut world);
            assert_eq!(
                absorption.to_bits(),
                expected.to_bits(),
                "maximum {maximum}"
            );
        }
    }

    #[test]
    fn bedrock_health_clamp_never_stays_above_the_f64_maximum() {
        // 9.9999999 narrows to 10.0f32, so the float dispatch
        // alone stores the current health back unchanged, above
        // the lowered maximum; the stored f32 must come down to
        // the largest value that does not exceed it.
        let (mut health, mut absorption) = (10.0f32, 0.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 9.9999999,
            max_absorption: 0.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        bedrock_updated("custom:max_health", &mut world);
        assert_eq!(*world.health, 10.0);
        bedrock_updated("max_health", &mut world);
        assert_eq!(health, 10.0f32.next_down());
        assert!(f64::from(health) <= 9.9999999);
        // A maximum beyond f32 range narrows to infinity in the
        // float dispatch; an infinite health must clamp to the
        // largest finite f32, not stay infinite.
        let (mut health, mut absorption) = (f32::INFINITY, 0.0f64);
        let mut dimensions = (0.6, 1.8);
        let mut tracked = false;
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 1.0e300,
            max_absorption: 0.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        bedrock_updated("minecraft:health", &mut world);
        assert_eq!(health, f32::MAX);
    }

    #[test]
    fn bedrock_tiny_positive_max_health_never_kills() {
        // A positive maximum below the smallest f32 subnormal
        // narrows to 0.0 in the float dispatch, which stored 0
        // and killed the entity even though the maximum is
        // still positive; `living_health` saturates such a
        // bound to the smallest positive subnormal, and this
        // route must not defeat that by narrowing the dispatch
        // argument first. A maximum between 0 and that
        // subnormal (1.0e-45) hit the same death by stepping
        // down from the subnormal to 0.0.
        for maximum in [1.0e-320, 1.0e-45] {
            let (mut health, mut absorption) = (10.0f32, 0.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: maximum,
                max_absorption: 0.0,
                scale: 1.0,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("max_health", &mut world);
            assert_eq!(health, f32::from_bits(1), "maximum {maximum}");
        }
        // Already-dead health at/below a tiny positive maximum
        // is not resurrected: no excess, no dispatch, no store.
        let (mut health, mut absorption) = (0.0f32, 0.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 1.0e-320,
            max_absorption: 0.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        bedrock_updated("max_health", &mut world);
        assert_eq!(health, 0.0);
        // A negative maximum that narrows to -0.0 stores -0.0,
        // matching `Mth.clamp`, not the +0.0 the step-down plus
        // lower clamp produced.
        let (mut health, mut absorption) = (10.0f32, 0.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: -1.0e-320,
            max_absorption: 0.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        bedrock_updated("max_health", &mut world);
        assert_eq!(health.to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn bedrock_scale_refresh_sanitizes_like_a_ranged_attribute() {
        // Horizon's ranged-attribute sanitize sends NaN and
        // below-minimum values to the minimum and above-maximum
        // values to the maximum; the scale range is 0.0625..=16,
        // so non-finite overrides must not reset dimensions to the
        // unscaled 0.6 x 1.8 box.
        for (scale, expected) in [
            (f64::NAN, (0.6 * 0.0625, 1.8 * 0.0625)),
            (f64::NEG_INFINITY, (0.6 * 0.0625, 1.8 * 0.0625)),
            (0.0, (0.6 * 0.0625, 1.8 * 0.0625)),
            (f64::INFINITY, (0.6 * 16.0, 1.8 * 16.0)),
            (100.0, (0.6 * 16.0, 1.8 * 16.0)),
        ] {
            let (mut health, mut absorption) = (20.0f32, 0.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: 20.0,
                max_absorption: 0.0,
                scale,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("scale", &mut world);
            assert_eq!(dimensions, expected, "scale {scale}");
        }
    }

    #[test]
    fn max_absorption_consequence_uses_virtual_dispatch() {
        // Horizon calls the virtual `setAbsorptionAmount`, as it
        // calls virtual `setHealth` for max health; running the
        // base body directly bypassed any subclass override.
        // An overriding world must receive the narrowed maximum
        // through dispatch and see no direct base store.
        #[derive(Default)]
        struct Overriding {
            dispatched: Option<f32>,
            stored_absorption: Option<f32>,
        }
        impl HealthWorld for Overriding {
            type Error = std::convert::Infallible;
            type Data = ();
            fn health(&mut self) -> Result<f32, Self::Error> { Ok(10.0) }
            fn health_data(&self) -> Self::Data {}
            fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
                Ok(20.0)
            }
            fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
                Ok(1.99999999)
            }
            fn store_health(&mut self, _d: Self::Data, _v: f32)
                -> Result<(), Self::Error> { Ok(()) }
            fn store_absorption(&mut self, v: f32) -> Result<(), Self::Error> {
                self.stored_absorption = Some(v);
                Ok(())
            }
            fn dead_flag(&self) -> bool { false }
            fn dispatch_set_health(&mut self, _v: f32)
                -> Result<(), Self::Error> { Ok(()) }
        }
        impl UpdateWorld<&str> for Overriding {
            type Level = ();
            type Manager = ();
            type Attributes = ();
            fn attribute_kind(&self, a: &&str) -> UpdatedAttribute {
                bedrock_kind(a)
            }
            fn absorption(&mut self) -> Result<f32, Self::Error> { Ok(2.0) }
            fn dispatch_set_absorption(&mut self, v: f32)
                -> Result<(), Self::Error> {
                self.dispatched = Some(v);
                Ok(())
            }
            fn refresh_dimensions(&mut self) -> Result<(), Self::Error> { Ok(()) }
            fn level(&mut self) -> Result<Self::Level, Self::Error> { Ok(()) }
            fn is_server_level(&self, _l: Self::Level) -> bool { true }
            fn waypoint_manager(&mut self, _l: Self::Level)
                -> Result<Self::Manager, Self::Error> { Ok(()) }
            fn attributes_field(&self) -> Self::Attributes {}
            fn attribute_value_in(&mut self, _a: Self::Attributes, _at: &str)
                -> Result<f64, Self::Error> { Ok(0.0) }
            fn track_waypoint(&mut self, _m: Self::Manager, _t: bool)
                -> Result<(), Self::Error> { Ok(()) }
        }
        let mut world = Overriding::default();
        updated(&mut world, "max_absorption").unwrap();
        assert_eq!(world.dispatched, Some(2.0));
        assert_eq!(world.stored_absorption, None);
    }

    #[test]
    fn bedrock_updated_single_classification_preserves_all_consequences() {
        // Regression guard for classifying once in
        // `bedrock_updated` and passing the kind into the shared
        // dispatch: every kind (and the foreign-namespace /
        // unrelated no-ops) must keep its exact consequence, and
        // the generic `updated` wrapper must still classify and
        // dispatch on its own.
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        run("minecraft:health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(health, 10.0);
        run("MINECRAFT:ABSORPTION", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0);
        run("minecraft:scale", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(dimensions, (1.2, 3.6));
        run("waypoint_transmit_range", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert!(tracked);
        health = 20.0;
        run("custom:max_health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        run("movement_speed", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!((health, absorption, dimensions), (20.0, 2.0, (1.2, 3.6)));
        assert!(tracked);
        // The generic entry still classifies through the world.
        dimensions = (0.6, 1.8);
        let mut world = BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 20.0,
            max_absorption: 2.0,
            scale: 2.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        updated(&mut world, "scale").unwrap();
        assert_eq!(dimensions, (1.2, 3.6));
    }

    #[test]
    fn bedrock_kind_exact_spellings_and_other_agree() {
        // Every exact canonical spelling must classify as the
        // player-attribute table resolves it: short name,
        // `minecraft:` form, empty-namespace form, and the
        // health/absorption wire aliases bare and namespaced.
        // These spellings are the complete set the table
        // resolves to the consequence rows, which is what lets
        // `bedrock_kind` answer `Other` for everything else
        // without the table's allocating lookup.
        for name in [
            "max_health",
            "minecraft:max_health",
            ":max_health",
            "health",
            "minecraft:health",
            ":health",
        ] {
            assert_eq!(bedrock_kind(name), UpdatedAttribute::MaxHealth, "{name}");
        }
        for name in [
            "max_absorption",
            "minecraft:max_absorption",
            ":max_absorption",
            "absorption",
            "minecraft:absorption",
            ":absorption",
        ] {
            assert_eq!(
                bedrock_kind(name),
                UpdatedAttribute::MaxAbsorption,
                "{name}"
            );
        }
        for name in ["scale", "minecraft:scale", ":scale"] {
            assert_eq!(bedrock_kind(name), UpdatedAttribute::Scale, "{name}");
        }
        for name in [
            "waypoint_transmit_range",
            "minecraft:waypoint_transmit_range",
            ":waypoint_transmit_range",
        ] {
            assert_eq!(
                bedrock_kind(name),
                UpdatedAttribute::WaypointRange,
                "{name}"
            );
        }
        // Non-exact spellings: uppercase classifies
        // case-insensitively, while foreign and double
        // namespaces, near misses, and empty names never
        // classify.
        assert_eq!(bedrock_kind("MAX_HEALTH"), UpdatedAttribute::MaxHealth);
        assert_eq!(
            bedrock_kind("Minecraft:Absorption"),
            UpdatedAttribute::MaxAbsorption
        );
        assert_eq!(bedrock_kind("SCALE"), UpdatedAttribute::Scale);
        assert_eq!(
            bedrock_kind("MINECRAFT:WAYPOINT_TRANSMIT_RANGE"),
            UpdatedAttribute::WaypointRange
        );
        // Every canonical spelling in any ASCII case classifies
        // through the length-dispatched second tier, including
        // the same-length collisions between kinds (10:
        // `max_health`/`absorption`, 11:
        // `:max_health`/`:absorption`, 6: `health`/`:scale`,
        // 15: `:max_absorption`/`minecraft:scale`, 20:
        // `minecraft:max_health`/`minecraft:absorption`, 24:
        // `minecraft:max_absorption`/
        // `:waypoint_transmit_range`).
        for (name, kind) in [
            ("HEALTH", UpdatedAttribute::MaxHealth),
            (":HEALTH", UpdatedAttribute::MaxHealth),
            (":MAX_HEALTH", UpdatedAttribute::MaxHealth),
            ("MINECRAFT:HEALTH", UpdatedAttribute::MaxHealth),
            ("MINECRAFT:MAX_HEALTH", UpdatedAttribute::MaxHealth),
            ("ABSORPTION", UpdatedAttribute::MaxAbsorption),
            (":ABSORPTION", UpdatedAttribute::MaxAbsorption),
            ("MAX_ABSORPTION", UpdatedAttribute::MaxAbsorption),
            (":MAX_ABSORPTION", UpdatedAttribute::MaxAbsorption),
            ("MINECRAFT:ABSORPTION", UpdatedAttribute::MaxAbsorption),
            ("MINECRAFT:MAX_ABSORPTION", UpdatedAttribute::MaxAbsorption),
            ("ScAlE", UpdatedAttribute::Scale),
            (":SCALE", UpdatedAttribute::Scale),
            ("MINECRAFT:SCALE", UpdatedAttribute::Scale),
            ("WAYPOINT_TRANSMIT_RANGE", UpdatedAttribute::WaypointRange),
            (":WAYPOINT_TRANSMIT_RANGE", UpdatedAttribute::WaypointRange),
            // Same length as a canonical spelling but not one:
            // the tier must miss and answer `Other`
            // (`movement_speed` shares length 14 with
            // `max_absorption`).
            ("MOVEMENT_SPEED", UpdatedAttribute::Other),
            ("MAX_HEALT_", UpdatedAttribute::Other),
            ("CUSTOM:MAX_HEALTH", UpdatedAttribute::Other),
        ] {
            assert_eq!(bedrock_kind(name), kind, "{name}");
        }
        for name in [
            "custom:max_health",
            "custom:health",
            "minecraft:minecraft:scale",
            "max_health ",
            "minecraft:health2",
            "",
            ":",
            "movement_speed",
            "minecraft:movement",
            // Unrelated attributes and non-enumerated forms
            // that previously reached the allocating table
            // lookup only to answer `Other`: they must keep
            // answering `Other` now that the lookup is gone,
            // in any case and at canonical and non-canonical
            // lengths alike.
            "minecraft:movement_speed",
            "MINECRAFT:MOVEMENT_SPEED",
            "attack_damage",
            "minecraft:attack_damage",
            "armor",
            "luck",
            "follow_range",
            "knockback_resistance",
            "generic.max_health",
            "minecraft:player.health",
            "health2",
            "scales",
            ":scales",
            "waypoint_transmit_rang",
            "minecraft:waypoint_transmit_rangf",
            "HEALTH ",
        ] {
            assert_eq!(bedrock_kind(name), UpdatedAttribute::Other, "{name}");
        }
        // A bare wire alias carries the consequence end to end,
        // not only the classification.
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        run("health", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(health, 10.0);
        run("absorption", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(absorption, 2.0);
    }

    #[test]
    fn bedrock_max_health_direct_clamp_preserves_dispatch_outcomes() {
        // Regression guard for skipping the generic dispatch on
        // the Bedrock max-health route (dead store above the
        // maximum, no-op at/below it): the direct f64 correction
        // alone must reproduce every outcome the dispatch plus
        // correction produced, bit for bit, including signed
        // zeros and untouched non-finite values.
        for (before, maximum, expected) in [
            (5.0f32, 10.0f64, 5.0f32),
            (10.0, 10.0, 10.0),
            (20.0, 10.0, 10.0),
            (10.0, 9.9999999, 10.0f32.next_down()),
            (f32::INFINITY, 1.0e300, f32::MAX),
            (f32::INFINITY, f64::INFINITY, f32::INFINITY),
            (f32::NEG_INFINITY, 10.0, f32::NEG_INFINITY),
            (10.0, -5.0, 0.0),
            (10.0, -0.0, -0.0),
            (10.0, 0.0, 0.0),
            (10.0, 1.0e-320, f32::from_bits(1)),
            (0.0, 1.0e-320, 0.0),
        ] {
            let (mut health, mut absorption) = (before, 0.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: maximum,
                max_absorption: 0.0,
                scale: 1.0,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("max_health", &mut world);
            assert_eq!(
                health.to_bits(),
                expected.to_bits(),
                "health {before} maximum {maximum}"
            );
        }
        // A NaN health or maximum compares false and is untouched.
        for (before, maximum) in [(f32::NAN, 10.0f64), (10.0, f64::NAN)] {
            let (mut health, mut absorption) = (before, 0.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: maximum,
                max_absorption: 0.0,
                scale: 1.0,
                waypoint_range: 0.0,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("max_health", &mut world);
            assert_eq!(health.is_nan(), before.is_nan());
            if !before.is_nan() {
                assert_eq!(health, before);
            }
        }
    }

    #[test]
    fn bedrock_scale_and_waypoint_direct_consequences_boundaries() {
        // Regression guard for applying scale/waypoint directly
        // instead of through the generic dispatch (whose level,
        // manager, attributes, and value steps are dummies on
        // this adapter): waypoint tracking is exactly
        // `range > 0.0` -- zero, negative, -0.0, and NaN
        // untrack, any positive range (including a subnormal
        // and +infinity) tracks -- and neither consequence
        // touches health, absorption, or the other field.
        for (range, expected) in [
            (0.0f64, false),
            (-0.0, false),
            (-32.0, false),
            (f64::NAN, false),
            (f64::from_bits(1), true),
            (32.0, true),
            (f64::INFINITY, true),
        ] {
            let (mut health, mut absorption) = (20.0f32, 8.0f64);
            let (mut dimensions, mut tracked) = ((0.6, 1.8), !expected);
            let mut world = BedrockAttributeUpdate {
                health: &mut health,
                absorption: &mut absorption,
                max_health: 10.0,
                max_absorption: 2.0,
                scale: 2.0,
                waypoint_range: range,
                dimensions: &mut dimensions,
                waypoint_tracked: &mut tracked,
            };
            bedrock_updated("waypoint_transmit_range", &mut world);
            assert_eq!(tracked, expected, "range {range}");
            assert_eq!((health, absorption, dimensions), (20.0, 8.0, (0.6, 1.8)));
        }
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), true);
        run("scale", &mut health, &mut absorption, &mut dimensions, &mut tracked);
        assert_eq!(dimensions, (1.2, 3.6));
        assert_eq!((health, absorption), (20.0, 8.0));
        assert!(tracked);
    }
}
