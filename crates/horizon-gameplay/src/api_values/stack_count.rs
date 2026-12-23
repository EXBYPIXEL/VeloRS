//! Stack count admission at the mod API conversion boundary.
use super::*;

/// Validate an output while retaining its count for a later placement policy.
/// Item identity, components, maxima and damage retain the ordinary write checks.
pub trait TryIntoEnginePreservingCount {
    type Engine;
    fn try_into_engine_preserving_count(
        &self,
        items: &Items,
    ) -> Result<Self::Engine, StackWriteError>;
}

impl TryIntoEnginePreservingCount for ApiStack {
    type Engine = EngineStack;

    fn try_into_engine_preserving_count(
        &self,
        items: &Items,
    ) -> Result<EngineStack, StackWriteError> {
        let mut single = self.clone();
        single
            .set_count(1)
            .map_err(|_| StackWriteError::EmptyEngineStack)?;
        let mut stack = single.try_into_engine(items)?;
        stack.count = self.count();
        Ok(stack)
    }
}

impl<T: TryIntoEnginePreservingCount> TryIntoEnginePreservingCount for [T] {
    type Engine = Vec<T::Engine>;

    fn try_into_engine_preserving_count(
        &self,
        items: &Items,
    ) -> Result<Self::Engine, StackWriteError> {
        self.iter()
            .map(|value| value.try_into_engine_preserving_count(items))
            .collect()
    }
}

impl TryIntoEngine for ApiStack {
    type Engine = EngineStack;
    type Error = StackWriteError;

    fn try_into_engine(&self, items: &Items) -> Result<EngineStack, Self::Error> {
        let id =
            mod_api::__private::item_key_id(self.item()).ok_or(StackWriteError::UnknownItem)?;
        let (id, definition) = items
            .items
            .get_key_value(id)
            .ok_or(StackWriteError::UnknownItem)?;
        let stack = encode_stack(self, id.clone())?;
        let effective = |name: &str, default: u32| -> Result<u32, StackWriteError> {
            match stack.data().and_then(|data| data.other(name)) {
                Some(Tag::Int(value)) => {
                    u32::try_from(*value).map_err(|_| StackWriteError::InvalidMaximum)
                }
                Some(_) => Err(StackWriteError::InvalidMaximum),
                None => Ok(default),
            }
        };
        let maximum = if stack.carries_component(Some(definition), "minecraft:max_stack_size") {
            effective("minecraft:max_stack_size", definition.max_stack)?
        } else {
            1
        };
        if !(1..=99).contains(&maximum) {
            return Err(StackWriteError::InvalidMaximum);
        }
        if !horizon_world::item_template::durability_allows_stack_size(
            stack.carries_component(Some(definition), "minecraft:max_damage"),
            i64::from(maximum),
        ) {
            return Err(StackWriteError::StackableDamageable);
        }
        if stack.count > maximum {
            return Err(StackWriteError::CountExceeded { maximum });
        }
        let maximum = if stack.carries_component(Some(definition), "minecraft:max_damage") {
            let maximum = effective("minecraft:max_damage", definition.max_damage)?;
            // MAX_DAMAGE's codec range is 1..=i32::MAX (see
            // horizon-items durability): a carried zero (patch or a
            // prototype whose value the loader left 0) or a prototype
            // above i32::MAX is a malformed maximum, not a cap damage
            // 0 can satisfy. The stack-size maximum above already
            // range-checks its carried value the same way.
            if !(1..=i32::MAX as u32).contains(&maximum) {
                return Err(StackWriteError::InvalidMaximum);
            }
            maximum
        } else {
            0
        };
        let damage = self.damage_component().map_or_else(
            || {
                u32::try_from(stack.effective_damage(Some(definition))).map_err(|_| {
                    StackWriteError::InvalidComponents {
                        reason: mod_api::StackError::InvalidDamage,
                    }
                })
            },
            Ok,
        )?;
        if damage > maximum {
            return Err(StackWriteError::DamageExceeded { maximum });
        }
        if i32::try_from(damage).is_err() {
            return Err(StackWriteError::InvalidComponents {
                reason: mod_api::StackError::InvalidDamage,
            });
        }
        Ok(stack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items_with(definition: horizon_items::items::ItemInfo) -> Items {
        let mut items = Items::empty();
        items.items = std::sync::Arc::new(std::collections::HashMap::from([(
            std::sync::Arc::from("minecraft:stick"),
            definition,
        )]));
        items
    }

    fn stick(patch_max_damage: Option<i32>) -> ApiStack {
        let key = mod_api::__private::item_key("minecraft:stick").unwrap();
        let mut stack = ApiStack::new(key, 1).unwrap();
        if let Some(max_damage) = patch_max_damage {
            let mut patch = Compound::new();
            patch.insert(
                JavaString::from("minecraft:max_damage"),
                Tag::Int(max_damage),
            );
            stack.set_components(patch).unwrap();
        }
        stack
    }

    #[test]
    fn carried_max_damage_outside_codec_range_is_invalid_maximum() {
        // Patch-carried zero: damage 0 used to satisfy the 0 cap.
        let items = items_with(Default::default());
        assert_eq!(
            stick(Some(0)).try_into_engine(&items).err(),
            Some(StackWriteError::InvalidMaximum)
        );
        // Prototype-carried values: 0 and above i32::MAX (the loader
        // keeps the prototype in a u32) are equally malformed.
        for max_damage in [0, i32::MAX as u32 + 1] {
            let items = items_with(horizon_items::items::ItemInfo {
                max_damage,
                components: vec!["minecraft:max_damage".to_owned()],
                ..Default::default()
            });
            assert_eq!(
                stick(None).try_into_engine(&items).err(),
                Some(StackWriteError::InvalidMaximum),
                "max_damage {max_damage}"
            );
        }
        // A valid carried cap still converts.
        let items = items_with(Default::default());
        assert_eq!(stick(Some(20)).try_into_engine(&items).unwrap().count, 1);
    }
}
