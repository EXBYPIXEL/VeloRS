//! The entities a command names, as the game hands them out: an opaque [`EntityRef`] and what
//! the commands over entities need from the game.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::{command::Context, scoreboard_cmd::Holder, text::Text};

/// One entity a selector found. The game decides what the two numbers mean; a command only
/// passes them back to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityRef {
    /// Which kind of entity (a player, a guest, a mob...), as the game numbers them.
    pub kind: u8,
    /// The entity's id within its kind.
    pub id: u32,
}

/// What a command over entities needs from the game.
pub trait EntityHost: CommandHost {
    /// The entities the argument `name` selects (the implied player when it is absent);
    /// `players` allows player selectors.
    fn select_entities(&mut self, ctx: &Context, name: &str, players: bool) -> R<Vec<EntityRef>>;
    /// The entity's display name, as feedback shows it.
    fn entity_name(&self, entity: EntityRef) -> Text;
    /// The entity's position, if it has one.
    fn entity_position(&self, entity: EntityRef) -> Option<[f64; 3]>;
    /// A position argument of the command, resolved against its source.
    fn position_arg(&self, ctx: &Context, name: &str) -> Option<[f64; 3]>;
    /// The command source's position.
    fn source_position(&self) -> [f64; 3];
}

/// A number as feedback text.
pub fn num(n: impl std::fmt::Display) -> Text {
    Text::literal(n.to_string())
}

/// A feedback holder for an entity's name text. The holder's scoreboard
/// `name` is the text's plain form (as in [`Holder::named`], where the name
/// and the shown text agree): leaving it empty made every entity share the
/// same `""` holder, so any name-keyed use (scoreboard, team, tracker
/// identity) conflated distinct entities into one empty-name holder.
pub fn holder(text: Text) -> Holder {
    Holder {
        name: text.plain(),
        text,
        display: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holder_keeps_the_entity_name() {
        let steve = holder(Text::literal("Steve"));
        let alex = holder(Text::literal("Alex"));
        assert_eq!(steve.name, "Steve");
        assert_eq!(alex.name, "Alex");
        assert_ne!(steve.name, alex.name);
        assert_eq!(steve.text.plain(), "Steve");
        assert!(steve.display.is_none());
    }

    #[test]
    fn holder_name_is_the_plain_form_of_styled_text() {
        // A coloured display name keys the holder by its characters, not by
        // styling, and the shown text keeps its style.
        let h = holder(Text::colored("Zombie", horizon_client::text::GREEN));
        assert_eq!(h.name, "Zombie");
        assert_eq!(h.text.plain(), "Zombie");
    }
}
