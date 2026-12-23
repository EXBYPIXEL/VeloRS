//! Shim records for the LAN hub surface gameplay names (upstream
//! `horizon-client/src/lan/hub.rs`). The hub itself — connections, guest
//! state, tracking passes — is the Java client's multiplayer host; the
//! Bedrock server owns networking in `src/`. Here `Hub` is an empty host:
//! no guests, no tracking pass yet, nobody riding. `HostEvent` keeps the
//! upstream variant shapes gameplay matches on, with payloads it only
//! names replaced by opaque boxes. See PROVENANCE.md.
use std::collections::HashSet;

/// One connected guest, as far as vendored gameplay reads it.
#[derive(Clone, Debug, Default)]
pub struct Guest {
    pub name: String,
    pub position: [f64; 3],
    pub view_distance: i32,
    pub tracker: Tracker,
}

/// What one guest's client tracks.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    tracked: HashSet<i32>,
}
impl Tracker {
    pub fn is_tracking(&self, id: i32) -> bool {
        self.tracked.contains(&id)
    }
}

/// The guests of a hub, indexed as gameplay indexes them.
#[derive(Clone, Debug, Default)]
pub struct Guests {
    list: Vec<Guest>,
}
impl Guests {
    pub fn simulation_indexed_iter(&self) -> impl Iterator<Item = (usize, &Guest)> {
        self.list.iter().enumerate()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    /// The guest at `i`, or `None` when `i` is out of bounds. Callers
    /// holding an index captured earlier (e.g. a tracking pass's viewer
    /// list) must use this rather than `Index`, which panics if the
    /// guest list has since shrunk.
    pub fn get(&self, i: usize) -> Option<&Guest> {
        self.list.get(i)
    }
}
impl std::ops::Index<usize> for Guests {
    type Output = Guest;
    fn index(&self, i: usize) -> &Guest {
        &self.list[i]
    }
}

/// Who rides whom.
#[derive(Clone, Debug, Default)]
pub struct Riding;
impl Riding {
    pub fn passengers(&self, _id: i32) -> &[i32] {
        &[]
    }
}

/// The hub's level configuration, as far as gameplay reads it.
#[derive(Clone, Debug, Default)]
pub struct HubConfig {
    pub dimension: String,
}

/// The multiplayer host. Empty in the shim: no guests ever join it.
#[derive(Clone, Debug, Default)]
pub struct Hub {
    pub guests: Guests,
    pub riding: Riding,
    pub config: HubConfig,
}
impl Hub {
    /// Whether a client views this level from another level. None does here.
    pub fn viewed_here(&self) -> bool {
        false
    }
    /// The level's tracking passes so far; None before its tracking ran.
    pub fn tracking_ticks(&self) -> Option<u32> {
        None
    }
    /// Whether the level's tracker runs for `guest`.
    pub fn watches(&self, _guest: &Guest) -> bool {
        false
    }
}

/// A packet a guest sent, named for slow-tick notes.
#[derive(Clone, Debug)]
pub struct PacketName(pub &'static str);
impl PacketName {
    pub fn name(&self) -> &'static str {
        self.0
    }
}

/// What the hub hands the game. Variant shapes mirror upstream; payloads
/// gameplay only names are opaque.
pub enum HostEvent {
    InputCredits(Box<()>),
    RawPayload(Box<()>),
    /// A guest entered the world; load their saved state.
    Joined(u32),
    /// A guest left (state to save, entities to drop).
    Left(Box<Guest>),
    Packet(u32, Box<PacketName>),
    TickEnd(u32),
    ClientInformation(u32, Box<()>, Box<()>),
    /// A changed movement report is held for the game to rule on.
    PlayerMove(u32),
    /// A player's packet is held for the game to rule on.
    PacketHeard(u32),
    PlayerMovePacket {
        conn: u32,
        to: [f64; 3],
        to_rotation: [f32; 2],
        on_ground: bool,
        has_position: bool,
        has_rotation: bool,
    },
    Jump {
        conn: u32,
        from: [f64; 3],
        yaw: f32,
    },
    /// A guest's client finished loading the level around them.
    PlayerLoaded(u32),
    RecipeBookSettings {
        conn: u32,
        book: i32,
        open: bool,
        filtering: bool,
    },
    Sneak {
        conn: u32,
        sneaking: bool,
    },
    Input {
        conn: u32,
        flags: i32,
    },
    Pong {
        conn: u32,
        id: i32,
    },
    Kicked {
        conn: u32,
        player: u128,
        name: String,
        reason: String,
    },
    Flight {
        conn: u32,
        flying: bool,
    },
    Chat {
        line: String,
        secure: bool,
    },
    PlayerChat {
        sender: u128,
        text: String,
    },
    ChatSubmitted {
        message: Box<()>,
        bound: Box<()>,
        name: String,
    },
    ChatSessionStarted(Box<()>),
    Warn(String),
    Error(String),
    Ban {
        uuid: u128,
        name: String,
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guests(names: &[&str]) -> Guests {
        Guests {
            list: names
                .iter()
                .map(|name| Guest {
                    name: (*name).to_owned(),
                    ..Guest::default()
                })
                .collect(),
        }
    }

    #[test]
    fn get_returns_none_for_stale_or_out_of_bounds_index() {
        // The empty shim hub and a list that shrank after an index was
        // captured must yield None, not the Index panic.
        assert!(Guests::default().get(0).is_none());
        let shrunk = guests(&["only"]);
        assert!(shrunk.get(1).is_none());
        assert!(shrunk.get(usize::MAX).is_none());
    }

    #[test]
    fn get_agrees_with_index_in_bounds() {
        let guests = guests(&["first", "second"]);
        assert_eq!(guests.len(), 2);
        for (i, guest) in guests.simulation_indexed_iter() {
            assert_eq!(guests.get(i).map(|g| g.name.as_str()), Some(guest.name.as_str()));
            assert_eq!(guests[i].name, guest.name);
        }
    }
}
