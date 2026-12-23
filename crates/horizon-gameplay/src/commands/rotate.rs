//! `/rotate`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::entity::{EntityHost, EntityRef};
use super::host::R;
use horizon_client::{
    command::{Arg, Context},
    text::Text,
};

/// What `/rotate` needs from the game.
pub trait RotateHost: EntityHost {
    /// The entities of the `target` argument, without natural leash knots.
    fn rotate_targets(&mut self, ctx: &Context) -> R<Vec<EntityRef>>;
    /// The entities of the `facingEntity` argument.
    fn facing_entities(&mut self, ctx: &Context) -> R<Vec<EntityRef>>;
    /// The command source's rotation.
    fn source_rotation(&self) -> [f32; 2];
    /// Whether the command source is anchored at its eyes.
    fn source_anchored_eyes(&self) -> bool;
    /// The entity's eye height above its position.
    fn entity_eye_height(&self, entity: EntityRef) -> f64;
    /// `Entity.lookAt`: yaw and pitch from `from` towards `to`.
    fn look_at(&self, from: [f64; 3], to: [f64; 3]) -> [f32; 2];
    /// `Entity.forceSetRotation`, not a teleport.
    fn set_rotation(&mut self, entity: EntityRef, rotation: [f32; 2]);
    /// The look-at packet of `/rotate facing`, for a player entity.
    fn send_player_look_at(
        &mut self,
        entity: EntityRef,
        from_eyes: bool,
        target: [f64; 3],
        facing: Option<(EntityRef, bool)>,
    );
    /// Sets the pitch of the player in place when the entity is that player.
    fn set_player_pitch(&mut self, entity: EntityRef, pitch: f32);
}

