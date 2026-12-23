//! Copied from Horizon `horizon-mod-vocab/src/client/arm_pose.rs` (Wire derives removed;
//! the registrar table is empty in the Bedrock shim — no mod host).
//! `HumanoidModel.ArmPose`: how a humanoid model poses an arm, and the names an item declaration gives them.

/// `HumanoidModel.ArmPose`'s constants, the arm poses a humanoid model has.
#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    serde::Deserialize,
    serde::Serialize,
)]
#[serde(rename_all = "snake_case")]
// exhaustive: vanilla constants and a registered custom pose
pub enum ArmPose {
    /// No held item pose.
    Empty,
    /// Ordinary held item.
    Item,
    /// Blocking with a shield.
    Block,
    /// Drawing a bow.
    #[serde(rename = "bow_and_arrow")]
    Bow,
    /// Holding a loaded crossbow.
    CrossbowHold,
    /// Charging a crossbow.
    CrossbowCharge,
    /// Raising a trident to throw it (or to launch with Riptide).
    ThrowTrident,
    /// Playing a goat horn.
    TootHorn,
    /// Looking through a spyglass (`HumanoidModel.ArmPose.SPYGLASS`).
    Spyglass,
    /// A spear held out (`HumanoidModel.ArmPose.SPEAR`), at rest or charging.
    Spear,
    /// A brush being used (`HumanoidModel.ArmPose.BRUSH`).
    Brush,
    /// A pose registered once through `ArmPosesRegistrar`.
    Custom(CustomArmPose),
}

impl ArmPose {
    /// Both hands hold the item (`BOW_AND_ARROW`'s and the crossbow's two).
    pub fn two_handed(self) -> bool {
        // A custom pose's cached flags are not authoritative: they can be
        // forged through the wire reader / serde or go stale after a reload.
        // Resolve against the registration table (as `flags` does) so an
        // invalid or stale slot is ignored, per `CustomArmPose`'s contract.
        matches!(self, Self::Bow | Self::CrossbowHold | Self::CrossbowCharge)
            || matches!(
                self,
                Self::Custom(pose) if pose.flags().is_some_and(|(both, _)| both)
            )
    }

    /// The other hand's pose gives way to this one.
    pub fn affects_offhand(self) -> bool {
        match self {
            Self::Custom(pose) => pose.flags().is_some_and(|(_, offhand)| offhand),
            _ => self.two_handed() || self == Self::ThrowTrident,
        }
    }
}

/// A load-owned custom pose slot. Invalid or stale slots are ignored by rendering.
// exhaustive: private fields; only the registrar constructs tokens
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
// exhaustive: its fields are private, so mods cannot build or destructure it
pub struct CustomArmPose {
    pub(crate) slot: u32,
    pub(crate) both: bool,
    pub(crate) offhand: bool,
}

pub(crate) struct PoseInfo {
    #[allow(dead_code)]
    pub(crate) id: String,
    pub(crate) both: bool,
    pub(crate) offhand: bool,
}

impl CustomArmPose {
    /// Resolve a slot against the current load's registrations.
    // hidden: the game's renderer resolves the load-owned slot; not a mod-facing call
    #[doc(hidden)]
    pub fn from_slot(slot: u32) -> Option<Self> {
        table().get(slot as usize).map(|pose| Self {
            slot,
            both: pose.both,
            offhand: pose.offhand,
        })
    }
    /// Resolved flags for the renderer; absent for a refused or unknown registration.
    // hidden: the game's renderer reads the resolved flags; not a mod-facing call
    #[doc(hidden)]
    pub fn flags(self) -> Option<(bool, bool)> {
        let table = table();
        table
            .get(self.slot as usize)
            .map(|pose| (pose.both, pose.offhand))
    }
    /// Load-owned slot for the renderer.
    // hidden: the game's renderer reads the load-owned slot; not a mod-facing call
    #[doc(hidden)]
    pub fn slot(self) -> u32 {
        self.slot
    }
}

/// Absolute model arm rotations in radians. Each non-finite component leaves
/// that component of the ordinary humanoid pose unchanged.
// exhaustive: mods write either arm's three model rotation components
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmAngles {
    /// Right arm pitch, yaw and roll.
    pub right: [f32; 3],
    /// Left arm pitch, yaw and roll.
    pub left: [f32; 3],
}

fn table() -> &'static [PoseInfo] {
    // Bedrock shim: no arm-pose registrar / mod host, so no custom poses
    // are registered; `from_slot`/`flags` answer None (documented stub).
    &[]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unregistered_custom_pose_flags_are_ignored() {
        // No custom poses are registered in this build, so a token claiming
        // both flags (as a forged wire/serde value could) must not pose as
        // two-handed or displace the offhand.
        let forged = ArmPose::Custom(CustomArmPose {
            slot: 0,
            both: true,
            offhand: true,
        });
        assert_eq!(
            match forged {
                ArmPose::Custom(pose) => pose.flags(),
                _ => unreachable!(),
            },
            None
        );
        assert!(!forged.two_handed());
        assert!(!forged.affects_offhand());
    }

    #[test]
    fn vanilla_hand_flags_are_unchanged() {
        assert!(ArmPose::Bow.two_handed());
        assert!(ArmPose::Bow.affects_offhand());
        assert!(ArmPose::CrossbowHold.two_handed());
        assert!(ArmPose::CrossbowCharge.two_handed());
        assert!(!ArmPose::ThrowTrident.two_handed());
        assert!(ArmPose::ThrowTrident.affects_offhand());
        assert!(!ArmPose::Empty.two_handed());
        assert!(!ArmPose::Empty.affects_offhand());
        assert!(!ArmPose::Item.two_handed());
        assert!(!ArmPose::Item.affects_offhand());
    }
}
