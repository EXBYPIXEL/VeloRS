//! Who or what is changing blocks on this thread right now, for the mods' `block_changed_by`.
//!
//! The places that start a change (a player's action, an entity's tick, an explosion, a scheduled
//! or random block tick, a piston's move, a command, a mod's write) run inside a [`scope`] naming
//! the cause; a block write reads the innermost one ([`current`]). The game turns scopes on only
//! while a mod listens ([`set_active`]): otherwise a scope costs one thread-local read and builds
//! nothing.
//!
//! Bedrock harmonization: velors has plugins, not mods, so [`ChangeCause::Mod`] is the plugin
//! write and its stable plugin-event name is `"plugin"` ([`ChangeCause::bedrock_name`]); entity
//! kinds arrive as bare Bedrock names (`creeper`) and are qualified to the Horizon form
//! (`minecraft:creeper`) by [`ChangeCause::bedrock_entity`] / [`ChangeCause::bedrock_explosion`].
//! The level tick and piston scopes already call in; what is still integrator-owned is turning
//! scopes on while a plugin listens (`set_active(plugins_any)` on the server thread) and reading
//! [`current_bedrock_name`] into the block-change plugin event — until then scopes record
//! nothing in production and this module must not count as completely fully live.

use std::cell::{Cell, RefCell};

/// What caused a block change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeCause {
    /// A player's action: breaking, placing, using an item or a block, trampling.
    Player(u128),
    /// An entity's tick (an enderman, a ravager, a sheep, a villager, a wither, a silverfish, a
    /// falling block...): its type id and UUID.
    Entity { kind: String, uuid: u128 },
    /// An explosion: the type id and UUID of its source entity, when it has one.
    Explosion {
        kind: Option<String>,
        uuid: Option<u128>,
    },
    /// Fire burning or spreading, lava setting fire.
    Fire,
    /// A fluid flowing, or forming a block (cobblestone, obsidian).
    Fluid,
    /// A piston moving blocks.
    Piston,
    /// The world itself: decay, growth, melting, spreading.
    Natural,
    /// A command (`/setblock`, `/fill`, `/clone`...).
    Command,
    /// A mod's own write, by its id.
    Mod(String),
}

impl ChangeCause {
    /// The stable cause name a Bedrock plugin event carries: Horizon's mod write is a velors
    /// plugin write, everything else keeps its Horizon name.
    pub fn bedrock_name(&self) -> &'static str {
        match self {
            ChangeCause::Player(_) => "player",
            ChangeCause::Entity { .. } => "entity",
            ChangeCause::Explosion { .. } => "explosion",
            ChangeCause::Fire => "fire",
            ChangeCause::Fluid => "fluid",
            ChangeCause::Piston => "piston",
            ChangeCause::Natural => "natural",
            ChangeCause::Command => "command",
            ChangeCause::Mod(_) => "plugin",
        }
    }

    /// An entity cause from a Bedrock entity kind: a bare name (`creeper`) is qualified to the
    /// Horizon form (`minecraft:creeper`); a namespaced kind is kept as given.
    pub fn bedrock_entity(kind: &str, uuid: u128) -> ChangeCause {
        ChangeCause::Entity {
            kind: qualify_bedrock_kind(kind),
            uuid,
        }
    }

    /// An explosion cause from its Bedrock source kind, when it has one.
    pub fn bedrock_explosion(kind: Option<&str>, uuid: Option<u128>) -> ChangeCause {
        ChangeCause::Explosion {
            // An empty kind names no source entity; it must not become `minecraft:`.
            kind: kind
                .map(str::trim)
                .filter(|kind| !kind.is_empty())
                .map(qualify_bedrock_kind),
            uuid,
        }
    }

    /// A velors plugin's own write, by its plugin id (Horizon's mod write).
    pub fn bedrock_plugin(id: impl Into<String>) -> ChangeCause {
        ChangeCause::Mod(id.into())
    }
}

