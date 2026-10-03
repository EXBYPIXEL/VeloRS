//! Command senders and permission levels.
//!
//! `PermissionLevel` mirrors BDS/pmmp operator tiers (0 = normal player,
//! 4 = owner/console). A [`CommandSender`] abstracts whoever ran a command —
//! a player, the console, or a command block — so command implementations
//! never touch the network layer directly; they read the sender's identity and
//! permission and push feedback back through it.

/// Operator permission tiers (BDS `player-permission-level` / op levels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum PermissionLevel {
    /// Normal player (no operator commands).
    Normal = 0,
    /// Moderator-level operator.
    Operator = 1,
    /// Higher operator tier.
    Admin = 2,
    /// Host-level operator.
    Host = 3,
    /// Console / owner: everything.
    Owner = 4,
}

impl PermissionLevel {
    /// The level for a numeric op level (clamped to the valid range).
    pub fn from_level(level: u8) -> Self {
        match level {
            0 => PermissionLevel::Normal,
            1 => PermissionLevel::Operator,
            2 => PermissionLevel::Admin,
            3 => PermissionLevel::Host,
            _ => PermissionLevel::Owner,
        }
    }

    /// The numeric op level.
    pub fn as_level(self) -> u8 {
        self as u8
    }

    /// Whether this level meets or exceeds `required`.
    pub fn allows(self, required: PermissionLevel) -> bool {
        self >= required
    }
}

/// Where a command came from and how to talk back to it.
///
/// Implemented by the player session, the console, and command blocks. Command
/// logic reads `name`/`permission`/`position` and calls `send_message` for
/// feedback; the concrete world/entity mutations happen through handles the
/// dispatcher supplies, not through the sender.
pub trait CommandSender {
    /// The sender's display name (`Console` for the server console).
    fn name(&self) -> &str;
    /// The sender's permission level.
    fn permission(&self) -> PermissionLevel;
    /// The sender's world position, if it has one (players/command blocks).
    fn position(&self) -> Option<(f64, f64, f64)>;
    /// Sends a feedback message to the sender.
    fn send_message(&mut self, message: &str);
    /// Whether the sender is a player (vs. console/command block).
    fn is_player(&self) -> bool {
        self.position().is_some()
    }
}

/// A simple console sender: owner permission, no position, captures output.
///
/// Used for the server console and for tests; game players implement
/// [`CommandSender`] on their session.
#[derive(Debug, Default)]
pub struct ConsoleSender {
    /// Lines this sender has been sent (most recent last).
    pub output: Vec<String>,
}

impl CommandSender for ConsoleSender {
    fn name(&self) -> &str {
        "Console"
    }
    fn permission(&self) -> PermissionLevel {
        PermissionLevel::Owner
    }
    fn position(&self) -> Option<(f64, f64, f64)> {
        None
    }
    fn send_message(&mut self, message: &str) {
        self.output.push(message.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_levels_order_and_gate() {
        assert!(PermissionLevel::Owner.allows(PermissionLevel::Operator));
        assert!(!PermissionLevel::Normal.allows(PermissionLevel::Operator));
        assert!(PermissionLevel::Operator.allows(PermissionLevel::Operator));
        assert_eq!(PermissionLevel::from_level(9), PermissionLevel::Owner);
        assert_eq!(PermissionLevel::from_level(0).as_level(), 0);
    }

    #[test]
    fn console_sender_is_owner_and_captures_output() {
        let mut console = ConsoleSender::default();
        assert_eq!(console.permission(), PermissionLevel::Owner);
        assert!(!console.is_player());
        console.send_message("hello");
        assert_eq!(console.output, vec!["hello".to_string()]);
    }
}