/// `/rotate <target> <rotation>|facing ...`.
pub fn rotate(host: &mut dyn RotateHost, ctx: &Context) -> R<i32> {
    let targets = host.rotate_targets(ctx)?;
    let Some(t) = targets.first().copied() else {
        return Ok(0);
    };
    let Some(pos) = host.entity_position(t) else {
        return Ok(0);
    };
    let mut look_at_target = None;
    let rot = if let Some(Arg::Coords(c)) = ctx.get("rotation") {
        // RotateCommand.rotate: relative parts are offsets from the command
        // source's rotation (WorldCoordinates.getRotation); the entity's own
        // rotation cancels out in Entity.forceSetRotation.
        c.rotation(host.source_rotation())
    } else {
        let mut faced_entity = None;
        let to = if ctx.has("entity") {
            let faced = host.facing_entities(ctx)?;
            let Some(f) = faced.first().copied() else {
                return Ok(0);
            };
            let mut p = host.entity_position(f).unwrap_or(pos);
            let eyes = matches!(ctx.get("facingAnchor"), Some(Arg::Anchor(true)));
            if eyes {
                p[1] += host.entity_eye_height(f);
            }
            faced_entity = Some((f, eyes));
            p
        } else {
            host.position_arg(ctx, "facingLocation").unwrap_or(pos)
        };
        // LookAt.perform: Entity.lookAt from the source's anchor (the
        // feet, unless `anchored eyes`).
        let anchored_eyes = host.source_anchored_eyes();
        let eye = if anchored_eyes {
            host.entity_eye_height(t)
        } else {
            0.0
        };
        let from = [pos[0], pos[1] + eye, pos[2]];
        look_at_target = Some((anchored_eyes, to, faced_entity));
        host.look_at(from, to)
    };
    // Pitch is bounded to ±90 (looking straight up or down). Clamp it
    // once, here, so the entity rotation and the player pitch below
    // cannot disagree: before, only the player pitch was clamped and
    // a non-player target kept an out-of-range pitch such as 200.
    let rot = [rot[0], rot[1].clamp(-90.0, 90.0)];
    // RotateCommand: Entity.forceSetRotation, not a teleport.
    host.set_rotation(t, rot);
    if let Some((eyes, to, entity)) = look_at_target {
        host.send_player_look_at(t, eyes, to, entity);
    }
    host.set_player_pitch(t, rot[1]);
    let name = host.entity_name(t);
    host.feedback(Text::translate("commands.rotate.success", &[name]));
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::super::entity::{EntityHost, EntityRef};
    use super::super::host::{CommandHost, R};
    use super::{rotate, RotateHost};
    use horizon_client::{
        command::{args::Coordinates, Arg, CommandError, Context, ParsedArg},
        text::Text,
    };

    /// A host with one target, recording every rotation and player
    /// pitch it is asked to set.
    #[derive(Default)]
    struct Host {
        rotations: Vec<(EntityRef, [f32; 2])>,
        pitches: Vec<f32>,
        told: Vec<Text>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, _args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::new(Text::translate(key, &[]))
        }
        fn feedback(&mut self, message: Text) {
            self.told.push(message);
        }
        fn feedback_unbroadcast(&mut self, message: Text) {
            self.told.push(message);
        }
    }

    impl EntityHost for Host {
        fn select_entities(
            &mut self,
            _ctx: &Context,
            _name: &str,
            _players: bool,
        ) -> R<Vec<EntityRef>> {
            Ok(Vec::new())
        }
        fn entity_name(&self, _entity: EntityRef) -> Text {
            Text::literal("Alice")
        }
        fn entity_position(&self, _entity: EntityRef) -> Option<[f64; 3]> {
            Some([0.0, 64.0, 0.0])
        }
        fn position_arg(&self, _ctx: &Context, _name: &str) -> Option<[f64; 3]> {
            None
        }
        fn source_position(&self) -> [f64; 3] {
            [0.0; 3]
        }
    }

    impl RotateHost for Host {
        fn rotate_targets(&mut self, _ctx: &Context) -> R<Vec<EntityRef>> {
            Ok(vec![EntityRef { kind: 0, id: 1 }])
        }
        fn facing_entities(&mut self, _ctx: &Context) -> R<Vec<EntityRef>> {
            Ok(Vec::new())
        }
        fn source_rotation(&self) -> [f32; 2] {
            [0.0; 2]
        }
        fn source_anchored_eyes(&self) -> bool {
            false
        }
        fn entity_eye_height(&self, _entity: EntityRef) -> f64 {
            1.62
        }
        fn look_at(&self, _from: [f64; 3], _to: [f64; 3]) -> [f32; 2] {
            [0.0; 2]
        }
        fn set_rotation(&mut self, entity: EntityRef, rotation: [f32; 2]) {
            self.rotations.push((entity, rotation));
        }
        fn send_player_look_at(
            &mut self,
            _entity: EntityRef,
            _from_eyes: bool,
            _target: [f64; 3],
            _facing: Option<(EntityRef, bool)>,
        ) {
        }
        fn set_player_pitch(&mut self, _entity: EntityRef, pitch: f32) {
            self.pitches.push(pitch);
        }
    }

    fn ctx(yaw: f64, pitch: f64) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: vec![ParsedArg {
                name: "rotation".to_owned(),
                value: Arg::Coords(Coordinates::Local([yaw, pitch, 0.0])),
                range: (0, 0),
            }],
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        }
    }

    /// An out-of-range pitch is clamped to ±90 for the entity rotation
    /// itself, not only for the player pitch, and an in-range pitch is
    /// passed through unchanged.
    #[test]
    fn pitch_is_clamped_for_the_entity_rotation_too() {
        let mut host = Host::default();
        assert_eq!(rotate(&mut host, &ctx(90.0, 200.0)), Ok(1));
        assert_eq!(rotate(&mut host, &ctx(-45.0, -200.0)), Ok(1));
        assert_eq!(rotate(&mut host, &ctx(10.0, -30.0)), Ok(1));
        let target = EntityRef { kind: 0, id: 1 };
        assert_eq!(
            host.rotations,
            vec![
                (target, [90.0, 90.0]),
                (target, [-45.0, -90.0]),
                (target, [10.0, -30.0]),
            ]
        );
        assert_eq!(host.pitches, vec![90.0, -90.0, -30.0]);
        assert_eq!(host.told.len(), 3);
    }
}
