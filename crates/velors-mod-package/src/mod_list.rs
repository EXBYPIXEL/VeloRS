//! Installed-mod list records vendored code names (upstream
//! `mod_list.rs`); the list itself is not read by the shim.

/// The screens in which two mappings can conflict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyConflictContext {
    #[default]
    Universal,
    InGame,
    Gui,
}

impl KeyConflictContext {
    pub fn conflicts(self, other: Self) -> bool {
        self == Self::Universal || other == Self::Universal || self == other
    }
}

/// Compare bindings, excluding unbound keys and pairs that are both at
/// default. (Upstream semantics.)
pub fn bindings_conflict(
    (key, modifiers, context, at_default): (&str, u32, KeyConflictContext, bool),
    (other_key, other_modifiers, other_context, other_default): (
        &str,
        u32,
        KeyConflictContext,
        bool,
    ),
) -> bool {
    // Configs also spell "unbound" as an empty/whitespace key, and may pad
    // names; normalize before comparing so unbound bindings never conflict
    // with each other and a padded real key still matches its unpadded twin.
    let key = key.trim();
    let other_key = other_key.trim();
    !key.is_empty()
        && key != "key.keyboard.unknown"
        && key == other_key
        && modifiers == other_modifiers
        && context.conflicts(other_context)
        && (!at_default || !other_default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbound_keys_never_conflict() {
        // Empty / whitespace-only keys are unbound, like the unknown key.
        for unbound in ["", "   ", "key.keyboard.unknown", " key.keyboard.unknown "] {
            assert!(!bindings_conflict(
                (unbound, 0, KeyConflictContext::Universal, false),
                (unbound, 0, KeyConflictContext::Universal, false),
            ));
        }
    }

    #[test]
    fn padded_real_key_conflicts_with_unpadded() {
        assert!(bindings_conflict(
            (" key.keyboard.space ", 0, KeyConflictContext::InGame, false),
            ("key.keyboard.space", 0, KeyConflictContext::Universal, true),
        ));
        // Both at default, and disjoint contexts, still do not conflict.
        assert!(!bindings_conflict(
            ("key.keyboard.space", 0, KeyConflictContext::InGame, true),
            ("key.keyboard.space", 0, KeyConflictContext::InGame, true),
        ));
        assert!(!bindings_conflict(
            ("key.keyboard.space", 0, KeyConflictContext::InGame, false),
            ("key.keyboard.space", 0, KeyConflictContext::Gui, false),
        ));
    }
}
