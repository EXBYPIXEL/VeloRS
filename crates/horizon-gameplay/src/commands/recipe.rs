//! `/recipe`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::entity::{EntityHost, holder, num};
use super::host::R;
use horizon_client::{
    command::{Arg, Context},
    scoreboard_cmd::Tracker,
    text::Text,
};

/// What `/recipe` needs from the game.
pub trait RecipeHost: EntityHost {
    /// Learnable recipes and registered hidden crafting kinds for `/recipe` resolution.
    fn learnable_recipes(&self) -> Vec<String>;
    /// `ServerRecipeBook.addRecipes/removeRecipes` on the target's own recipe book: how many
    /// recipe book displays changed (none when the target has no book).
    fn change_recipes_of(
        &mut self,
        entity: super::entity::EntityRef,
        give: bool,
        recipes: &[String],
    ) -> i32;
}

/// `/recipe give|take <targets> <recipe>|*`; `id` is `recipe.give` or `recipe.take`.
pub fn recipe(host: &mut dyn RecipeHost, id: &str, ctx: &Context) -> R<i32> {
    // Only the two ids the tree executes: anything else must not fall
    // through to `take` and strip the targets' recipe books.
    let give = match id {
        "recipe.give" => true,
        "recipe.take" => false,
        _ => return Err(host.error("command.failed", &[])),
    };
    let targets = host.select_entities(ctx, "targets", true)?;
    let recipes: Vec<String> = match ctx.get("recipe") {
        Some(Arg::Resource(r)) => {
            if !host.learnable_recipes().contains(r) {
                return Err(host.error("recipe.notFound", &[r]));
            }
            vec![r.clone()]
        }
        _ => host.learnable_recipes(),
    };
    let mut tracker = Tracker::default();
    for &t in &targets {
        let h = holder(host.entity_name(t));
        // ServerPlayer.awardRecipes / resetRecipes on the target's own
        // ServerRecipeBook: a guest's is swapped in for the call, and the
        // packets go to its client.
        let n = host.change_recipes_of(t, give, &recipes);
        tracker.track(&h, n);
    }
    let verb = if give { "give" } else { "take" };
    let (message, total) = tracker.message(
        false,
        Some(host.error(&format!("commands.recipe.{verb}.failed"), &[])),
        |h, total| {
            Text::translate(
                &format!("commands.recipe.{verb}.success.single"),
                &[num(total), h.text.clone()],
            )
        },
        |count, total| {
            Text::translate(
                &format!("commands.recipe.{verb}.success.multiple"),
                &[num(total), num(count)],
            )
        },
    )?;
    host.feedback(message);
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::super::entity::{EntityHost, EntityRef};
    use super::super::host::{CommandHost, R};
    use super::{recipe, RecipeHost};
    use horizon_client::{
        command::{Arg, CommandError, Context, ParsedArg},
        text::Text,
    };

    /// A host with one target and one learnable recipe, recording every
    /// recipe-book change it is asked for.
    #[derive(Default)]
    struct Host {
        selected: usize,
        changes: Vec<(bool, Vec<String>)>,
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
            self.selected += 1;
            Ok(vec![EntityRef { kind: 0, id: 1 }])
        }
        fn entity_name(&self, _entity: EntityRef) -> Text {
            Text::literal("Alice")
        }
        fn entity_position(&self, _entity: EntityRef) -> Option<[f64; 3]> {
            None
        }
        fn position_arg(&self, _ctx: &Context, _name: &str) -> Option<[f64; 3]> {
            None
        }
        fn source_position(&self) -> [f64; 3] {
            [0.0; 3]
        }
    }

    impl RecipeHost for Host {
        fn learnable_recipes(&self) -> Vec<String> {
            vec!["minecraft:stick".to_owned()]
        }
        fn change_recipes_of(
            &mut self,
            _entity: EntityRef,
            give: bool,
            recipes: &[String],
        ) -> i32 {
            self.changes.push((give, recipes.to_vec()));
            recipes.len() as i32
        }
    }

    fn ctx() -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: vec![ParsedArg {
                name: "recipe".to_owned(),
                value: Arg::Resource("minecraft:stick".to_owned()),
                range: (0, 0),
            }],
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        }
    }

    /// An id that is neither `recipe.give` nor `recipe.take` fails
    /// before any target is selected or any recipe book is touched,
    /// instead of silently taking the recipes; the two real ids still
    /// give and take.
    #[test]
    fn an_unknown_id_fails_without_touching_any_recipe_book() {
        let mut host = Host::default();
        for id in ["", "recipe", "recipe.givee", "recipe.remove"] {
            let err = recipe(&mut host, id, &ctx()).unwrap_err();
            assert_eq!(
                err.message.translation_key(),
                Some("command.failed"),
                "{id:?}"
            );
        }
        assert_eq!(host.selected, 0);
        assert!(host.changes.is_empty());
        assert!(host.told.is_empty());

        assert_eq!(recipe(&mut host, "recipe.give", &ctx()), Ok(1));
        assert_eq!(recipe(&mut host, "recipe.take", &ctx()), Ok(1));
        assert_eq!(
            host.changes,
            vec![
                (true, vec!["minecraft:stick".to_owned()]),
                (false, vec!["minecraft:stick".to_owned()]),
            ]
        );
    }
}
