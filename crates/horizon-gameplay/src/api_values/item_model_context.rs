//! The item model's surroundings (`item_model::Context`) as the values `item_model_update` gives a
//! mod: where the item is drawn, its owner and its level, as `ItemModel.update` reads them.
use super::TryIntoApi;
use horizon_assets::item_model::{
    DisplayContext, GlobalPos as EngineGlobalPos, LevelState, OwnerState,
};
use mod_api::{
    BlockPos, GlobalPos, Identifier, ItemDisplayContext, ItemModelLevel, ItemModelOwner,
};

impl TryIntoApi for DisplayContext {
    type Api = ItemDisplayContext;
    type Error = std::convert::Infallible;
    fn try_into_api(&self) -> Result<ItemDisplayContext, Self::Error> {
        Ok(match self {
            Self::None => ItemDisplayContext::None,
            Self::ThirdPersonLeftHand => ItemDisplayContext::ThirdPersonLeftHand,
            Self::ThirdPersonRightHand => ItemDisplayContext::ThirdPersonRightHand,
            Self::FirstPersonLeftHand => ItemDisplayContext::FirstPersonLeftHand,
            Self::FirstPersonRightHand => ItemDisplayContext::FirstPersonRightHand,
            Self::Head => ItemDisplayContext::Head,
            Self::Gui => ItemDisplayContext::Gui,
            Self::Ground => ItemDisplayContext::Ground,
            Self::Fixed => ItemDisplayContext::Fixed,
            Self::OnShelf => ItemDisplayContext::OnShelf,
        })
    }
}

/// An entity-type/dimension key as an identifier; `None` when it isn't
/// one. Vanilla `Identifier.parse("")` succeeds as `minecraft:` (empty
/// path), but no entity type or dimension has an empty path — and `""`
/// is exactly what a defaulted `OwnerState`/`LevelState` carries — so
/// an empty path is refused here instead of handing mods the bogus
/// `minecraft:` key. A bare path (`overworld`) still defaults to the
/// `minecraft` namespace, as vanilla `parse` does.
fn identifier(text: &str) -> Option<Identifier> {
    Identifier::parse(text)
        .ok()
        .filter(|id| !id.path().is_empty())
}

/// A position in a dimension; `None` for a dimension key that isn't an identifier.
fn global_pos(pos: &EngineGlobalPos) -> Option<GlobalPos> {
    let [x, y, z] = pos.pos;
    Some(GlobalPos::new(
        identifier(&pos.dimension)?,
        BlockPos::new(x, y, z),
    ))
}

impl TryIntoApi for OwnerState {
    type Api = ItemModelOwner;
    /// The entity type isn't an identifier.
    type Error = ();
    fn try_into_api(&self) -> Result<ItemModelOwner, ()> {
        Ok(ItemModelOwner {
            position: self.position,
            visual_rotation_y_degrees: self.visual_rotation_y_degrees,
            entity_type: identifier(&self.entity_type).ok_or(())?,
            main_arm_left: self.main_arm_left,
            using_this_item: self.using_this_item,
            use_item_remaining_ticks: self.use_item_remaining_ticks,
            use_duration: self.use_duration,
            crossbow_charge_duration: self.crossbow_charge_duration,
            fishing_cast_with_this_item: self.fishing_cast_with_this_item,
            is_selected: self.is_selected,
            is_carried: self.is_carried,
            is_view_entity: self.is_view_entity,
            team_color: self.team_color,
            cooldown_percent: self.cooldown_percent,
            is_local_player: self.is_local_player,
            last_death_location: self.last_death_location.as_ref().and_then(global_pos),
        })
    }
}

impl TryIntoApi for LevelState {
    type Api = ItemModelLevel;
    /// The dimension key isn't an identifier.
    type Error = ();
    fn try_into_api(&self) -> Result<ItemModelLevel, ()> {
        Ok(ItemModelLevel {
            dimension: identifier(&self.dimension).ok_or(())?,
            game_time: self.game_time,
            sun_angle: self.sun_angle,
            moon_phase: self.moon_phase,
            respawn: self.respawn.as_ref().and_then(global_pos),
            runs_normally: self.runs_normally,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_entity_type_and_dimension_are_refused_not_minecraft_colon() {
        // `OwnerState`/`LevelState` derive `Default`, so an unset
        // entity type / dimension arrives as `""`; vanilla
        // `Identifier.parse("")` would hand mods `minecraft:`.
        assert!(OwnerState::default().try_into_api().is_err());
        assert!(LevelState::default().try_into_api().is_err());
        assert_eq!(identifier(""), None);
    }

    #[test]
    fn empty_dimension_drops_only_the_optional_position() {
        let owner = OwnerState {
            entity_type: "minecraft:player".to_owned(),
            last_death_location: Some(EngineGlobalPos {
                dimension: String::new(),
                pos: [1, 64, -3],
            }),
            ..OwnerState::default()
        };
        let owner = owner.try_into_api().expect("valid entity type");
        assert_eq!(owner.entity_type.to_string(), "minecraft:player");
        assert_eq!(owner.last_death_location, None);

        let level = LevelState {
            dimension: "minecraft:overworld".to_owned(),
            respawn: Some(EngineGlobalPos {
                dimension: String::new(),
                pos: [0, 64, 0],
            }),
            ..LevelState::default()
        };
        let level = level.try_into_api().expect("valid dimension");
        assert_eq!(level.respawn, None);
    }

    #[test]
    fn bare_paths_still_default_to_the_minecraft_namespace() {
        // The empty-path refusal must not overcorrect: vanilla
        // `parse` defaults a missing namespace to `minecraft`.
        let level = LevelState {
            dimension: "overworld".to_owned(),
            respawn: Some(EngineGlobalPos {
                dimension: "the_nether".to_owned(),
                pos: [8, 32, -8],
            }),
            ..LevelState::default()
        };
        let level = level.try_into_api().expect("bare dimension path");
        assert_eq!(level.dimension.to_string(), "minecraft:overworld");
        let respawn = level.respawn.expect("bare respawn dimension");
        assert_eq!(respawn.dimension.to_string(), "minecraft:the_nether");
        assert_eq!(respawn.pos, BlockPos::new(8, 32, -8));
    }
}
