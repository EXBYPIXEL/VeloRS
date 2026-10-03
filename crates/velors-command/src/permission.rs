//! Operator, whitelist, and ban stores.
//!
//! Layout follows BDS/pmmp: an ops list mapping player name → op level, a
//! whitelist (name set), and player/IP ban sets. These are the in-memory
//! models with a plain-text/JSON-agnostic API; the binary loads and persists
//! them to the `[permissions]` file paths. Name lookups are case-insensitive,
//! matching how Bedrock treats gamertags.

use std::collections::{HashMap, HashSet};

use crate::sender::PermissionLevel;

/// The operator list: player name → permission level.
#[derive(Debug, Default, Clone)]
pub struct OpList {
    ops: HashMap<String, u8>,
}

impl OpList {
    /// An empty op list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Grants `name` operator status at `level`.
    pub fn add(&mut self, name: &str, level: PermissionLevel) {
        self.ops.insert(name.to_ascii_lowercase(), level.as_level());
    }

    /// Revokes `name`'s operator status; returns whether they were an op.
    pub fn remove(&mut self, name: &str) -> bool {
        self.ops.remove(&name.to_ascii_lowercase()).is_some()
    }

    /// The permission level for `name`: their op level, or the `default` for
    /// non-operators.
    pub fn level_of(&self, name: &str, default: PermissionLevel) -> PermissionLevel {
        self.ops
            .get(&name.to_ascii_lowercase())
            .map_or(default, |&l| PermissionLevel::from_level(l))
    }

    /// Whether `name` is an operator.
    pub fn is_op(&self, name: &str) -> bool {
        self.ops.contains_key(&name.to_ascii_lowercase())
    }

    /// All operators as (name, level) pairs.
    pub fn entries(&self) -> impl Iterator<Item = (&str, PermissionLevel)> {
        self.ops
            .iter()
            .map(|(n, &l)| (n.as_str(), PermissionLevel::from_level(l)))
    }
}

/// The whitelist: the set of names allowed to join when whitelisting is on.
#[derive(Debug, Default, Clone)]
pub struct Whitelist {
    names: HashSet<String>,
}

impl Whitelist {
    /// An empty whitelist.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `name`.
    pub fn add(&mut self, name: &str) {
        self.names.insert(name.to_ascii_lowercase());
    }

    /// Removes `name`; returns whether it was present.
    pub fn remove(&mut self, name: &str) -> bool {
        self.names.remove(&name.to_ascii_lowercase())
    }

    /// Whether `name` is whitelisted.
    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(&name.to_ascii_lowercase())
    }

    /// All whitelisted names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }
}

/// A set of banned player names or IPs (used for both).
#[derive(Debug, Default, Clone)]
pub struct BanList {
    banned: HashMap<String, Option<String>>,
}

impl BanList {
    /// An empty ban list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Bans `key` (a name or IP) with an optional reason.
    pub fn ban(&mut self, key: &str, reason: Option<String>) {
        self.banned.insert(key.to_ascii_lowercase(), reason);
    }

    /// Lifts a ban; returns whether one existed.
    pub fn pardon(&mut self, key: &str) -> bool {
        self.banned.remove(&key.to_ascii_lowercase()).is_some()
    }

    /// Whether `key` is banned.
    pub fn is_banned(&self, key: &str) -> bool {
        self.banned.contains_key(&key.to_ascii_lowercase())
    }

    /// The reason for a ban, if any.
    pub fn reason(&self, key: &str) -> Option<&str> {
        self.banned
            .get(&key.to_ascii_lowercase())
            .and_then(|r| r.as_deref())
    }

    /// All bans as (key, reason) pairs.
    pub fn entries(&self) -> impl Iterator<Item = (&str, Option<&str>)> {
        self.banned.iter().map(|(k, r)| (k.as_str(), r.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_are_case_insensitive_and_level_defaults() {
        let mut ops = OpList::new();
        ops.add("Steve", PermissionLevel::Host);
        assert!(ops.is_op("steve"));
        assert_eq!(
            ops.level_of("STEVE", PermissionLevel::Normal),
            PermissionLevel::Host
        );
        assert_eq!(
            ops.level_of("alex", PermissionLevel::Normal),
            PermissionLevel::Normal,
            "non-ops get the default"
        );
        assert!(ops.remove("steve"));
        assert!(!ops.is_op("steve"));
    }

    #[test]
    fn whitelist_membership() {
        let mut wl = Whitelist::new();
        wl.add("Alex");
        assert!(wl.contains("alex"));
        assert!(!wl.contains("herobrine"));
        assert!(wl.remove("ALEX"));
        assert!(!wl.contains("alex"));
    }

    #[test]
    fn bans_carry_reasons() {
        let mut bans = BanList::new();
        bans.ban("Griefer", Some("griefing".into()));
        assert!(bans.is_banned("griefer"));
        assert_eq!(bans.reason("griefer"), Some("griefing"));
        assert!(bans.pardon("GRIEFER"));
        assert!(!bans.is_banned("griefer"));
    }
}