/// A bare Bedrock entity kind in Horizon form; a namespaced kind is already qualified.
/// Surrounding whitespace and case are not part of an identifier, so they never reach the
/// recorded kind (`" Creeper "` and `"creeper"` name the same cause).
fn qualify_bedrock_kind(kind: &str) -> String {
    let kind = kind.trim().to_ascii_lowercase();
    if kind.contains(':') {
        kind
    } else {
        format!("minecraft:{kind}")
    }
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Each entry carries the unique id of the guard that pushed it. Guards drop by id, not by
    /// stack depth: a stale guard whose entry was already removed (by an out-of-order outer
    /// drop or by turning scopes off) can never truncate newer causes that happen to reuse
    /// its old depth.
    static STACK: RefCell<Vec<(u64, ChangeCause)>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
}

/// Whether scopes record their cause: the game sets it while a mod listens. Turning scopes off
/// drops any cause still recorded, so a stale innermost cause is never read afterwards.
pub fn set_active(on: bool) {
    ACTIVE.with(|active| active.set(on));
    if !on {
        STACK.with(|stack| stack.borrow_mut().clear());
    }
}

/// Whether scopes record their cause now.
pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// Runs `f` with `cause` as the cause of the block changes it makes, unless an inner scope names
/// another. `cause` is built only while scopes are active.
pub fn scope<T>(cause: impl FnOnce() -> ChangeCause, f: impl FnOnce() -> T) -> T {
    if !active() {
        return f();
    }
    let _entered = enter(cause());
    f()
}

/// A scope [`enter`] opened: its cause stays the innermost until this drops. The guard records
/// the unique id of its stack entry, so dropping guards out of order removes its own cause
/// (and any still-open inner ones) instead of popping whatever happens to be innermost, and a
/// guard whose entry is already gone — removed by an outer drop or a [`set_active`]`(false)`
/// clear — removes nothing recorded since, even at the same stack depth.
pub struct Entered(Option<u64>);

impl Drop for Entered {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            STACK.with(|stack| {
                let mut stack = stack.borrow_mut();
                if let Some(pos) = stack.iter().position(|(entry_id, _)| *entry_id == id) {
                    stack.truncate(pos);
                }
            });
        }
    }
}

/// Opens a scope naming `cause` until the guard drops, for a caller that can't run the changes
/// inside a closure. While scopes are inactive the guard is inert and records nothing, exactly
/// like [`scope`].
pub fn enter(cause: ChangeCause) -> Entered {
    if !active() {
        return Entered(None);
    }
    let id = NEXT_ID.with(|next| {
        let id = next.get();
        next.set(id.wrapping_add(1));
        id
    });
    STACK.with(|stack| stack.borrow_mut().push((id, cause)));
    Entered(Some(id))
}

/// The innermost cause, if a scope names one.
pub fn current() -> Option<ChangeCause> {
    STACK.with(|stack| stack.borrow().last().map(|(_, cause)| cause.clone()))
}

