//! Ingredient conversions retain concrete predicates and slot displays.
use super::*;
impl TryIntoApi for horizon_client::crafting::Ingredient {
    type Api = mod_api::Ingredient;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::Ingredient {
            items: self.items.clone(),
            order: self.order.clone(),
            custom: self.custom.clone(),
            rule: self.rule.clone().map(Box::new),
            display: self.display.clone().map(Box::new),
            children: self
                .children
                .as_ref()
                .map(|(shape, kids)| Ok((shape.clone(), kids.try_into_api()?)))
                .transpose()?,
        })
    }
}
impl TryIntoEngine for mod_api::Ingredient {
    type Engine = horizon_client::crafting::Ingredient;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        // Admitting a mod record validates its names against the item
        // registry, as the stack conversion does: `prepare_components`
        // only compiles the component predicate, so without this check
        // an ingredient naming an item the game does not have (in its
        // candidate set or only in its display order) entered engine
        // state and could never match or display. Children validate
        // through their own conversion below.
        if self
            .items
            .iter()
            .chain(&self.order)
            .any(|name| !items.items.contains_key(name.as_str()))
        {
            return Err(StackWriteError::UnknownItem);
        }
        let mut ingredient =
            horizon_client::crafting::Ingredient::new(horizon_client::crafting::IngredientData {
                compiled: None,
                component_defaults: items.component_defaults.clone(),
                shown: self.display.as_ref().and_then(|display| {
                    horizon_client::crafting::Ingredient::resolve_display(display, items)
                }),
                items: self.items.clone(),
                order: self.order.clone(),
                custom: self.custom.clone(),
                rule: self.rule.as_deref().cloned(),
                display: self.display.as_deref().cloned(),
                children: self
                    .children
                    .as_ref()
                    .map(|(shape, kids)| {
                        Ok::<_, StackWriteError>((
                            shape.clone(),
                            kids.iter()
                                .map(|k| k.try_into_engine(items))
                                .collect::<Result<_, _>>()?,
                        ))
                    })
                    .transpose()?,
            });
        ingredient
            .prepare_components(items)
            .ok_or(StackWriteError::UnknownItem)?;
        Ok(ingredient)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A mod ingredient naming an item outside the registry is refused
    // on the way into the engine, whether the name sits in the
    // candidate set, only in the display order, or in a nested child;
    // an ingredient naming nothing (a custom/empty shape) still enters.
    #[test]
    fn unknown_ingredient_items_are_refused() {
        let items = Items::empty();
        let named = mod_api::Ingredient::of(vec!["minecraft:stone".to_owned()]);
        assert_eq!(
            named.try_into_engine(&items).err(),
            Some(StackWriteError::UnknownItem)
        );
        let mut order_only = mod_api::Ingredient::of(Vec::new());
        order_only.order.push("minecraft:stone".to_owned());
        assert_eq!(
            order_only.try_into_engine(&items).err(),
            Some(StackWriteError::UnknownItem)
        );
        let mut nested = mod_api::Ingredient::of(Vec::new());
        nested.children = Some((mod_api::Shape::Compound, vec![named]));
        assert_eq!(
            nested.try_into_engine(&items).err(),
            Some(StackWriteError::UnknownItem)
        );
        let empty = mod_api::Ingredient::of(Vec::new());
        assert!(empty.try_into_engine(&items).is_ok());
    }
}
