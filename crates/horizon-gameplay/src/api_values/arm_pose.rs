use super::super::{TryIntoApi, TryIntoEngine};
use horizon_core::arm_pose::ArmPose as Engine;
use mod_api::ArmPose as Api;

macro_rules! poses {
    ($($pose:ident),* $(,)?) => {
        impl TryIntoApi for Engine {
            type Api = Api;
            type Error = String;
            fn try_into_api(&self) -> Result<Api, Self::Error> {
                Ok(match self {
                    $(Engine::$pose => Api::$pose,)*
                    // A custom pose the registrar cannot resolve (or whose
                    // resolved flags disagree with the engine's) has no
                    // faithful API form; refuse it instead of silently
                    // folding it to `Empty` or to different hand flags,
                    // mirroring the API-to-engine direction below.
                    Engine::Custom { slot, both, offhand, .. } => {
                        let pose = mod_api::CustomArmPose::from_slot(*slot)
                            .ok_or_else(|| format!("unknown custom arm pose slot {slot}"))?;
                        if pose.flags() != Some((*both, *offhand)) {
                            return Err(format!(
                                "custom arm pose slot {slot} flags disagree with the registration"
                            ));
                        }
                        Api::Custom(pose)
                    }
                })
            }
        }
        impl TryIntoEngine<()> for Api {
            type Engine = Engine;
            type Error = String;
            fn try_into_engine(&self, _: &()) -> Result<Engine, Self::Error> {
                Ok(match self { $(Api::$pose => Engine::$pose,)* Api::Custom(pose) => {
                    let (both, offhand) = pose.flags().ok_or("unknown custom arm pose")?;
                    Engine::Custom { slot: pose.slot(), both, offhand, angles: [[f32::NAN.to_bits(); 3]; 2] }
                } })
            }
        }
    };
}
poses!(
    Empty,
    Item,
    Block,
    Bow,
    CrossbowHold,
    CrossbowCharge,
    ThrowTrident,
    TootHorn,
    Spyglass,
    Spear,
    Brush
);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forged_pose_slots_are_refused_at_the_engine_boundary() {
        let mut data = 11u32.to_le_bytes().to_vec();
        data.extend(u32::MAX.to_le_bytes());
        data.extend([0u8, 0u8]);
        let pose = mod_api::wire::Reader::new(&data).take::<Api>().unwrap();
        assert!(pose.try_into_engine(&()).is_err());
    }

    #[test]
    fn unregistered_engine_custom_pose_is_refused_not_folded_to_empty() {
        // No custom poses are registered in this build, so any engine
        // `Custom` slot is unresolvable: conversion must error rather
        // than report the pose as `Api::Empty` (no pose at all).
        let pose = Engine::Custom {
            slot: 0,
            both: true,
            offhand: false,
            angles: [[f32::NAN.to_bits(); 3]; 2],
        };
        assert!(pose.try_into_api().is_err());
        // Vanilla poses still convert exactly.
        assert_eq!(Engine::Bow.try_into_api().unwrap(), Api::Bow);
        assert_eq!(Engine::Empty.try_into_api().unwrap(), Api::Empty);
    }
}