/// The innermost cause's stable Bedrock plugin-event name, if a scope names one.
pub fn current_bedrock_name() -> Option<&'static str> {
    STACK.with(|stack| {
        stack
            .borrow()
            .last()
            .map(|(_, cause)| cause.bedrock_name())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_innermost_scope_names_the_cause_and_inactive_scopes_record_nothing() {
        set_active(false);
        scope(
            || unreachable!("built while inactive"),
            || assert_eq!(current(), None),
        );
        set_active(true);
        scope(
            || ChangeCause::Player(7),
            || {
                scope(
                    || ChangeCause::Command,
                    || assert_eq!(current(), Some(ChangeCause::Command)),
                );
                assert_eq!(current(), Some(ChangeCause::Player(7)));
            },
        );
        assert_eq!(current(), None);
        set_active(false);
    }

    #[test]
    fn bedrock_names_and_kinds_are_the_plugin_event_forms() {
        assert_eq!(ChangeCause::Player(1).bedrock_name(), "player");
        assert_eq!(ChangeCause::Fire.bedrock_name(), "fire");
        assert_eq!(ChangeCause::bedrock_plugin("shop").bedrock_name(), "plugin");
        assert_eq!(
            ChangeCause::bedrock_entity("creeper", 9),
            ChangeCause::Entity {
                kind: "minecraft:creeper".to_string(),
                uuid: 9,
            }
        );
        assert_eq!(
            ChangeCause::bedrock_entity("custom:boss", 9),
            ChangeCause::Entity {
                kind: "custom:boss".to_string(),
                uuid: 9,
            }
        );
        assert_eq!(
            ChangeCause::bedrock_explosion(Some("tnt"), None),
            ChangeCause::Explosion {
                kind: Some("minecraft:tnt".to_string()),
                uuid: None,
            }
        );
        assert_eq!(
            ChangeCause::bedrock_explosion(None, None).bedrock_name(),
            "explosion"
        );
    }

    #[test]
    fn entered_guards_are_inert_while_inactive_and_drop_their_own_cause() {
        set_active(false);
        let inert = enter(ChangeCause::Fire);
        assert_eq!(current(), None);
        drop(inert);

        set_active(true);
        let outer = enter(ChangeCause::Fluid);
        let inner = enter(ChangeCause::Piston);
        assert_eq!(current_bedrock_name(), Some("piston"));
        // Out-of-order drop: the outer guard removes its own cause and the still-open inner one;
        // the inner guard then has nothing left to remove.
        drop(outer);
        assert_eq!(current(), None);
        drop(inner);
        assert_eq!(current(), None);

        let stale = enter(ChangeCause::Natural);
        set_active(false);
        assert_eq!(current(), None);
        drop(stale);
        assert_eq!(current(), None);
    }

    #[test]
    fn a_guard_from_before_a_clear_never_truncates_causes_recorded_after_it() {
        set_active(true);
        let stale = enter(ChangeCause::Natural);
        set_active(false);
        set_active(true);
        // The new stack reaches the stale guard's exact depth; dropping the stale guard (and
        // leaving a scope opened before the clear) must not remove the new cause.
        let fresh = enter(ChangeCause::Fire);
        drop(stale);
        assert_eq!(current(), Some(ChangeCause::Fire));
        drop(fresh);
        assert_eq!(current(), None);

        let mut leaked: Option<Entered> = None;
        scope(
            || ChangeCause::Command,
            || {
                set_active(false);
                set_active(true);
                leaked = Some(enter(ChangeCause::Fluid));
            },
        );
        assert_eq!(current(), Some(ChangeCause::Fluid));
        drop(leaked);
        assert_eq!(current(), None);
        set_active(false);
    }

    #[test]
    fn a_stale_guard_after_an_out_of_order_drop_never_truncates_new_causes_at_its_depth() {
        set_active(true);
        let outer = enter(ChangeCause::Fluid);
        let stale_inner = enter(ChangeCause::Piston);
        // Out-of-order drop removes both entries; the inner guard is now stale.
        drop(outer);
        assert_eq!(current(), None);
        // New causes reuse the stale guard's exact stack depth (2).
        let fresh_outer = enter(ChangeCause::Natural);
        let fresh_inner = enter(ChangeCause::Fire);
        drop(stale_inner);
        assert_eq!(current(), Some(ChangeCause::Fire));
        drop(fresh_inner);
        assert_eq!(current(), Some(ChangeCause::Natural));
        drop(fresh_outer);
        assert_eq!(current(), None);
        set_active(false);
    }

    #[test]
    fn bedrock_kinds_are_trimmed_lowercased_and_empty_explosion_kinds_name_no_source() {
        assert_eq!(
            ChangeCause::bedrock_entity(" Creeper ", 9),
            ChangeCause::Entity {
                kind: "minecraft:creeper".to_string(),
                uuid: 9,
            }
        );
        assert_eq!(
            ChangeCause::bedrock_explosion(Some("  "), None),
            ChangeCause::Explosion {
                kind: None,
                uuid: None,
            }
        );
    }
}
