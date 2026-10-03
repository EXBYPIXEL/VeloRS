//! The experimental `@minecraft/server` Script API tier map.
//!
//! Behavior packs may ship script modules (JavaScript against Mojang's
//! `@minecraft/server` / `@minecraft/server-ui` modules). Velors embeds a JS
//! engine (QuickJS or V8, chosen by `[behavior-packs.scripting] engine`) behind
//! the `script-engine` feature; this module is the part that must be correct
//! regardless of the JS toolchain: the **tier map** that decides which API
//! symbols the host binds and which throw a clear error.
//!
//! Tiers follow the master plan: **Tier 1** = world, events, entities, players
//! basics + the `system` scheduler; **Tier 2** = dynamic properties and the
//! `@minecraft/server-ui` forms; everything else (GameTest, editor, net,
//! reflection-style internals) is **unsupported** and throws with a message
//! naming the exact symbol — never a silent no-op. Symbol names are the real
//! ones from the Bedrock Creator docs (learn.microsoft.com/minecraft/creator).

/// The support tier of a Script API symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScriptTier {
    /// World, events, entities, players, and the `system` scheduler — bound.
    Tier1,
    /// Dynamic properties and `@minecraft/server-ui` forms — bound.
    Tier2,
    /// Not implemented (GameTest, editor, `@minecraft/server-net`, …) — the
    /// binding throws a clear error when the script touches it.
    Unsupported,
}

impl ScriptTier {
    /// Whether the host binds this symbol to a native implementation.
    pub fn is_supported(self) -> bool {
        !matches!(self, ScriptTier::Unsupported)
    }
}

/// Looks up the support tier for a `@minecraft/server` (or `-ui`) symbol,
/// written dotted as it appears in scripts (`world.sendMessage`,
/// `system.runInterval`, `ActionFormData.show`).
///
/// Unknown symbols default to [`ScriptTier::Unsupported`] — the engine never
/// binds a symbol it doesn't explicitly implement.
pub fn api_tier(symbol: &str) -> ScriptTier {
    // Explicit by design: listing a symbol here is a deliberate statement that
    // the host binds it. Grouped by the object it hangs off.
    match symbol {
        // --- Tier 1: world + globals ---
        "world.sendMessage"
        | "world.getDimension"
        | "world.getAllPlayers"
        | "world.getPlayers"
        | "world.getEntity"
        // --- Tier 1: events (after/before) ---
        | "world.afterEvents.playerJoin"
        | "world.afterEvents.playerLeave"
        | "world.afterEvents.playerSpawn"
        | "world.afterEvents.entityHurt"
        | "world.afterEvents.entityDie"
        | "world.afterEvents.playerBreakBlock"
        | "world.afterEvents.playerPlaceBlock"
        | "world.afterEvents.chatSend"
        | "world.beforeEvents.chatSend"
        // --- Tier 1: system scheduler ---
        | "system.run"
        | "system.runTimeout"
        | "system.runInterval"
        | "system.clearRun"
        | "system.currentTick"
        // --- Tier 1: dimension ---
        | "Dimension.getBlock"
        | "Dimension.setBlockType"
        | "Dimension.setBlockPermutation"
        | "Dimension.spawnEntity"
        | "Dimension.spawnItem"
        | "Dimension.getEntities"
        // --- Tier 1: entity / player basics ---
        | "Entity.teleport"
        | "Entity.kill"
        | "Entity.remove"
        | "Entity.applyDamage"
        | "Entity.applyImpulse"
        | "Entity.getComponent"
        | "Entity.addTag"
        | "Entity.getTags"
        | "Entity.hasTag"
        | "Player.sendMessage"
        | "Player.getGameMode"
        | "Player.setGameMode"
        | "Player.getComponent"
        // --- Tier 1: block / item basics ---
        | "Block.setType"
        | "Block.setPermutation"
        | "ItemStack.constructor"
        | "ItemStack.setLore" => ScriptTier::Tier1,

        // --- Tier 2: dynamic properties ---
        "world.setDynamicProperty"
        | "world.getDynamicProperty"
        | "world.getDynamicPropertyIds"
        | "world.clearDynamicProperties"
        | "Entity.setDynamicProperty"
        | "Entity.getDynamicProperty"
        // --- Tier 2: @minecraft/server-ui forms ---
        | "ActionFormData.show"
        | "ActionFormData.button"
        | "ActionFormData.title"
        | "ActionFormData.body"
        | "ModalFormData.show"
        | "ModalFormData.textField"
        | "ModalFormData.toggle"
        | "ModalFormData.slider"
        | "ModalFormData.dropdown"
        | "MessageFormData.show"
        | "MessageFormData.button1"
        | "MessageFormData.button2" => ScriptTier::Tier2,

        // GameTest, editor, @minecraft/server-net, and every unrecognized
        // symbol fall through to unsupported.
        _ => ScriptTier::Unsupported,
    }
}

/// The error a script binding throws when it touches an unsupported symbol.
///
/// The JS host raises this text as an `Error`, so a pack author sees exactly
/// which symbol is missing instead of a silent no-op or a cryptic `undefined`.
pub fn unsupported_message(symbol: &str) -> String {
    format!(
        "@minecraft/server symbol `{symbol}` is not implemented by the Velors \
         Script API (experimental, tiered); GameTest, editor, and net modules \
         are out of scope for 1.0"
    )
}

/// Resolves a symbol to its tier, returning an error message for the JS host to
/// throw when the symbol is unsupported.
pub fn resolve(symbol: &str) -> Result<ScriptTier, String> {
    let tier = api_tier(symbol);
    if tier.is_supported() {
        Ok(tier)
    } else {
        Err(unsupported_message(symbol))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier1_basics_are_bound() {
        assert_eq!(api_tier("world.sendMessage"), ScriptTier::Tier1);
        assert_eq!(api_tier("system.runInterval"), ScriptTier::Tier1);
        assert_eq!(api_tier("world.afterEvents.playerJoin"), ScriptTier::Tier1);
        assert_eq!(api_tier("Entity.teleport"), ScriptTier::Tier1);
        assert!(api_tier("Dimension.spawnEntity").is_supported());
    }

    #[test]
    fn tier2_dynamic_properties_and_ui_are_bound() {
        assert_eq!(api_tier("world.setDynamicProperty"), ScriptTier::Tier2);
        assert_eq!(api_tier("ActionFormData.show"), ScriptTier::Tier2);
        assert_eq!(api_tier("ModalFormData.slider"), ScriptTier::Tier2);
        assert!(api_tier("Entity.getDynamicProperty").is_supported());
    }

    #[test]
    fn unsupported_symbols_resolve_to_a_clear_error() {
        assert_eq!(api_tier("GameTest.register"), ScriptTier::Unsupported);
        assert_eq!(api_tier("HttpRequest.constructor"), ScriptTier::Unsupported);
        assert!(!api_tier("world.totallyMadeUp").is_supported());

        let err = resolve("GameTest.register").unwrap_err();
        assert!(err.contains("GameTest.register"));
        assert!(err.contains("not implemented"));
    }

    #[test]
    fn supported_symbols_resolve_to_their_tier() {
        assert_eq!(resolve("world.sendMessage"), Ok(ScriptTier::Tier1));
        assert_eq!(resolve("ActionFormData.show"), Ok(ScriptTier::Tier2));
    }
}
