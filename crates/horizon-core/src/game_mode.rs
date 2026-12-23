//! The game modes shared by command parsing, gameplay and the mod API.
//!
//! One owner for mode identity and the vanilla ability matrix:
//! the strict lookups mirror vanilla `GameType` /
//! `GameModeArgument` exactly, `GameMode::update_player_abilities`
//! mirrors `GameType.updatePlayerAbilities`,
//! [`GameMode::rules`] derives the full Bedrock gameplay rule
//! matrix from those predicates/abilities,
//! [`GameMode::bedrock_abilities`] layers the Bedrock
//! `UpdateAbilities` bool set over both, and the Bedrock
//! boundary helpers
//! ([`GameMode::from_id_clamped`],
//! [`GameMode::from_bedrock_wire_id`],
//! [`GameMode::from_bedrock_command_name`],
//! [`GameMode::is_bedrock_default_command_name`]) hold the
//! harmonization the Bedrock callers rely on, so no caller
//! re-derives ids, names,
//! clamping or command aliases locally.
//!
//! Visibility audit (grep over `src/` + `crates/`, this file
//! excluded): no vendored-only `pub` surface remains that this
//! file alone can demote. Every `pub` method/const (`ALL`,
//! `BEDROCK_COMMAND_VALUES`, `id`, `bedrock_id_from_raw_id`,
//! `from_id`, `from_id_clamped`, `name`, `bedrock_display_name`,
//! `by_id`, `is_survival`, `is_creative`, `is_spectator`,
//! `rules`, `bedrock_abilities`,
//! `bedrock_abilities_from_raw_id`, `from_name`,
//! `from_bedrock_command_name`) and every
//! `BedrockGameModeAbilities` field, and every other
//! `GameModeRules` field besides the six named below, has a
//! production-cfg caller outside this crate (root `src/`
//! player/packets/gameplay/commands/config/raknet/entities
//! and horizon-command args/
//! selector); `GameMode`, `GameModeRules` and
//! `BedrockGameModeAbilities` must stay `pub` as the return
//! types of those callers' entry points, and enum variants
//! cannot be demoted individually. The only test-only
//! `GameModeRules` fields with no external production reader —
//! `instant_break`, `collides_with_blocks`, `can_drop_item` —
//! are already compile-enforced below (`pub` only under
//! test/test-support, `pub(crate)` otherwise; the latter two
//! carry a field-local `allow(dead_code)` because nothing
//! in-crate reads them in production either, while
//! `instant_break` is read by [`GameMode::bedrock_abilities`]
//! as `infinite_resources`). Three further
//! fields are *not* honestly live, but cannot be demoted from
//! this file alone: `open_container` and `noclip` are read
//! externally only by root `gameplay::ability_flags`, and
//! `mob_targetable` only by root `gameplay::mob_can_target`,
//! and neither wrapper has a production caller (tests only);
//! both wrappers are production-cfg code in the root crate, so
//! demoting these fields here would break that build — the
//! integrator must remove or cfg-gate those wrappers first,
//! then these three fields can take the same cfg demotion.
//! One further `pub` is deliberately not live yet:
//! [`GameMode::is_bedrock_default_command_name`] has no
//! production caller in this slice. It is the owner-side
//! recognizer for Bedrock's valid `default` / `d` / `5`
//! token, which [`GameMode::from_bedrock_command_name`]
//! must keep returning `None` for because default is not a
//! concrete mode. The integrator must wire it into the
//! `/gamemode` and selector `m=` / `gamemode=` paths
//! before this surface can be called live; until then it
//! is test-pinned only, not production-proven.
//! One more `pub` is deliberately not live yet:
//! [`GameMode::from_bedrock_wire_id`], the strict inverse
//! of the wire renumbering, has no production caller in
//! this slice. The Bedrock `level.dat` `GameType` field
//! carries wire numbering (0/1/2, `5` default, `6`
//! spectator; `3`/`4` are the legacy viewer values), but
//! root `persistence::WorldStateRecord` still writes the
//! clamped internal id there (spectator stored as `3`,
//! Bedrock's survival-viewer value) and reads it back
//! through [`GameMode::from_id_clamped`], so a real
//! Bedrock world's `5` (default) and `3`/`4` (viewer)
//! all load as spectator. The integrator must write
//! `GameType` through [`GameMode::bedrock_id_from_raw_id`]
//! and read it through [`GameMode::from_bedrock_wire_id`]
//! with a caller-owned fallback for `None` (`5` follows
//! the world default, it is not spectator), and likewise
//! route root `packets::set_default_game_type_packet`
//! (currently raw, tests only) through
//! [`GameMode::bedrock_id_from_raw_id`]. Until then this
//! surface is test-pinned only, not production-proven.
//! Duplicate owners outside this file (integrator-owned, not
//! fixable here): `gameplay::ability_flags` restates
//! build/mine/infinite-resources from raw mode constants
//! instead of calling [`GameMode::bedrock_abilities`], and
//! the live mob-targeting path in root `entities.rs` /
//! `server.rs` restates `gamemode == 0 || gamemode == 2`
//! instead of `mob_targetable` / [`GameMode::is_survival`] —
//! which also diverges on corrupt ids (raw `-1` is
//! untargetable there, clamped survival here). Until those
//! callers route through this owner, `open_container`,
//! `noclip` and `mob_targetable` stay `pub` as above.

/// A player's game mode (vanilla's `GameType`).
// exhaustive: GameType is the fixed set of four vanilla modes, not an extensible registry
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GameMode {
    /// Survival mode.
    Survival,
    /// Creative mode.
    Creative,
    /// Adventure mode.
    Adventure,
    /// Spectator mode.
    Spectator,
}

/// The vanilla `Abilities` fields `GameType` owns, as written by
/// `GameMode::update_player_abilities`. Bedrock-only ability
/// bits (no-clip, doors/containers, operator, speeds) stay with
/// the Bedrock caller; this is the copied Java matrix it must
/// not re-derive from raw mode ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GameModeAbilities {
    /// `Abilities.mayfly`: creative and spectator may fly
    /// (Bedrock `allow_flight`).
    may_fly: bool,
    /// `Abilities.instabuild`: creative only (Bedrock
    /// `infinite_resources` / instant break).
    instabuild: bool,
    /// `Abilities.invulnerable`: creative and spectator.
    invulnerable: bool,
    /// `Abilities.flying` after the update: forced on for
    /// spectator, preserved for creative, forced off otherwise.
    flying: bool,
    /// `Abilities.mayBuild`: survival and creative; adventure
    /// and spectator are block-breaking restricted.
    may_build: bool,
}

/// The Bedrock `UpdateAbilities` bool layer for one mode,
/// derived in [`GameMode::bedrock_abilities`] from the copied
/// `GameType.updatePlayerAbilities` matrix plus the Bedrock
/// rule gates. This is the single harmonization both Bedrock
/// derivations (the live player abilities and the packet
/// encoder's `PlayerState` wrapper) layer their constant bits
/// (lightning/muted/world-builder/privileged-builder, speeds)
/// over, so build/mine/doors/containers/attack/no-clip can
/// never drift between physics gates and wire bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockGameModeAbilities {
    /// `ABILITY_BUILD`: `mayBuild`.
    pub build: bool,
    /// `ABILITY_MINE`: `mayBuild`.
    pub mine: bool,
    /// `ABILITY_DOORS`: hand interaction (spectator: no).
    pub doors: bool,
    /// `ABILITY_CONTAINERS`: container opening (spectator: no).
    pub containers: bool,
    /// `ABILITY_ATTACK_PLAYERS` (spectator: no).
    pub attack_players: bool,
    /// `ABILITY_ATTACK_MOBS` (spectator: no).
    pub attack_mobs: bool,
    /// `ABILITY_OPERATOR`: the caller's op flag, passed through.
    pub operator: bool,
    /// `ABILITY_TELEPORT`: follows `operator` in Bedrock.
    pub teleport: bool,
    /// `ABILITY_INVULNERABLE`: creative and spectator.
    pub invulnerable: bool,
    /// `ABILITY_FLYING` after `updatePlayerAbilities`:
    /// spectator forced on, creative keeps the stored toggle,
    /// survival/adventure forced off.
    pub flying: bool,
    /// `ABILITY_ALLOW_FLIGHT`: `mayfly` (creative/spectator).
    pub allow_flight: bool,
    /// `ABILITY_INFINITE_RESOURCES`: `instabuild` (creative).
    pub infinite_resources: bool,
    /// `ABILITY_NO_CLIP`: spectator only.
    pub no_clip: bool,
}

/// The full per-mode gameplay rule matrix, derived in
/// [`GameMode::rules`] from the copied `GameType` predicates
/// and ability matrix above. This is the Bedrock harmonization
/// surface (attack/interact/pickup/sleep/... gates Bedrock
/// callers apply per packet); it lives here, beside the mode
/// identity it derives from, so no caller restates a second
/// hand-written matrix that can drift from `is_survival` /
/// `is_creative` / `is_block_breaking_restricted` /
/// `update_player_abilities`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameModeRules {
    /// May melee mobs (spectator: no).
    pub attack_mob: bool,
    /// May melee players (spectator: no).
    pub attack_player: bool,
    /// General block breaking (`mayBuild`; adventure's
    /// `CanDestroy` list is a per-block exception above this).
    pub break_block: bool,
    /// Creative instant break (`instabuild`). No production
    /// caller reads this field (grep over `src/` + `crates/`:
    /// only `src/gameplay.rs` tests and this file's tests), so
    /// it is `pub` only under test/test-support and
    /// `pub(crate)` in production builds.
    #[cfg(any(test, feature = "test-support"))]
    pub instant_break: bool,
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) instant_break: bool,
    /// General block placing (`mayBuild`; adventure's
    /// `CanPlaceOn` list is a per-block exception above this).
    pub place_block: bool,
    /// Doors/buttons/levers/containers/beds and other hand use
    /// (spectator: no).
    pub interact_block: bool,
    /// May open containers (spectator: no).
    pub open_container: bool,
    /// Feed/tame/trade/mount/frame/vehicle pop-off etc.
    /// (spectator: no).
    pub interact_entity: bool,
    /// Eat/drink/throw/shoot/shield-raise in air
    /// (spectator: no).
    pub use_item: bool,
    /// May pick up dropped items (spectator: no).
    pub pickup_item: bool,
    /// May pick up experience orbs (spectator: no).
    pub pickup_xp: bool,
    /// Ordinary damage (mob/player/fall/fire/...): survival
    /// and adventure. Creative and spectator still take void
    /// and `/kill`; that bypass is the damage caller's cause
    /// check, above this.
    pub takes_damage: bool,
    /// Hunger drains: survival and adventure.
    pub hunger_drains: bool,
    /// May fly (`Abilities.mayfly`): creative and spectator.
    pub can_fly: bool,
    /// Spectator flight is forced on, not toggleable off.
    pub forced_fly: bool,
    /// Spectator no-clip.
    pub noclip: bool,
    /// Collides with blocks (spectator: no). Test-only surface
    /// like `instant_break`: no production reader in `src/` or
    /// `crates/`, only tests.
    #[cfg(any(test, feature = "test-support"))]
    pub collides_with_blocks: bool,
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // test-only reader; see field doc above
    pub(crate) collides_with_blocks: bool,
    /// Mob AI may target this player: survival and adventure.
    pub mob_targetable: bool,
    /// Spectator invisibility.
    pub invisible: bool,
    /// Item count / durability is spent on use: survival and
    /// adventure.
    pub consumes_items: bool,
    /// May sleep in a bed (spectator: no).
    pub can_sleep: bool,
    /// May drop items (spectator: no). Test-only surface like
    /// `instant_break`: no production reader in `src/` or
    /// `crates/`, only tests.
    #[cfg(any(test, feature = "test-support"))]
    pub can_drop_item: bool,
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // test-only reader; see field doc above
    pub(crate) can_drop_item: bool,
    /// May modify their inventory (spectator: no).
    pub can_modify_inventory: bool,
    /// May pick-block (spectator: no).
    pub can_pick_block: bool,
}

impl GameMode {
    /// Every mode, in id order.
    pub const ALL: [Self; 4] = [
        Self::Survival,
        Self::Creative,
        Self::Adventure,
        Self::Spectator,
    ];

    /// The values the Bedrock `GameMode` command enum advertises,
    /// in wire order: `default`, `creative`, `spectator`,
    /// `survival`, `adventure`, then the short forms
    /// `d` / `c` / `s` / `a` (Microsoft Learn `gamemode`
    /// command, `GameMode` enum; no spectator short form —
    /// `sp` is Java-only). Numeric ids are not enum values:
    /// Bedrock carries them on the separate
    /// `<gameMode: int>` overload (`0` / `1` / `2`, `5` for
    /// default; spectator has no numeric command token, and
    /// `6` is only the wire `GameType` value in
    /// `Self::bedrock_id`). `default` / `d` name the world
    /// default, not a mode, so
    /// [`Self::from_bedrock_command_name`] stays `None` for
    /// them; [`Self::is_bedrock_default_command_name`]
    /// distinguishes that valid token from junk so the
    /// caller holding the world default can resolve it
    /// without restating the aliases. Single owner of that
    /// list — the AvailableCommands
    /// enum table references this instead of restating it;
    /// the old names + `0`-`3` + `s` / `c` / `a` list was a
    /// shape no Bedrock client sends or expects, and hid
    /// `default` / `d` from autocomplete entirely.
    pub const BEDROCK_COMMAND_VALUES: [&'static str; 9] = [
        "default",
        Self::Creative.name(),
        Self::Spectator.name(),
        Self::Survival.name(),
        Self::Adventure.name(),
        "d",
        Self::Creative.short_name(),
        Self::Survival.short_name(),
        Self::Adventure.short_name(),
    ];

    /// `GameType.getId`: 0 survival, 1 creative, 2 adventure, 3 spectator.
    /// The Java/internal id. Bedrock's command/selector
    /// integer form shares only `0`/`1`/`2` (spectator has
    /// no numeric token there, `5` is default), and the wire
    /// `GameType` numbering differs for spectator (see
    /// `Self::bedrock_id`), so neither Bedrock surface may
    /// use this value for spectator. `const` so callers
    /// define any id constants from here instead of
    /// restating the numbers.
    ///
    /// `#[inline]`, like [`Self::rules`]: this and the other
    /// small identity/predicate/lookup entry points below
    /// (`from_bedrock_wire_id`, `from_id`,
    /// `from_id_clamped`, `name`, `bedrock_display_name`,
    /// `by_id`, `is_survival`, `is_creative`,
    /// `is_spectator`) are read cross-crate on per-tick /
    /// per-packet paths, but as non-generic `pub` functions
    /// their MIR is not available to downstream crates
    /// without it, so every such read paid a real call and
    /// could not constant-fold for a known mode in a
    /// non-LTO build. The larger command-path parsers
    /// ([`Self::from_name`],
    /// [`Self::from_bedrock_command_name`],
    /// [`Self::is_bedrock_default_command_name`]) stay
    /// un-inlined: cold, and inlining their dispatch/byte
    /// loops would only bloat callers.
    #[inline]
    pub const fn id(self) -> i32 {
        match self {
            Self::Survival => 0,
            Self::Creative => 1,
            Self::Adventure => 2,
            Self::Spectator => 3,
        }
    }

    /// Bedrock wire `GameType` numbering (StartGame /
    /// UpdatePlayerGameType): 0 survival, 1 creative,
    /// 2 adventure, 6 spectator. `5` is Bedrock's `default`
    /// (follow the world default) and `3`/`4` are the legacy
    /// survival/creative-viewer values; none of those is a
    /// mode, so none is produced here. This is *not* the
    /// internal id ([`Self::id`], `3` spectator), and
    /// neither number is a Bedrock command token for
    /// spectator (see [`Self::BEDROCK_COMMAND_VALUES`]:
    /// the enum carries no numbers and the int overload
    /// has no spectator value).
    /// Harmonization beside [`Self::id`] so wire callers never
    /// restate the spectator renumbering.
    ///
    /// `#[inline]`, like [`Self::id`]: this private helper
    /// sits behind the `#[inline]` public entry points
    /// [`Self::bedrock_id_from_raw_id`] and
    /// [`Self::from_bedrock_wire_id`], so without it those
    /// entry points inlined cross-crate only to still pay a
    /// call to this helper in builds where the inliner
    /// declines it (a downstream cdylib harness kept a
    /// `bedrock_id` symbol at opt-level 1/`s` before this
    /// attribute and none after; opt-level 2 already folded
    /// it either way).
    #[inline]
    const fn bedrock_id(self) -> i32 {
        // Only spectator renumbers; every other mode's wire
        // value is its internal id (see the doc above).
        if self.is_spectator() {
            6
        } else {
            self.id()
        }
    }

    /// Wire `GameType` value for a raw internal id, in one step:
    /// normalize with [`Self::from_id_clamped`] (the same
    /// normalization `Player::abilities` applies, so wire bytes
    /// and physics gates agree on a corrupt persisted id), then
    /// renumber with `Self::bedrock_id`. This is the only
    /// conversion wire encoders may use — sending the raw
    /// internal id put spectator on the wire as `3`, Bedrock's
    /// legacy survival-viewer value, instead of `6`, because
    /// `Self::bedrock_id` had no production caller while every
    /// encoder wrote `gamemode` verbatim.
    #[inline]
    pub const fn bedrock_id_from_raw_id(id: i32) -> i32 {
        // Fused form of
        // `Self::from_id_clamped(id).bedrock_id()` (the
        // regression test below pins the two equal over a
        // contiguous raw range plus the extremes, in const
        // context too): only spectator renumbers on the
        // wire (see `Self::bedrock_id`), so every raw id
        // below spectator's internal id is already its
        // wire value once the negative side clamps to
        // survival, and spectator's own id plus everything
        // above it — the clamp's spectator arm — is the
        // spectator wire value. Two compares replace the
        // clamp's `ALL` index (with its bounds check) plus
        // the `is_spectator`/`id` matches in `bedrock_id`,
        // which debug and const evaluation paid in full on
        // every wire encode. Bounds and wire values come
        // from the owners (`id` / `bedrock_id`), never
        // restated numbers, and `#[inline]` matches
        // [`Self::rules`]: cross-crate wire encoders call
        // this per player packet.
        if id < Self::Survival.id() {
            Self::Survival.bedrock_id()
        } else if id < Self::Spectator.id() {
            id
        } else {
            Self::Spectator.bedrock_id()
        }
    }

    /// Strict inverse of `Self::bedrock_id`: the mode a
    /// Bedrock wire `GameType` value names, or `None` for
    /// a value that is not a concrete mode — `5`
    /// (default: follow the world default, which only
    /// the caller holding that default can resolve, like
    /// [`Self::is_bedrock_default_command_name`]), the
    /// legacy viewer values `3`/`4`, and anything else
    /// out of range. This is the only conversion
    /// wire/`level.dat` readers may use: routing those
    /// values through [`Self::from_id_clamped`] instead
    /// loads a Bedrock world's default (`5`) and viewer
    /// (`3`/`4`) game types as spectator, because the
    /// clamp's `> 3` arm cannot tell them from a corrupt
    /// internal id. `const` like the forward conversion,
    /// so the round trip can be pinned at compile time.
    #[inline]
    pub const fn from_bedrock_wire_id(id: i32) -> Option<Self> {
        // Direct dispatch instead of scanning `ALL` by
        // `bedrock_id()`: only spectator renumbers, so
        // every other wire value is its internal id and
        // indexes `ALL` (in id order, const-asserted
        // below) once the spectator wire value and the
        // out-of-range values (`3`/`4`/`5` included) are
        // split off. The bounds come from the owners
        // (`bedrock_id` / `id`), never restated numbers.
        if id == Self::Spectator.bedrock_id() {
            Some(Self::Spectator)
        } else if id >= Self::Survival.id()
            && id < Self::Spectator.id()
        {
            Some(Self::ALL[id as usize])
        } else {
            None
        }
    }

    /// Bedrock numeric command/selector token value for
    /// this mode, if it has one: `0` survival, `1`
    /// creative, `2` adventure, and none for spectator —
    /// Bedrock's int overload is `0`/`1`/`2`/`5`-default
    /// with no spectator value, so the internal id's
    /// decimal spelling (`3`, Java's spectator id) and
    /// the wire `GameType` value (`6`, `Self::bedrock_id`)
    /// are both rejected as command tokens. Not a Bedrock
    /// enum value either (see
    /// [`Self::BEDROCK_COMMAND_VALUES`]: the enum carries
    /// no numbers). Test-only: production reads the same
    /// set as the id range below spectator in
    /// [`Self::from_bedrock_command_name`]'s fused
    /// numeric tail (one range check plus the `ALL`
    /// index instead of this match per token), and the
    /// regression tests below pin that range against
    /// this table so the fold cannot drift from the
    /// values the parser accepts.
    #[cfg(test)]
    const fn command_id_value(self) -> Option<i32> {
        match self {
            Self::Survival => Some(0),
            Self::Creative => Some(1),
            Self::Adventure => Some(2),
            Self::Spectator => None,
        }
    }

    /// Parse the Bedrock `<gameMode: int>` overload by
    /// value, not by exact spelling: an optional ASCII
    /// sign and leading zeroes are integer dressing, so
    /// `+1`, `01` and `-0` name the same modes as
    /// `1`/`1`/`0` (and `+5`/`05` the default token),
    /// exactly as every other Bedrock integer argument
    /// resolves. ASCII digits only — a non-ASCII digit
    /// never aliases a value. `None` therefore also
    /// covers out-of-range magnitudes; both callers
    /// only match `0`/`1`/`2`/`5`, so that is
    /// indistinguishable from returning the magnitude
    /// itself.
    ///
    /// Only magnitudes `0..=5` can match a caller, so
    /// after the sign and the leading zeroes at most
    /// one significant digit may remain: a second
    /// trailing byte is either another digit (magnitude
    /// at least `10`) or junk, and both are `None`, as
    /// is a lone digit past `5`. The zeroes are the
    /// only part scanned byte by byte — they must be,
    /// to tell `000...01` from `000...01x` — and they
    /// are skipped with a plain compare instead of a
    /// serial multiply-add per zero, so a long
    /// zero-padded token costs one cheap step per zero
    /// and an overflowing spelling (`000...06`, a
    /// 30-digit number) can never wrap back into a
    /// valid mode.
    const fn parse_bedrock_command_int(name: &str) -> Option<i32> {
        let bytes = name.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        let mut index = 0;
        let mut negative = false;
        if bytes[0] == b'+' || bytes[0] == b'-' {
            negative = bytes[0] == b'-';
            index = 1;
            if bytes.len() == 1 {
                return None;
            }
        }
        while index < bytes.len() && bytes[index] == b'0' {
            index += 1;
        }
        if index == bytes.len() {
            // Sign and zeroes only: magnitude zero
            // (`-0` included; the sign is dressing).
            return Some(0);
        }
        let byte = bytes[index];
        // `byte` is not `0` (skipped above), so a digit
        // here is the one significant digit: past `5`
        // no caller matches, and anything after it —
        // digit or junk — is likewise `None`.
        if !byte.is_ascii_digit() || byte > b'5' {
            return None;
        }
        if index + 1 != bytes.len() {
            return None;
        }
        let value = (byte - b'0') as i32;
        Some(if negative { -value } else { value })
    }

    /// The mode with `GameType` id `id`, or `None` for an unknown id.
    /// Strict, *unlike* vanilla `GameType.byId` (see [`Self::by_id`]):
    /// callers that must reject corrupt ids use this; boundary code
    /// that historically clamps instead uses [`Self::from_id_clamped`].
    #[inline]
    pub const fn from_id(id: i32) -> Option<Self> {
        // Bounds-check and index `ALL` (in id order,
        // const-asserted below) instead of scanning it by
        // `id()`: the id table keeps one owner and the
        // lookup is one compare pair, not up to four
        // `id()` matches. Same indexing
        // [`Self::from_id_clamped`] already relies on.
        if id >= Self::Survival.id() && id <= Self::Spectator.id() {
            Some(Self::ALL[id as usize])
        } else {
            None
        }
    }

    /// Bedrock boundary normalization of an untrusted/persisted id:
    /// clamp into the mode set (`< 0` survival, `> 3` spectator).
    /// This is the single owner of the clamp gameplay/player
    /// normalization already applies, so an out-of-range value can
    /// never unlock a mode outside the set or be read as survival
    /// by one surface and spectator by another.
    #[inline]
    pub const fn from_id_clamped(id: i32) -> Self {
        // Manual clamp: `Ord::clamp` is not const-stable.
        if id < Self::Survival.id() {
            Self::Survival
        } else if id > Self::Spectator.id() {
            Self::Spectator
        } else {
            // `ALL` is in id order, so the clamped id indexes it.
            Self::ALL[id as usize]
        }
    }

    /// `GameType.getName`: `survival`, `creative`, `adventure`, `spectator`.
    /// Also `getSerializedName` (the `StringRepresentable`/`CODEC`
    /// value), so serialized forms use this, never a second table.
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Adventure => "adventure",
            Self::Spectator => "spectator",
        }
    }

    /// Bedrock display spelling (`Survival` / `Creative` /
    /// `Adventure` / `Spectator`): the capitalised form the
    /// Bedrock server-list (RakNet pong `MCPE;...;<gamemode>;`)
    /// field carries. Harmonization beside [`Self::name`] so
    /// the pong caller never restates a capitalised table (or
    /// collapses adventure/spectator to survival) locally.
    #[inline]
    pub const fn bedrock_display_name(self) -> &'static str {
        match self {
            Self::Survival => "Survival",
            Self::Creative => "Creative",
            Self::Adventure => "Adventure",
            Self::Spectator => "Spectator",
        }
    }

    /// `GameType.getShortName`: `s`, `c`, `a`, `sp`. Note spectator's
    /// vanilla short name is `sp`, which the Bedrock command surface
    /// does not offer ([`Self::from_bedrock_command_name`] rejects it);
    /// this is the Java-side identity only.
    const fn short_name(self) -> &'static str {
        match self {
            Self::Survival => "s",
            Self::Creative => "c",
            Self::Adventure => "a",
            Self::Spectator => "sp",
        }
    }

    /// Vanilla `GameType.byId`: the mode with id `id`, falling back
    /// to survival for *any* out-of-range id (`ByIdMap`'s
    /// `OutOfBoundsStrategy.ZERO`, i.e. the id-0 mode) — negative
    /// ids included, unlike [`Self::from_id_clamped`], which maps
    /// `> 3` to spectator. Single owner of the
    /// `from_id(id).unwrap_or(Survival)` fallback the Bedrock
    /// name/id lookups route through instead of restating.
    #[inline]
    pub const fn by_id(id: i32) -> Self {
        match Self::from_id(id) {
            Some(mode) => mode,
            None => Self::Survival,
        }
    }

    /// `GameType.isSurvival`: survival *and* adventure (both take
    /// damage, hunger and mob targeting). Single owner for the
    /// `matches!(mode, 0 | 2)` checks scattered over raw Bedrock
    /// ids; callers holding an untrusted id normalize first via
    /// [`Self::from_id_clamped`] / [`Self::from_id`].
    #[inline]
    pub const fn is_survival(self) -> bool {
        matches!(self, Self::Survival | Self::Adventure)
    }

    /// `GameType.isCreative`: creative only (spectator is not
    /// creative, despite sharing flight/invulnerability).
    #[inline]
    pub const fn is_creative(self) -> bool {
        matches!(self, Self::Creative)
    }

    /// `GameType.isBlockBreakingRestricted`: adventure and
    /// spectator may not break blocks generally (adventure's
    /// `CanDestroy` list is a per-block exception above this).
    /// Test-only: production reads its negation as the
    /// `may_build` arm of `Self::update_player_abilities`
    /// (folded into that match so the matrix builders pay
    /// one discriminant dispatch, not two), and the
    /// regression test below pins the arm against this
    /// predicate so the fold cannot drift from vanilla.
    #[cfg(test)]
    const fn is_block_breaking_restricted(self) -> bool {
        matches!(self, Self::Adventure | Self::Spectator)
    }

    /// Spectator only. Not a vanilla `GameType` method; the
    /// Bedrock boundary needs the same single-owner predicate
    /// (forced flight / no-clip / no interaction) instead of
    /// re-deriving `id == 3` per surface.
    #[inline]
    pub const fn is_spectator(self) -> bool {
        matches!(self, Self::Spectator)
    }

    /// Vanilla `GameType.updatePlayerAbilities`, copied branch
    /// for branch: creative grants mayfly/instabuild/invulnerable
    /// and leaves the current `flying` toggle untouched,
    /// spectator grants mayfly/invulnerable, clears instabuild
    /// and forces `flying` on, and survival/adventure clear all
    /// four; `mayBuild` is `!isBlockBreakingRestricted()`
    /// for every mode, folded into the same match (survival
    /// and adventure split only on that arm) instead of a
    /// second discriminant dispatch per call — this matrix
    /// is built on per-tick/per-packet reads and in const
    /// eval, where the extra match is only free if the
    /// optimizer CSEs it. Pure form of the Java mutation —
    /// the caller passes its stored flight toggle and writes
    /// the result into its Bedrock ability layer, so the
    /// matrix has exactly one owner.
    ///
    /// `#[inline]`, like [`Self::rules`]: this private
    /// helper sits behind the `#[inline]` public entry
    /// points [`Self::rules`], [`Self::bedrock_abilities`]
    /// and [`Self::bedrock_abilities_from_raw_id`], so
    /// without it those entry points inlined cross-crate
    /// only to still pay a call to this helper — and build
    /// the full matrix behind it — on single-field reads
    /// in builds where the inliner declines it (a
    /// downstream cdylib harness kept an
    /// `update_player_abilities` call from the inlined
    /// `rules`/`bedrock_abilities` reads at opt-level `s`
    /// before this attribute and none after; opt-level 2
    /// already folded it either way).
    #[inline]
    const fn update_player_abilities(
        self,
        flying: bool,
    ) -> GameModeAbilities {
        let (may_fly, instabuild, invulnerable, flying, may_build) =
            match self {
                Self::Survival => (false, false, false, false, true),
                Self::Creative => (true, true, true, flying, true),
                Self::Adventure => (false, false, false, false, false),
                Self::Spectator => (true, false, true, true, false),
            };
        GameModeAbilities {
            may_fly,
            instabuild,
            invulnerable,
            flying,
            may_build,
        }
    }

    /// The full gameplay rule matrix for this mode, derived
    /// from the copied `GameType` predicates and
    /// `Self::update_player_abilities` — never a second
    /// hand-written table: survival-like modes
    /// ([`Self::is_survival`]) take damage, drain hunger, are
    /// mob-targetable and consume items; block edit is
    /// `mayBuild` (`Self::is_block_breaking_restricted`
    /// negated, adventure exceptions above this); flight is
    /// `mayfly`; spectator alone is forced-fly/no-clip/
    /// invisible and loses every interaction gate.
    ///
    /// `#[inline]`: cross-crate callers (root player/gameplay)
    /// read single fields per tick/packet, but without it the
    /// inliner's cost heuristic declines this 24-field matrix
    /// build, so every such read paid a call plus the full
    /// struct construction instead of reducing to the one
    /// predicate behind the field read. Same for
    /// [`Self::bedrock_abilities`] and
    /// [`Self::bedrock_abilities_from_raw_id`] below.
    #[inline]
    pub const fn rules(self) -> GameModeRules {
        // The rule matrix never reads the `flying` toggle,
        // so the vanilla matrix is derived with it off.
        let abilities = self.update_player_abilities(false);
        // No second dispatch: this matrix is built on
        // per-tick/per-packet reads (and in const eval),
        // where extra `is_spectator`/`is_survival` matches
        // are only free if the optimizer CSEs them. Both
        // predicates are already decided by the matrix
        // above — spectator is the only mode with mayfly
        // but no instabuild, and the survival-like modes
        // are exactly the ones without mayfly — so read
        // them back out of it; the regression test below
        // pins both derivations against the predicates
        // for every mode so they cannot drift.
        let spectator = abilities.may_fly && !abilities.instabuild;
        let interacts = !spectator;
        let survival_like = !abilities.may_fly;
        GameModeRules {
            attack_mob: interacts,
            attack_player: interacts,
            break_block: abilities.may_build,
            instant_break: abilities.instabuild,
            place_block: abilities.may_build,
            interact_block: interacts,
            open_container: interacts,
            interact_entity: interacts,
            use_item: interacts,
            pickup_item: interacts,
            pickup_xp: interacts,
            takes_damage: survival_like,
            hunger_drains: survival_like,
            can_fly: abilities.may_fly,
            forced_fly: spectator,
            noclip: spectator,
            collides_with_blocks: interacts,
            mob_targetable: survival_like,
            invisible: spectator,
            consumes_items: survival_like,
            can_sleep: interacts,
            can_drop_item: interacts,
            can_modify_inventory: interacts,
            can_pick_block: interacts,
        }
    }

    /// The Bedrock `UpdateAbilities` bool layer for this mode:
    /// build/mine/invulnerable/flying/allow-flight from the
    /// copied `Self::update_player_abilities` matrix (so
    /// spectator flight is forced on and creative keeps the
    /// stored `flying` toggle), doors/containers/attack/
    /// no-clip/infinite-resources as the same predicates
    /// [`Self::rules`] derives those fields from
    /// (`interact_block`/`open_container`/`attack_*` are
    /// `!is_spectator`, `instant_break` is `instabuild`,
    /// `noclip` is `is_spectator` — read directly instead
    /// of building the full 24-field rule matrix to read
    /// seven fields back out of it; the regression test
    /// below pins this layer against `rules` field for
    /// field so the two cannot drift), and operator/
    /// teleport from the caller's `operator` flag. Single owner
    /// of the layering the live player abilities and the packet
    /// encoder both used to restate; constant bits and speeds
    /// stay with those callers.
    #[inline]
    pub const fn bedrock_abilities(
        self,
        flying: bool,
        operator: bool,
    ) -> BedrockGameModeAbilities {
        let vanilla = self.update_player_abilities(flying);
        // Spectator read back out of the matrix (the only
        // mayfly-without-instabuild mode, whatever the
        // stored `flying` toggle) instead of a second
        // discriminant dispatch; pinned against
        // `is_spectator` by the regression test below.
        let spectator = vanilla.may_fly && !vanilla.instabuild;
        let interacts = !spectator;
        BedrockGameModeAbilities {
            build: vanilla.may_build,
            mine: vanilla.may_build,
            doors: interacts,
            containers: interacts,
            attack_players: interacts,
            attack_mobs: interacts,
            operator,
            teleport: operator,
            invulnerable: vanilla.invulnerable,
            flying: vanilla.flying,
            allow_flight: vanilla.may_fly,
            infinite_resources: vanilla.instabuild,
            no_clip: spectator,
        }
    }

    /// [`Self::bedrock_abilities`] for a raw internal id, in one
    /// step: normalize with [`Self::from_id_clamped`] (the same
    /// normalization `Player::abilities` and
    /// [`Self::bedrock_id_from_raw_id`] apply), then layer the
    /// Bedrock bool set, returning the normalized mode beside
    /// it so the caller's stored mode and encoded abilities
    /// can never disagree. This is the only conversion raw-id
    /// ability encoders may use — the packet wrapper's old
    /// strict-`from_id` branch encoded every unknown id as
    /// interact-only (neither survival nor clamped spectator)
    /// and toggle-gated spectator flight, so AddPlayer's
    /// embedded AbilityData disagreed with the live
    /// `Player::abilities` derivation for the same player.
    #[inline]
    pub const fn bedrock_abilities_from_raw_id(
        id: i32,
        flying: bool,
        operator: bool,
    ) -> (Self, BedrockGameModeAbilities) {
        let mode = Self::from_id_clamped(id);
        (mode, mode.bedrock_abilities(flying, operator))
    }

    /// The mode with the exact name accepted by `GameModeArgument`.
    /// Case-sensitive and alias-free, like vanilla; the Bedrock
    /// command surface uses [`Self::from_bedrock_command_name`].
    /// `const` like every other identity lookup here
    /// ([`Self::from_id`], [`Self::by_id`],
    /// [`Self::from_id_clamped`]), so const command/config
    /// tables can validate names against this owner instead of
    /// restating the name table; the byte loop is what makes
    /// that possible (`&str` equality is not const-callable).
    /// The four names have distinct (length, first byte)
    /// pairs — `survival`/`creative` are 8 bytes, `adventure`/
    /// `spectator` 9 — so dispatch on that pair picks the
    /// only possible candidate and one full comparison
    /// against its [`Self::name`] verifies it, instead of
    /// scanning `ALL` and comparing against up to four
    /// names. The dispatch restates only lengths/first bytes,
    /// never the names themselves, and the test below pins
    /// it against `name()` for every mode, so a rename that
    /// breaks the pairing fails there instead of silently
    /// misresolving.
    pub const fn from_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        // `bytes[0]` is only read when the length already
        // matches a name length, so it cannot panic.
        let candidate = match bytes.len() {
            8 => match bytes[0] {
                b's' => Self::Survival,
                b'c' => Self::Creative,
                _ => return None,
            },
            9 => match bytes[0] {
                b'a' => Self::Adventure,
                b's' => Self::Spectator,
                _ => return None,
            },
            _ => return None,
        };
        if Self::str_eq(candidate.name(), name) {
            Some(candidate)
        } else {
            None
        }
    }

    /// Byte equality for the const name lookups above/below.
    const fn str_eq(a: &str, b: &str) -> bool {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut index = 0;
        while index < a.len() {
            if a[index] != b[index] {
                return false;
            }
            index += 1;
        }
        true
    }

    /// ASCII case-insensitive byte equality for
    /// [`Self::from_bedrock_command_name`], where the left
    /// side is always one of this owner's own lowercase
    /// ASCII alphabetic strings (a mode name/short form, or
    /// `default` / `d`): only `A`-`Z` fold, every other
    /// byte must match exactly, so non-ASCII input can
    /// never alias a mode name/short form. That precondition
    /// is what makes the fold one `| 0x20` instead of two
    /// `to_ascii_lowercase` range checks per byte: a
    /// lowercase letter already has bit 5 set, so the only
    /// bytes mapping onto it under `| 0x20` are itself and
    /// its uppercase form. Callers must keep the canonical
    /// string on the left; the test below pins both the
    /// precondition and the fold exhaustively over ASCII.
    const fn lowercase_str_eq_ignore_ascii_case(
        a: &str,
        b: &str,
    ) -> bool {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut index = 0;
        while index < a.len() {
            if b[index] | 0x20 != a[index] {
                return false;
            }
            index += 1;
        }
        true
    }

    /// The mode named by a Bedrock `/gamemode`-style argument: the
    /// full name in any ASCII case, the short forms
    /// `s` / `c` / `a` (Bedrock has no spectator short form),
    /// or the numeric token `0` / `1` / `2` by integer
    /// value (`+1` / `01` / `-0` included; Bedrock's int
    /// overload is `0` / `1` / `2` / `5`-default with no
    /// spectator token, so neither the internal/Java
    /// spectator id `3` nor the wire `GameType` `6` from
    /// `Self::bedrock_id` resolves here — spectator is
    /// named in full only). Bedrock's advertised
    /// `default` / `d` (int `5`) is not a mode either — it
    /// means "follow the world default", which only the
    /// caller holding that default can resolve, so it stays
    /// `None` here rather than guessing a mode;
    /// [`Self::is_bedrock_default_command_name`] is the
    /// companion recognizer for that valid non-mode token.
    /// Anything else is `None`, never a guessed mode.
    /// `const` like [`Self::from_name`], so the advertised
    /// [`Self::BEDROCK_COMMAND_VALUES`] set can be checked
    /// against this parser at compile time (pinned in tests
    /// below) instead of drifting from it. Dispatch is by
    /// token shape like [`Self::from_name`]: the only
    /// alphabetic forms are the 1-byte short forms and the
    /// 8/9-byte full names, each with a distinct
    /// (length, folded first byte) pair naming the only
    /// possible candidate — the 1-byte candidate is
    /// already fully verified by that fold (the only
    /// bytes mapping onto `s`/`c`/`a` are the letter and
    /// its uppercase form, i.e. exactly `short_name()`
    /// in either case), and the 8/9-byte candidate is
    /// verified against its `name()`; every other
    /// length — and
    /// a failed candidate at those lengths, e.g. a
    /// zero-padded numeric spelling of length 8/9 — can
    /// only be the numeric form. The dispatch restates
    /// only lengths/first bytes, never the names, and the
    /// test below pins it against the old `ALL` scan.
    pub const fn from_bedrock_command_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        // `bytes[0]` is only read when the length already
        // matches a short/name length, so it cannot panic.
        // The `| 0x20` fold is exact here for the same
        // reason as in `lowercase_str_eq_ignore_ascii_case`:
        // the only bytes mapping onto `s`/`c`/`a` are the
        // letter and its uppercase form, and the candidate
        // is verified against the owner's string anyway.
        match bytes.len() {
            1 => {
                // No re-verification against `short_name()`:
                // the fold above is the whole check for a
                // 1-byte token (see the dispatch note in
                // the doc comment), so the old
                // `lowercase_str_eq_ignore_ascii_case` call
                // here always returned true and only cost
                // a `short_name` match plus a byte loop in
                // const eval / debug builds. The dispatch
                // test below pins every ASCII single byte
                // against the `short_name()` scan reference,
                // so a short-form rename cannot drift.
                match bytes[0] | 0x20 {
                    b's' => return Some(Self::Survival),
                    b'c' => return Some(Self::Creative),
                    b'a' => return Some(Self::Adventure),
                    _ => {}
                }
            }
            8 | 9 => {
                let candidate = match (bytes.len(), bytes[0] | 0x20) {
                    (8, b's') => Some(Self::Survival),
                    (8, b'c') => Some(Self::Creative),
                    (9, b'a') => Some(Self::Adventure),
                    (9, b's') => Some(Self::Spectator),
                    _ => None,
                };
                if let Some(mode) = candidate {
                    if Self::lowercase_str_eq_ignore_ascii_case(
                        mode.name(),
                        name,
                    ) {
                        return Some(mode);
                    }
                }
            }
            _ => {}
        }
        // Numeric form, parsed once: a long zero-padded
        // token (`000...01`) is scanned a single time,
        // and alphabetic tokens reject on their first
        // byte. Spectator has no numeric token (see
        // `command_id_value`), so `3`/`6` — in any
        // integer spelling — never match: the parsed
        // value must be the mode's own command value,
        // not merely its internal id. Fused form of
        // `from_id(value)` filtered by
        // `command_id_value() == value` (the regression
        // test below pins the two equal over sign /
        // zero-padded spellings of every digit): the
        // command values are exactly the ids below
        // spectator's, and `ALL` is in id order, so one
        // range check plus the index replaces the
        // `from_id` dispatch and the `command_id_value`
        // match, which debug and const evaluation paid
        // in full for every numeric token. Bounds come
        // from the owners (`id`), never restated numbers.
        match Self::parse_bedrock_command_int(name) {
            Some(value)
                if value >= Self::Survival.id()
                    && value < Self::Spectator.id() =>
            {
                Some(Self::ALL[value as usize])
            }
            _ => None,
        }
    }

    /// Whether `name` is Bedrock's valid default-mode token:
    /// `default` / `d` from the advertised `GameMode` enum,
    /// or `5` from the separate int overload. The names fold
    /// ASCII case exactly like
    /// [`Self::from_bedrock_command_name`]; the numeric form
    /// matches by integer value (`+5` / `05` included),
    /// like the mode tokens.
    ///
    /// This is the companion recognizer for that parser:
    /// default means "follow the world default", not one of
    /// the four concrete modes, so the parser correctly
    /// returns `None` for it — but without this check a
    /// caller cannot distinguish that valid token from junk
    /// (`3`, `6`, `sp`, ...) without restating the aliases
    /// this owner exists to centralize. Recognition only:
    /// the caller owns the semantics (a `/gamemode` caller
    /// resolves it against the world default; a selector
    /// caller must preserve the default/fallback meaning
    /// rather than guessing a concrete mode). `const` like
    /// the parser, so the advertised
    /// [`Self::BEDROCK_COMMAND_VALUES`] set can be checked
    /// against both at compile time.
    pub const fn is_bedrock_default_command_name(name: &str) -> bool {
        // Canonical string on the left, per the fold's
        // precondition above.
        Self::lowercase_str_eq_ignore_ascii_case("default", name)
            || Self::lowercase_str_eq_ignore_ascii_case("d", name)
            || matches!(
                Self::parse_bedrock_command_int(name),
                Some(5)
            )
    }
}

// `from_id_clamped` indexes `ALL` by the clamped id, so the
// table's order is part of the contract, not just documentation.
const _: () = {
    let mut index = 0;
    while index < GameMode::ALL.len() {
        assert!(GameMode::ALL[index].id() == index as i32);
        index += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::{GameMode, GameModeAbilities};

    #[test]
    fn game_mode_names_and_ids_match_game_type() {
        for (mode, id, name) in [
            (GameMode::Survival, 0, "survival"),
            (GameMode::Creative, 1, "creative"),
            (GameMode::Adventure, 2, "adventure"),
            (GameMode::Spectator, 3, "spectator"),
        ] {
            assert_eq!(mode.id(), id);
            assert_eq!(mode.name(), name);
            assert_eq!(GameMode::from_id(id), Some(mode));
            assert_eq!(GameMode::from_name(name), Some(mode));
        }
        for id in [-1, 4, i32::MIN, i32::MAX] {
            assert_eq!(GameMode::from_id(id), None);
        }
        for name in ["Creative", "1", "", "survival "] {
            assert_eq!(GameMode::from_name(name), None);
        }
        // Bedrock pong display spelling, one per mode.
        for (mode, display) in [
            (GameMode::Survival, "Survival"),
            (GameMode::Creative, "Creative"),
            (GameMode::Adventure, "Adventure"),
            (GameMode::Spectator, "Spectator"),
        ] {
            assert_eq!(mode.bedrock_display_name(), display);
        }
    }

    #[test]
    fn vanilla_by_id_falls_back_to_survival() {
        for (mode, id, name, short) in [
            (GameMode::Survival, 0, "survival", "s"),
            (GameMode::Creative, 1, "creative", "c"),
            (GameMode::Adventure, 2, "adventure", "a"),
            (GameMode::Spectator, 3, "spectator", "sp"),
        ] {
            assert_eq!(mode.short_name(), short);
            assert_eq!(GameMode::by_id(id), mode);
            assert_eq!(GameMode::from_name(name), Some(mode));
        }
        // OutOfBoundsStrategy.ZERO: every unknown id is survival,
        // including > 3 (where the Bedrock clamp gives spectator).
        for id in [-1, 4, 99, i32::MIN, i32::MAX] {
            assert_eq!(GameMode::by_id(id), GameMode::Survival, "{id}");
        }
        assert_eq!(GameMode::from_id_clamped(99), GameMode::Spectator);
        // Strict name lookup: case, aliases, short names and ids
        // never resolve (no byName-style survival fallback surface;
        // callers that want one apply it over `from_name`).
        for name in ["Creative", "SPECTATOR", "s", "sp", "1", "", "survival "] {
            assert_eq!(GameMode::from_name(name), None, "{name:?}");
        }
        // The Bedrock command surface still rejects vanilla's `sp`.
        assert_eq!(GameMode::from_bedrock_command_name("sp"), None);
    }

    #[test]
    fn game_type_predicates_match_vanilla() {
        // (mode, is_survival, is_creative, restricted, is_spectator)
        for (mode, survival, creative, restricted, spectator) in [
            (GameMode::Survival, true, false, false, false),
            (GameMode::Creative, false, true, false, false),
            (GameMode::Adventure, true, false, true, false),
            (GameMode::Spectator, false, false, true, true),
        ] {
            assert_eq!(mode.is_survival(), survival, "{mode:?}");
            assert_eq!(mode.is_creative(), creative, "{mode:?}");
            assert_eq!(mode.is_block_breaking_restricted(), restricted, "{mode:?}");
            assert_eq!(mode.is_spectator(), spectator, "{mode:?}");
        }
    }

    #[test]
    fn update_player_abilities_matches_game_type() {
        // (mode, may_fly, instabuild, invulnerable, may_build)
        for (mode, may_fly, instabuild, invulnerable, may_build) in [
            (GameMode::Survival, false, false, false, true),
            (GameMode::Creative, true, true, true, true),
            (GameMode::Adventure, false, false, false, false),
            (GameMode::Spectator, true, false, true, false),
        ] {
            for flying in [false, true] {
                assert_eq!(
                    mode.update_player_abilities(flying),
                    GameModeAbilities {
                        may_fly,
                        instabuild,
                        invulnerable,
                        // Spectator forces flight on, creative
                        // preserves the toggle, the rest clear it.
                        flying: mode.is_spectator()
                            || (mode.is_creative() && flying),
                        may_build,
                    },
                    "{mode:?} flying={flying}"
                );
            }
        }
    }

    #[test]
    fn single_dispatch_matrix_derivations_match_predicates() {
        // Regression for folding `may_build` into the
        // `update_player_abilities` match (survival and
        // adventure split only on that arm) and for
        // `rules`/`bedrock_abilities` reading spectator /
        // survival-like back out of the matrix instead of
        // re-dispatching on the discriminant: every
        // derivation must equal the predicate it replaced,
        // for every mode and stored flight toggle, in
        // const context too — a matrix edit that breaks
        // the mayfly/instabuild pairing fails here instead
        // of silently flipping interaction gates.
        const _: () = {
            let mut index = 0;
            while index < GameMode::ALL.len() {
                let mode = GameMode::ALL[index];
                let abilities = mode.update_player_abilities(true);
                assert!(
                    abilities.may_build
                        == !mode.is_block_breaking_restricted()
                );
                assert!(
                    (abilities.may_fly && !abilities.instabuild)
                        == mode.is_spectator()
                );
                assert!(!abilities.may_fly == mode.is_survival());
                index += 1;
            }
        };
        for mode in GameMode::ALL {
            for flying in [false, true] {
                let abilities = mode.update_player_abilities(flying);
                assert_eq!(
                    abilities.may_build,
                    !mode.is_block_breaking_restricted(),
                    "{mode:?} flying={flying}"
                );
                assert_eq!(
                    abilities.may_fly && !abilities.instabuild,
                    mode.is_spectator(),
                    "{mode:?} flying={flying}"
                );
                assert_eq!(
                    !abilities.may_fly,
                    mode.is_survival(),
                    "{mode:?} flying={flying}"
                );
                for operator in [false, true] {
                    let bedrock =
                        mode.bedrock_abilities(flying, operator);
                    assert_eq!(
                        bedrock.no_clip,
                        mode.is_spectator(),
                        "{mode:?} flying={flying} operator={operator}"
                    );
                    assert_eq!(
                        bedrock.doors,
                        !mode.is_spectator(),
                        "{mode:?} flying={flying} operator={operator}"
                    );
                }
            }
            let rules = mode.rules();
            assert_eq!(rules.forced_fly, mode.is_spectator(), "{mode:?}");
            assert_eq!(rules.takes_damage, mode.is_survival(), "{mode:?}");
            assert_eq!(
                rules.break_block,
                !mode.is_block_breaking_restricted(),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn rules_matrix_matches_the_bedrock_gamemode_table() {
        // Field order of GameModeRules, one row per mode: the
        // exact matrix the Bedrock gameplay caller used to
        // restate locally, now owned here.
        fn row(mode: GameMode) -> [bool; 24] {
            let r = mode.rules();
            [
                r.attack_mob, r.attack_player, r.break_block,
                r.instant_break, r.place_block, r.interact_block,
                r.open_container, r.interact_entity, r.use_item,
                r.pickup_item, r.pickup_xp, r.takes_damage,
                r.hunger_drains, r.can_fly, r.forced_fly, r.noclip,
                r.collides_with_blocks, r.mob_targetable,
                r.invisible, r.consumes_items, r.can_sleep,
                r.can_drop_item, r.can_modify_inventory,
                r.can_pick_block,
            ]
        }
        let t = true;
        let f = false;
        assert_eq!(
            row(GameMode::Survival),
            [t, t, t, f, t, t, t, t, t, t, t, t,
             t, f, f, f, t, t, f, t, t, t, t, t]
        );
        assert_eq!(
            row(GameMode::Creative),
            [t, t, t, t, t, t, t, t, t, t, t, f,
             f, t, f, f, t, f, f, f, t, t, t, t]
        );
        assert_eq!(
            row(GameMode::Adventure),
            [t, t, f, f, f, t, t, t, t, t, t, t,
             t, f, f, f, t, t, f, t, t, t, t, t]
        );
        assert_eq!(
            row(GameMode::Spectator),
            [f, f, f, f, f, f, f, f, f, f, f, f,
             f, t, t, t, f, f, t, f, f, f, f, f]
        );
    }

    #[test]
    fn bedrock_abilities_layer_matches_both_callers() {
        use super::BedrockGameModeAbilities;
        let t = true;
        let f = false;
        // (mode, build/mine, interact, invulnerable, allow_flight,
        // infinite_resources, no_clip) with flying off, not op:
        // the exact layer player::abilities and the packet
        // encoder each used to derive locally.
        for (mode, build, interact, invuln, allow, infinite, noclip) in [
            (GameMode::Survival, t, t, f, f, f, f),
            (GameMode::Creative, t, t, t, t, t, f),
            (GameMode::Adventure, f, t, f, f, f, f),
            (GameMode::Spectator, f, f, t, t, f, t),
        ] {
            assert_eq!(
                mode.bedrock_abilities(false, false),
                BedrockGameModeAbilities {
                    build,
                    mine: build,
                    doors: interact,
                    containers: interact,
                    attack_players: interact,
                    attack_mobs: interact,
                    operator: f,
                    teleport: f,
                    invulnerable: invuln,
                    // Spectator flight is forced on even with
                    // the stored toggle off.
                    flying: mode.is_spectator(),
                    allow_flight: allow,
                    infinite_resources: infinite,
                    no_clip: noclip,
                },
                "{mode:?}"
            );
        }
        // Creative preserves the stored toggle; survival clears
        // it; operator drives operator+teleport together.
        assert!(GameMode::Creative.bedrock_abilities(true, true).flying);
        assert!(!GameMode::Survival.bedrock_abilities(true, true).flying);
        let op = GameMode::Adventure.bedrock_abilities(false, true);
        assert!(op.operator && op.teleport && !op.build && op.doors);
    }

    #[test]
    fn rules_and_bedrock_abilities_never_drift() {
        // The two derivations callers layer over (gameplay
        // gates read `rules`, wire encoders read
        // `bedrock_abilities`) must agree field for field for
        // every mode, stored flight toggle and op flag, so
        // physics gates and UpdateAbilities bytes cannot
        // diverge the way the deleted local matrices did.
        for mode in GameMode::ALL {
            let rules = mode.rules();
            for flying in [false, true] {
                for operator in [false, true] {
                    let b = mode.bedrock_abilities(flying, operator);
                    assert_eq!(b.build, rules.break_block, "{mode:?}");
                    assert_eq!(b.mine, rules.break_block, "{mode:?}");
                    assert_eq!(b.doors, rules.interact_block, "{mode:?}");
                    assert_eq!(
                        b.containers, rules.open_container, "{mode:?}"
                    );
                    assert_eq!(
                        b.attack_players, rules.attack_player, "{mode:?}"
                    );
                    assert_eq!(b.attack_mobs, rules.attack_mob, "{mode:?}");
                    assert_eq!(b.operator, operator, "{mode:?}");
                    assert_eq!(b.teleport, operator, "{mode:?}");
                    assert_eq!(
                        b.invulnerable, !rules.takes_damage, "{mode:?}"
                    );
                    assert_eq!(b.allow_flight, rules.can_fly, "{mode:?}");
                    assert_eq!(
                        b.infinite_resources, rules.instant_break,
                        "{mode:?}"
                    );
                    assert_eq!(b.no_clip, rules.noclip, "{mode:?}");
                    // Flight: spectator forced on, creative
                    // keeps the toggle, survival/adventure off.
                    assert_eq!(
                        b.flying,
                        rules.forced_fly
                            || (mode.is_creative() && flying),
                        "{mode:?} flying={flying}"
                    );
                }
            }
            // Numeric token and wire surface stay distinct:
            // the parser's numeric form is `0`/`1`/`2` with
            // no spectator token, the wire GameType
            // renumbers only spectator (neither is an
            // advertised enum value).
            match mode.command_id_value() {
                Some(value) => {
                    let token = match value {
                        0 => "0",
                        1 => "1",
                        _ => "2",
                    };
                    assert_eq!(
                        GameMode::from_bedrock_command_name(token),
                        Some(mode),
                        "{mode:?}"
                    );
                }
                None => assert!(mode.is_spectator(), "{mode:?}"),
            }
            assert_eq!(
                GameMode::bedrock_id_from_raw_id(mode.id()),
                if mode.is_spectator() { 6 } else { mode.id() },
                "{mode:?}"
            );
        }
    }

    #[test]
    fn bedrock_boundary_helpers_clamp_and_alias() {
        // Const, so boundary constants derive from the clamp
        // instead of restating `clamp(0, 3)` locally.
        const CLAMPED_HIGH: GameMode = GameMode::from_id_clamped(99);
        // The name parsers are const too: every advertised
        // Bedrock enum value that names a mode parses at
        // compile time (`default`/`d` name the world default,
        // not a mode, and stay `None` here), and the strict
        // vanilla lookup stays case-sensitive in const
        // context; `sp`/`3`/`6` stay rejected there too.
        const _: () = {
            let mut index = 0;
            while index < GameMode::BEDROCK_COMMAND_VALUES.len() {
                let value = GameMode::BEDROCK_COMMAND_VALUES[index];
                assert!(
                    GameMode::from_bedrock_command_name(value).is_some()
                        || GameMode::is_bedrock_default_command_name(
                            value,
                        )
                );
                index += 1;
            }
            assert!(GameMode::from_name("spectator").is_some());
            assert!(GameMode::from_name("Spectator").is_none());
            assert!(GameMode::from_bedrock_command_name("sp").is_none());
            assert!(GameMode::from_bedrock_command_name("3").is_none());
            assert!(GameMode::from_bedrock_command_name("6").is_none());
            // The int overload parses by value in const
            // context too: sign/leading-zero spellings
            // resolve, spectator spellings never do.
            assert!(matches!(
                GameMode::from_bedrock_command_name("+1"),
                Some(GameMode::Creative)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("01"),
                Some(GameMode::Creative)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("-0"),
                Some(GameMode::Survival)
            ));
            assert!(GameMode::is_bedrock_default_command_name("+5"));
            assert!(GameMode::from_bedrock_command_name("06").is_none());
        };
        assert_eq!(CLAMPED_HIGH, GameMode::Spectator);
        assert_eq!(GameMode::from_id_clamped(-5), GameMode::Survival);
        assert_eq!(GameMode::from_id_clamped(99), GameMode::Spectator);
        assert_eq!(GameMode::from_id_clamped(2), GameMode::Adventure);
        for (name, mode) in [
            ("Creative", GameMode::Creative),
            ("S", GameMode::Survival),
            ("c", GameMode::Creative),
            ("A", GameMode::Adventure),
            ("spectator", GameMode::Spectator),
        ] {
            assert_eq!(GameMode::from_bedrock_command_name(name), Some(mode));
        }
        // Internal/Java spectator id, wire GameType
        // spectator id, Bedrock default (name/short/int)
        // and junk never resolve to a mode.
        for name in [
            "3", "6", "5", "default", "d", "4", "", " spectator", "sp",
            "SP",
        ] {
            assert_eq!(GameMode::from_bedrock_command_name(name), None);
        }
    }

    #[test]
    fn bedrock_numeric_tokens_have_no_spectator_form() {
        // Bedrock's int overload is 0/1/2 plus 5-default;
        // spectator is named in full only. The internal/
        // Java spectator id (3) and the wire GameType
        // spectator value (6) are not command tokens, so
        // `/gamemode 3` and `@a[m=3]` fail like Bedrock
        // instead of silently entering spectator.
        for (token, mode, value) in [
            ("0", GameMode::Survival, 0),
            ("1", GameMode::Creative, 1),
            ("2", GameMode::Adventure, 2),
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                Some(mode),
                "{token}"
            );
            assert_eq!(mode.command_id_value(), Some(value));
        }
        // The int overload resolves by value, not exact
        // spelling: sign and leading zeroes are integer
        // dressing (`/gamemode +1`, `/gamemode 01`,
        // `/gamemode -0` are the same int argument as
        // `1`/`1`/`0`), however many zeroes precede it.
        for (token, mode) in [
            ("+0", GameMode::Survival),
            ("00", GameMode::Survival),
            ("-0", GameMode::Survival),
            ("+1", GameMode::Creative),
            ("01", GameMode::Creative),
            ("0000000000000000000001", GameMode::Creative),
            ("+2", GameMode::Adventure),
            ("0002", GameMode::Adventure),
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                Some(mode),
                "{token}"
            );
        }
        assert_eq!(GameMode::Spectator.command_id_value(), None);
        for token in [
            "3", "4", "5", "6", "+3", "03", "+6", "06", "-1",
            "-5", "+", "-", "1.0", "1e0",
            "0000000000000000000006", "99999999999999999999999",
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                None,
                "{token}"
            );
        }
        assert_eq!(
            GameMode::from_bedrock_command_name("spectator"),
            Some(GameMode::Spectator)
        );
    }

    #[test]
    fn bedrock_default_token_is_recognized_without_becoming_a_mode() {
        // Bedrock advertises `default`/`d` in the GameMode
        // enum and accepts `5` on the int overload. That is
        // a valid token, but not a concrete mode: the mode
        // parser stays `None`, while the companion
        // recognizer separates it from junk so callers do
        // not restate the aliases locally.
        const DEFAULT_TOKEN: bool =
            GameMode::is_bedrock_default_command_name("DeFaUlT");
        const _: () = {
            assert!(GameMode::is_bedrock_default_command_name("5"));
            assert!(!GameMode::is_bedrock_default_command_name("3"));
            assert!(!GameMode::is_bedrock_default_command_name("6"));
        };
        assert!(DEFAULT_TOKEN);
        for token in [
            "default", "DEFAULT", "DeFaUlT", "d", "D", "5",
            "+5", "05", "+05", "0005",
        ] {
            assert!(
                GameMode::is_bedrock_default_command_name(token),
                "{token:?}"
            );
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                None,
                "{token:?}"
            );
        }
        for token in [
            "spectator",
            "SPECTATOR",
            "s",
            "c",
            "a",
            "0",
            "1",
            "2",
            "3",
            "4",
            "6",
            "sp",
            "SP",
            "",
            " default",
            "default ",
            "default!",
            "d ",
            "-5",
            "+6",
            "06",
            "５",
            "défault",
        ] {
            assert!(
                !GameMode::is_bedrock_default_command_name(token),
                "{token:?}"
            );
        }
    }

    #[test]
    fn bedrock_command_values_are_exactly_the_advertised_enum() {
        // Wire order of the AvailableCommands `GameMode` enum
        // (Microsoft Learn `gamemode` command): `default`
        // first, then creative/spectator/survival/adventure,
        // then `d`/`c`/`s`/`a`. Numeric ids belong to the
        // separate int overload, never this enum, and `sp`
        // is Java-only, so neither is advertised; every
        // advertised value that names a mode parses to it,
        // while `default`/`d` stay `None` here (the caller
        // holding the world default resolves them).
        assert_eq!(
            GameMode::BEDROCK_COMMAND_VALUES,
            [
                "default", "creative", "spectator", "survival",
                "adventure", "d", "c", "s", "a",
            ]
        );
        for (value, mode) in [
            ("creative", Some(GameMode::Creative)),
            ("spectator", Some(GameMode::Spectator)),
            ("survival", Some(GameMode::Survival)),
            ("adventure", Some(GameMode::Adventure)),
            ("c", Some(GameMode::Creative)),
            ("s", Some(GameMode::Survival)),
            ("a", Some(GameMode::Adventure)),
            ("default", None),
            ("d", None),
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(value),
                mode,
                "{value}"
            );
        }
        for value in ["0", "1", "2", "3", "5", "6", "sp"] {
            assert!(
                !GameMode::BEDROCK_COMMAND_VALUES.contains(&value),
                "{value} must not be an advertised enum value"
            );
        }
        // Spectator is 6 only as the wire GameType; that
        // value is never advertised as a command token.
        assert_eq!(GameMode::Spectator.bedrock_id(), 6);
    }

    #[test]
    fn bedrock_wire_id_renumbers_spectator_from_raw_id() {
        // The exact conversion every wire encoder routes
        // through: internal ids 0-3 become wire GameType
        // 0/1/2/6 (never raw 3 = survival-viewer), and a
        // corrupt persisted id clamps the same way
        // Player::abilities normalizes it.
        for (raw, wire) in [(0, 0), (1, 1), (2, 2), (3, 6)] {
            assert_eq!(GameMode::bedrock_id_from_raw_id(raw), wire);
        }
        assert_eq!(GameMode::bedrock_id_from_raw_id(-1), 0);
        assert_eq!(GameMode::bedrock_id_from_raw_id(99), 6);
        assert_eq!(GameMode::bedrock_id_from_raw_id(i32::MIN), 0);
        assert_eq!(GameMode::bedrock_id_from_raw_id(i32::MAX), 6);
    }

    #[test]
    fn fused_bedrock_id_from_raw_id_matches_clamp_then_renumber() {
        // Regression for fusing `bedrock_id_from_raw_id`
        // into two compares (it used to clamp through the
        // `ALL` index, then re-match the mode in
        // `bedrock_id`): the fused form relies on only
        // spectator renumbering and on the clamp's two
        // arms meeting at spectator's internal id, so it
        // must equal the old composition for every raw id
        // around both clamp boundaries and at the
        // extremes, in const context too — a renumbering
        // or clamp change that breaks that meeting point
        // fails here instead of putting a viewer/default
        // value on the wire.
        const _: () = {
            assert!(GameMode::bedrock_id_from_raw_id(-1) == 0);
            assert!(GameMode::bedrock_id_from_raw_id(2) == 2);
            assert!(GameMode::bedrock_id_from_raw_id(3) == 6);
            assert!(GameMode::bedrock_id_from_raw_id(4) == 6);
        };
        for raw in (-10..=10).chain([i32::MIN, i32::MAX]) {
            assert_eq!(
                GameMode::bedrock_id_from_raw_id(raw),
                GameMode::from_id_clamped(raw).bedrock_id(),
                "raw={raw}"
            );
        }
    }

    #[test]
    fn bedrock_wire_id_strict_inverse_rejects_default_and_viewer() {
        // Round trip over the one wire table, in const
        // context too: internal 0-3 <-> wire 0/1/2/6.
        const _: () = {
            let mut index = 0;
            while index < GameMode::ALL.len() {
                let mode = GameMode::ALL[index];
                assert!(matches!(
                    GameMode::from_bedrock_wire_id(mode.bedrock_id()),
                    Some(got) if got.id() == mode.id()
                ));
                index += 1;
            }
            assert!(GameMode::from_bedrock_wire_id(5).is_none());
        };
        for (wire, mode) in [
            (0, GameMode::Survival),
            (1, GameMode::Creative),
            (2, GameMode::Adventure),
            (6, GameMode::Spectator),
        ] {
            assert_eq!(GameMode::from_bedrock_wire_id(wire), Some(mode));
            assert_eq!(
                GameMode::bedrock_id_from_raw_id(mode.id()),
                wire,
                "{mode:?}"
            );
        }
        // `5` is default (not a mode), `3`/`4` are the
        // legacy survival/creative viewer values, and
        // junk is junk: none may load as a mode. The
        // clamp this replaces read every one of `3`/`4`/`5`
        // as spectator.
        for wire in [3, 4, 5, 7, -1, i32::MIN, i32::MAX] {
            assert_eq!(GameMode::from_bedrock_wire_id(wire), None, "{wire}");
        }
        assert_eq!(GameMode::from_id_clamped(5), GameMode::Spectator);
    }

    #[test]
    fn bedrock_abilities_from_raw_id_clamps_like_player_abilities() {
        // The exact conversion the packet wrapper routes
        // through: in-range ids keep their mode, corrupt ids
        // clamp (`> 3` spectator with forced flight even with
        // the stored toggle off, `< 0` survival with flight
        // cleared) — never the old interact-only encoding.
        for (raw, mode) in [
            (0, GameMode::Survival),
            (1, GameMode::Creative),
            (2, GameMode::Adventure),
            (3, GameMode::Spectator),
            (4, GameMode::Spectator),
            (99, GameMode::Spectator),
            (i32::MAX, GameMode::Spectator),
            (-1, GameMode::Survival),
            (i32::MIN, GameMode::Survival),
        ] {
            let (got_mode, got) =
                GameMode::bedrock_abilities_from_raw_id(raw, false, false);
            assert_eq!(got_mode, mode, "{raw}");
            assert_eq!(got, mode.bedrock_abilities(false, false), "{raw}");
        }
        let (_, spec) =
            GameMode::bedrock_abilities_from_raw_id(99, false, true);
        assert!(spec.flying && spec.no_clip && spec.operator && spec.teleport);
        assert!(!spec.build && !spec.doors && !spec.attack_mobs);
        let (_, surv) =
            GameMode::bedrock_abilities_from_raw_id(-1, true, false);
        assert!(surv.build && surv.doors && !surv.flying && !surv.allow_flight);
    }

    #[test]
    fn bedrock_command_name_folds_ascii_case_only() {
        // Bedrock names/short forms parse in any ASCII case,
        // for every mode (not just the sampled spellings
        // above); spectator still has no short form in any
        // case, and `default`/`d` stay `None` in any case
        // (the caller holding the world default resolves
        // them). Folding is ASCII-only: non-ASCII lookalikes
        // and embedded/trailing junk never alias a mode, so
        // a Unicode-lowercasing rewrite of the byte loop
        // cannot silently widen the accepted token set.
        for (name, mode) in [
            ("SuRvIvAl", GameMode::Survival),
            ("CREATIVE", GameMode::Creative),
            ("AdVeNtUrE", GameMode::Adventure),
            ("SPECTATOR", GameMode::Spectator),
            ("C", GameMode::Creative),
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(name),
                Some(mode),
                "{name:?}"
            );
        }
        for name in [
            "Sp", "sP", "DEFAULT", "D", "ſurvival", "creatıve",
            "Ｓ", "spectator\0", "creative\n", "survivaI",
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(name),
                None,
                "{name:?}"
            );
        }
    }

    #[test]
    fn lowercase_fold_accepts_only_the_case_flip() {
        // Regression for the `| 0x20` fold in
        // `lowercase_str_eq_ignore_ascii_case`: it is exact
        // only while every canonical (left-side) string is
        // lowercase ASCII alphabetic, and only the original
        // byte or its uppercase form may match at each
        // position — no punctuation/digit/control byte may
        // alias a letter through the bit trick.
        let canonical = [
            GameMode::Survival.name(),
            GameMode::Creative.name(),
            GameMode::Adventure.name(),
            GameMode::Spectator.name(),
            GameMode::Survival.short_name(),
            GameMode::Creative.short_name(),
            GameMode::Adventure.short_name(),
            GameMode::Spectator.short_name(),
            "default",
            "d",
        ];
        for want in canonical {
            assert!(
                want.bytes().all(|b| b.is_ascii_lowercase()),
                "{want:?} breaks the fold precondition"
            );
            assert!(
                GameMode::lowercase_str_eq_ignore_ascii_case(
                    want,
                    &want.to_ascii_uppercase(),
                ),
                "{want:?}"
            );
            for position in 0..want.len() {
                let original = want.as_bytes()[position];
                for byte in 0..128u8 {
                    let mut candidate = want.as_bytes().to_vec();
                    candidate[position] = byte;
                    let candidate =
                        std::str::from_utf8(&candidate).unwrap();
                    assert_eq!(
                        GameMode::lowercase_str_eq_ignore_ascii_case(
                            want, candidate,
                        ),
                        byte == original
                            || byte == original.to_ascii_uppercase(),
                        "{want:?} position {position} byte {byte:#04x}"
                    );
                }
            }
        }
        // The swapped call sites still recognize the default
        // token in any case through the public surface.
        assert!(GameMode::is_bedrock_default_command_name("DEFAULT"));
        assert!(GameMode::is_bedrock_default_command_name("D"));
    }

    #[test]
    fn bedrock_command_int_zero_skip_matches_the_digit_scan() {
        // Regression for the zero-skip rewrite of
        // `parse_bedrock_command_int`: skipping the
        // leading zeroes and allowing at most one
        // significant digit must accept exactly what
        // the old per-digit multiply-add scan accepted
        // (sign/zero dressing in, magnitude past 5 and
        // any junk out), for every short token over an
        // alphabet covering sign, zero, a valid digit,
        // the default digit, an out-of-range digit and
        // junk — checked against that scan restated
        // here as the reference.
        fn reference(name: &str) -> Option<i32> {
            let bytes = name.as_bytes();
            if bytes.is_empty() {
                return None;
            }
            let mut index = 0;
            let mut negative = false;
            if bytes[0] == b'+' || bytes[0] == b'-' {
                negative = bytes[0] == b'-';
                index = 1;
                if bytes.len() == 1 {
                    return None;
                }
            }
            let mut value: i32 = 0;
            while index < bytes.len() {
                let byte = bytes[index];
                if !byte.is_ascii_digit() {
                    return None;
                }
                value = value * 10 + (byte - b'0') as i32;
                if value > 5 {
                    return None;
                }
                index += 1;
            }
            Some(if negative { -value } else { value })
        }
        const ALPHABET: [u8; 7] = *b"+-0156x";
        for len in 0..=5usize {
            let total = ALPHABET.len().pow(len as u32);
            for mut code in 0..total {
                let mut token = vec![0u8; len];
                for slot in token.iter_mut() {
                    *slot = ALPHABET[code % ALPHABET.len()];
                    code /= ALPHABET.len();
                }
                let token = std::str::from_utf8(&token).unwrap();
                assert_eq!(
                    GameMode::parse_bedrock_command_int(token),
                    reference(token),
                    "{token:?}"
                );
            }
        }
        // Long zero padding (the case the rewrite
        // speeds up) still resolves by value, and a
        // trailing junk/out-of-range byte after the
        // zeroes still rejects instead of being skipped
        // over.
        let zeroes = "0".repeat(1000);
        assert_eq!(
            GameMode::parse_bedrock_command_int(&format!("{zeroes}1")),
            Some(1)
        );
        assert_eq!(
            GameMode::parse_bedrock_command_int(&format!("+{zeroes}5")),
            Some(5)
        );
        assert_eq!(
            GameMode::parse_bedrock_command_int(&format!("-{zeroes}")),
            Some(0)
        );
        for suffix in ["6", "10", "1x", "x", "５"] {
            assert_eq!(
                GameMode::parse_bedrock_command_int(&format!(
                    "{zeroes}{suffix}"
                )),
                None,
                "{suffix:?}"
            );
        }
    }

    #[test]
    fn from_name_dispatch_stays_pinned_to_the_name_table() {
        // Regression for the (length, first byte) dispatch
        // in `from_name`: it restates only name lengths and
        // first bytes, so every mode's own `name()` must
        // still resolve to that mode (a rename breaking the
        // pairing fails here), in const context too, and
        // the single verification comparison must still
        // reject every near-miss the old `ALL` scan
        // rejected — same length and first byte with any
        // later byte wrong, the other length sharing the
        // first byte, case flips and non-ASCII lookalikes.
        const _: () = {
            assert!(matches!(
                GameMode::from_name("survival"),
                Some(GameMode::Survival)
            ));
            assert!(matches!(
                GameMode::from_name("creative"),
                Some(GameMode::Creative)
            ));
            assert!(matches!(
                GameMode::from_name("adventure"),
                Some(GameMode::Adventure)
            ));
            assert!(matches!(
                GameMode::from_name("spectator"),
                Some(GameMode::Spectator)
            ));
            assert!(GameMode::from_name("survivax").is_none());
            assert!(GameMode::from_name("spectato").is_none());
        };
        for mode in GameMode::ALL {
            assert_eq!(
                GameMode::from_name(mode.name()),
                Some(mode),
                "{mode:?}"
            );
            // No name contains `x`, so mutating any single
            // position to `x` is always a near-miss, never
            // another mode's name.
            for position in 0..mode.name().len() {
                let mut mutated = mode.name().as_bytes().to_vec();
                mutated[position] = b'x';
                let mutated =
                    std::str::from_utf8(&mutated).unwrap();
                assert_eq!(
                    GameMode::from_name(mutated),
                    None,
                    "{mutated:?}"
                );
            }
        }
        for name in [
            // First byte shared with a real name, wrong
            // length for it (`s` names both lengths).
            "survivalx", "spectato", "creativex", "adventur",
            // Right length, first byte naming no mode.
            "xurvival", "xpectator",
            // Case flips, aliases and lookalikes stay out.
            "Survival", "SPECTATOR", "s", "sp", "ſurvival",
            "", " survival", "survival ",
        ] {
            assert_eq!(GameMode::from_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn inlined_matrix_entry_points_keep_const_and_runtime_semantics() {
        // Regression for the `#[inline]` on `rules`,
        // `bedrock_abilities` and
        // `bedrock_abilities_from_raw_id` (cross-crate
        // single-field readers were paying a call plus the
        // full matrix build per read): the attribute must
        // not change semantics in either evaluation mode —
        // const-evaluated and runtime results agree for
        // every mode/toggle/op combination, and the raw-id
        // entry point agrees with the clamped mode's own
        // derivation over a contiguous raw range plus the
        // extremes, not just the sampled ids above.
        const CONST_RULES: [super::GameModeRules; 4] = [
            GameMode::Survival.rules(),
            GameMode::Creative.rules(),
            GameMode::Adventure.rules(),
            GameMode::Spectator.rules(),
        ];
        const CONST_RAW: (GameMode, super::BedrockGameModeAbilities) =
            GameMode::bedrock_abilities_from_raw_id(99, false, true);
        for (index, mode) in GameMode::ALL.iter().enumerate() {
            assert_eq!(mode.rules(), CONST_RULES[index], "{mode:?}");
            for flying in [false, true] {
                for operator in [false, true] {
                    const fn eval(
                        mode: GameMode,
                        flying: bool,
                        operator: bool,
                    ) -> super::BedrockGameModeAbilities {
                        mode.bedrock_abilities(flying, operator)
                    }
                    assert_eq!(
                        mode.bedrock_abilities(flying, operator),
                        eval(*mode, flying, operator),
                        "{mode:?} flying={flying} operator={operator}"
                    );
                }
            }
        }
        assert_eq!(
            CONST_RAW,
            GameMode::bedrock_abilities_from_raw_id(99, false, true)
        );
        for raw in (-10..=10).chain([i32::MIN, i32::MAX]) {
            for flying in [false, true] {
                for operator in [false, true] {
                    let mode = GameMode::from_id_clamped(raw);
                    assert_eq!(
                        GameMode::bedrock_abilities_from_raw_id(
                            raw, flying, operator,
                        ),
                        (mode, mode.bedrock_abilities(flying, operator)),
                        "raw={raw} flying={flying} operator={operator}"
                    );
                }
            }
        }
    }

    #[test]
    fn lookup_dispatch_matches_the_all_scan_reference() {
        // Regression for the dispatch rewrite of `from_id`,
        // `from_bedrock_wire_id` and
        // `from_bedrock_command_name` (each used to scan
        // `ALL`, the command parser comparing name + short
        // form per mode): the (length, folded first byte)
        // dispatch restates only lengths/first bytes, so
        // every result must still equal the old scan
        // restated here over the owners (`id` /
        // `bedrock_id` / `name` / `short_name` /
        // `command_id_value`), in const context too — a
        // rename or renumbering that breaks the pairing
        // fails here instead of silently misresolving.
        const _: () = {
            assert!(matches!(
                GameMode::from_bedrock_command_name("CREATIVE"),
                Some(GameMode::Creative)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("S"),
                Some(GameMode::Survival)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("spectator"),
                Some(GameMode::Spectator)
            ));
            // Zero-padded numeric spellings at the name
            // lengths still fall through to the numeric
            // form instead of dying in the name dispatch.
            assert!(matches!(
                GameMode::from_bedrock_command_name("00000001"),
                Some(GameMode::Creative)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("+0000002"),
                Some(GameMode::Adventure)
            ));
            assert!(GameMode::from_bedrock_command_name("sp").is_none());
            assert!(GameMode::from_id(3).is_some());
            assert!(GameMode::from_id(4).is_none());
            assert!(GameMode::from_bedrock_wire_id(6).is_some());
            assert!(GameMode::from_bedrock_wire_id(3).is_none());
        };
        fn reference_command(name: &str) -> Option<GameMode> {
            let parsed = GameMode::parse_bedrock_command_int(name);
            for mode in GameMode::ALL {
                let numeric = matches!(
                    (mode.command_id_value(), parsed),
                    (Some(want), Some(got)) if want == got
                );
                if GameMode::lowercase_str_eq_ignore_ascii_case(
                    mode.name(),
                    name,
                ) || numeric
                    || (!mode.is_spectator()
                        && GameMode::lowercase_str_eq_ignore_ascii_case(
                            mode.short_name(),
                            name,
                        ))
                {
                    return Some(mode);
                }
            }
            None
        }
        // Id lookups against the scan, contiguous range
        // plus extremes (viewer/default wire values in
        // range included).
        for id in (-10..=10).chain([i32::MIN, i32::MAX]) {
            assert_eq!(
                GameMode::from_id(id),
                GameMode::ALL
                    .iter()
                    .copied()
                    .find(|mode| mode.id() == id),
                "from_id {id}"
            );
            assert_eq!(
                GameMode::from_bedrock_wire_id(id),
                GameMode::ALL
                    .iter()
                    .copied()
                    .find(|mode| mode.bedrock_id() == id),
                "from_bedrock_wire_id {id}"
            );
        }
        // Every short token over an alphabet covering the
        // short forms in both cases, `d`/`sp` junk, the
        // numeric values, signs and junk.
        const ALPHABET: &[u8] = b"sScCaAdDpP012356+-x ";
        for len in 0..=3usize {
            let total = ALPHABET.len().pow(len as u32);
            for mut code in 0..total {
                let mut token = vec![0u8; len];
                for slot in token.iter_mut() {
                    *slot = ALPHABET[code % ALPHABET.len()];
                    code /= ALPHABET.len();
                }
                let token = std::str::from_utf8(&token).unwrap();
                assert_eq!(
                    GameMode::from_bedrock_command_name(token),
                    reference_command(token),
                    "{token:?}"
                );
            }
        }
        // Every ASCII single byte against the reference:
        // the 1-byte dispatch returns its candidate
        // without re-verifying against `short_name()`,
        // so no byte outside `s`/`S`/`c`/`C`/`a`/`A`
        // (and the numeric tokens) may resolve, and a
        // short-form rename fails here.
        for byte in 0..128u8 {
            let token = [byte];
            let token = std::str::from_utf8(&token).unwrap();
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                reference_command(token),
                "byte {byte:#04x}"
            );
        }
        // Full names/short forms in every case pattern the
        // fold must accept, plus single-position mutations
        // at the dispatched lengths.
        for mode in GameMode::ALL {
            for token in [
                mode.name().to_string(),
                mode.name().to_ascii_uppercase(),
                mode.short_name().to_string(),
                mode.short_name().to_ascii_uppercase(),
            ] {
                assert_eq!(
                    GameMode::from_bedrock_command_name(&token),
                    reference_command(&token),
                    "{token:?}"
                );
            }
            for position in 0..mode.name().len() {
                for byte in [b'x', b'X', b'0', b' '] {
                    let mut mutated = mode.name().as_bytes().to_vec();
                    mutated[position] = byte;
                    let mutated =
                        std::str::from_utf8(&mutated).unwrap();
                    assert_eq!(
                        GameMode::from_bedrock_command_name(mutated),
                        reference_command(mutated),
                        "{mutated:?}"
                    );
                }
            }
        }
        // Numeric spellings across the dispatched lengths:
        // sign and zero padding crossing lengths 1, 8 and
        // 9, every digit, and trailing junk.
        for sign in ["", "+", "-"] {
            for zeroes in 0..=10usize {
                for digit in 0..=9u8 {
                    for suffix in ["", "x", "0"] {
                        let token = format!(
                            "{sign}{}{digit}{suffix}",
                            "0".repeat(zeroes)
                        );
                        assert_eq!(
                            GameMode::from_bedrock_command_name(&token),
                            reference_command(&token),
                            "{token:?}"
                        );
                    }
                }
            }
        }
        for token in [
            "default", "DEFAULT", "d", "D", "ſurvival",
            "spectator\0", "creative\n", "Ｓ", "５",
        ] {
            assert_eq!(
                GameMode::from_bedrock_command_name(token),
                reference_command(token),
                "{token:?}"
            );
        }
    }

    #[test]
    fn direct_bedrock_abilities_match_the_rules_matrix_reference() {
        // Regression for deriving `bedrock_abilities`
        // directly from the predicates instead of
        // building the full 24-field `rules` matrix and
        // reading seven fields back out of it (and for
        // computing each predicate once in `rules`):
        // the direct layer must equal the old
        // rules-derived reference field for field, for
        // every mode, stored flight toggle and op flag,
        // in const context too, and through the raw-id
        // entry point over a contiguous raw range plus
        // the extremes (corrupt ids clamp first, so the
        // reference is the clamped mode's matrix).
        use super::BedrockGameModeAbilities;
        const fn reference(
            mode: GameMode,
            flying: bool,
            operator: bool,
        ) -> BedrockGameModeAbilities {
            let vanilla = mode.update_player_abilities(flying);
            let rules = mode.rules();
            BedrockGameModeAbilities {
                build: vanilla.may_build,
                mine: vanilla.may_build,
                doors: rules.interact_block,
                containers: rules.open_container,
                attack_players: rules.attack_player,
                attack_mobs: rules.attack_mob,
                operator,
                teleport: operator,
                invulnerable: vanilla.invulnerable,
                flying: vanilla.flying,
                allow_flight: vanilla.may_fly,
                infinite_resources: rules.instant_break,
                no_clip: rules.noclip,
            }
        }
        const _: () = {
            let mut index = 0;
            while index < GameMode::ALL.len() {
                let mode = GameMode::ALL[index];
                assert!(matches!(
                    mode.bedrock_abilities(true, true),
                    got if got.doors == reference(mode, true, true).doors
                        && got.no_clip
                            == reference(mode, true, true).no_clip
                        && got.infinite_resources
                            == reference(mode, true, true)
                                .infinite_resources
                ));
                index += 1;
            }
        };
        for mode in GameMode::ALL {
            for flying in [false, true] {
                for operator in [false, true] {
                    assert_eq!(
                        mode.bedrock_abilities(flying, operator),
                        reference(mode, flying, operator),
                        "{mode:?} flying={flying} operator={operator}"
                    );
                }
            }
        }
        for raw in (-10..=10).chain([i32::MIN, i32::MAX]) {
            for flying in [false, true] {
                for operator in [false, true] {
                    let (mode, got) =
                        GameMode::bedrock_abilities_from_raw_id(
                            raw, flying, operator,
                        );
                    assert_eq!(
                        mode,
                        GameMode::from_id_clamped(raw),
                        "raw={raw}"
                    );
                    assert_eq!(
                        got,
                        reference(mode, flying, operator),
                        "raw={raw} flying={flying} operator={operator}"
                    );
                }
            }
        }
    }

    #[test]
    fn inlined_identity_entry_points_keep_const_and_runtime_semantics() {
        // Regression for the `#[inline]` on the small
        // identity/predicate/lookup entry points (`id`,
        // `from_bedrock_wire_id`, `from_id`,
        // `from_id_clamped`, `name`,
        // `bedrock_display_name`, `by_id`, `is_survival`,
        // `is_creative`, `is_spectator`): cross-crate
        // per-tick/per-packet readers were paying a real
        // call per read in non-LTO builds because a
        // non-generic `pub` function's MIR is unavailable
        // downstream without it. The attribute must not
        // change semantics in either evaluation mode —
        // const-evaluated and runtime results agree for
        // every mode and for raw/wire ids over a
        // contiguous range plus the extremes (clamp,
        // strict and fallback lookups included, so the
        // spectator renumbering and the viewer/default
        // rejections stay pinned through the inlined
        // surface).
        const CONST_IDS: [i32; 4] = [
            GameMode::Survival.id(),
            GameMode::Creative.id(),
            GameMode::Adventure.id(),
            GameMode::Spectator.id(),
        ];
        const CONST_NAMES: [&str; 4] = [
            GameMode::Survival.name(),
            GameMode::Creative.name(),
            GameMode::Adventure.name(),
            GameMode::Spectator.name(),
        ];
        const CONST_DISPLAY: [&str; 4] = [
            GameMode::Survival.bedrock_display_name(),
            GameMode::Creative.bedrock_display_name(),
            GameMode::Adventure.bedrock_display_name(),
            GameMode::Spectator.bedrock_display_name(),
        ];
        const _: () = {
            assert!(GameMode::Survival.is_survival());
            assert!(GameMode::Adventure.is_survival());
            assert!(GameMode::Creative.is_creative());
            assert!(!GameMode::Spectator.is_creative());
            assert!(GameMode::Spectator.is_spectator());
            assert!(matches!(
                GameMode::from_id_clamped(99),
                GameMode::Spectator
            ));
            assert!(matches!(
                GameMode::from_id_clamped(-1),
                GameMode::Survival
            ));
            assert!(matches!(GameMode::by_id(99), GameMode::Survival));
            assert!(GameMode::from_id(4).is_none());
            assert!(matches!(
                GameMode::from_bedrock_wire_id(6),
                Some(GameMode::Spectator)
            ));
            assert!(GameMode::from_bedrock_wire_id(5).is_none());
        };
        for (index, mode) in GameMode::ALL.iter().enumerate() {
            assert_eq!(mode.id(), CONST_IDS[index], "{mode:?}");
            assert_eq!(mode.name(), CONST_NAMES[index], "{mode:?}");
            assert_eq!(
                mode.bedrock_display_name(),
                CONST_DISPLAY[index],
                "{mode:?}"
            );
            const fn predicates(mode: GameMode) -> (bool, bool, bool) {
                (
                    mode.is_survival(),
                    mode.is_creative(),
                    mode.is_spectator(),
                )
            }
            assert_eq!(
                (
                    mode.is_survival(),
                    mode.is_creative(),
                    mode.is_spectator()
                ),
                predicates(*mode),
                "{mode:?}"
            );
        }
        for raw in (-10..=10).chain([i32::MIN, i32::MAX]) {
            const fn eval(
                raw: i32,
            ) -> (
                Option<GameMode>,
                GameMode,
                GameMode,
                Option<GameMode>,
            ) {
                (
                    GameMode::from_id(raw),
                    GameMode::from_id_clamped(raw),
                    GameMode::by_id(raw),
                    GameMode::from_bedrock_wire_id(raw),
                )
            }
            assert_eq!(
                (
                    GameMode::from_id(raw),
                    GameMode::from_id_clamped(raw),
                    GameMode::by_id(raw),
                    GameMode::from_bedrock_wire_id(raw),
                ),
                eval(raw),
                "raw={raw}"
            );
        }
    }

    #[test]
    fn fused_numeric_command_tail_matches_command_id_filter() {
        // Regression for fusing the numeric tail of
        // `from_bedrock_command_name` into one range
        // check plus an `ALL` index (it used to dispatch
        // through `from_id`, then match
        // `command_id_value`): the fused form relies on
        // the command values being exactly the ids below
        // spectator's, so it must equal that old
        // composition for sign / zero-padded spellings
        // of every digit — crossing the 1/8/9-byte name
        // dispatch lengths, spectator's `3`, the default
        // `5` and negatives included — in const context
        // too. A command-value or id renumbering that
        // breaks the meeting point fails here instead of
        // resolving a spectator/default token to a mode.
        const _: () = {
            assert!(matches!(
                GameMode::from_bedrock_command_name("2"),
                Some(GameMode::Adventure)
            ));
            assert!(matches!(
                GameMode::from_bedrock_command_name("-0"),
                Some(GameMode::Survival)
            ));
            assert!(GameMode::from_bedrock_command_name("3").is_none());
            assert!(GameMode::from_bedrock_command_name("5").is_none());
        };
        for sign in ["", "+", "-"] {
            for zeroes in 0..=8usize {
                for digit in 0..=9u8 {
                    let token = format!(
                        "{sign}{}{digit}",
                        "0".repeat(zeroes)
                    );
                    let reference =
                        match GameMode::parse_bedrock_command_int(
                            &token,
                        ) {
                            Some(value) => {
                                match GameMode::from_id(value) {
                                    Some(mode)
                                        if matches!(
                                            mode.command_id_value(),
                                            Some(want)
                                                if want == value
                                        ) =>
                                    {
                                        Some(mode)
                                    }
                                    _ => None,
                                }
                            }
                            None => None,
                        };
                    assert_eq!(
                        GameMode::from_bedrock_command_name(&token),
                        reference,
                        "{token:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn inlined_private_helpers_keep_const_and_runtime_semantics() {
        // Regression for the `#[inline]` on the two private
        // helpers behind the inlined public entry points
        // (`bedrock_id` behind `bedrock_id_from_raw_id` /
        // `from_bedrock_wire_id`, `update_player_abilities`
        // behind `rules` / `bedrock_abilities` /
        // `bedrock_abilities_from_raw_id`): the attribute
        // must not change semantics in either evaluation
        // mode — const-evaluated and runtime helper results
        // agree for every mode and stored flight toggle,
        // and the public entry points still derive exactly
        // those helper values (spectator wire renumbering
        // and forced flight included).
        const CONST_WIRE_IDS: [i32; 4] = [
            GameMode::Survival.bedrock_id(),
            GameMode::Creative.bedrock_id(),
            GameMode::Adventure.bedrock_id(),
            GameMode::Spectator.bedrock_id(),
        ];
        const _: () = {
            assert!(GameMode::Spectator.bedrock_id() == 6);
            assert!(
                GameMode::Spectator
                    .update_player_abilities(false)
                    .flying
            );
            assert!(
                !GameMode::Survival
                    .update_player_abilities(true)
                    .flying
            );
        };
        for (index, mode) in GameMode::ALL.iter().enumerate() {
            assert_eq!(mode.bedrock_id(), CONST_WIRE_IDS[index], "{mode:?}");
            assert_eq!(
                GameMode::bedrock_id_from_raw_id(mode.id()),
                mode.bedrock_id(),
                "{mode:?}"
            );
            assert_eq!(
                GameMode::from_bedrock_wire_id(mode.bedrock_id()),
                Some(*mode),
                "{mode:?}"
            );
            for flying in [false, true] {
                const fn eval(
                    mode: GameMode,
                    flying: bool,
                ) -> GameModeAbilities {
                    mode.update_player_abilities(flying)
                }
                let abilities = mode.update_player_abilities(flying);
                assert_eq!(abilities, eval(*mode, flying), "{mode:?}");
                assert_eq!(
                    mode.bedrock_abilities(flying, false).flying,
                    abilities.flying,
                    "{mode:?} flying={flying}"
                );
                assert_eq!(
                    mode.bedrock_abilities(flying, false).allow_flight,
                    abilities.may_fly,
                    "{mode:?} flying={flying}"
                );
                assert_eq!(
                    mode.rules().can_fly,
                    abilities.may_fly,
                    "{mode:?} flying={flying}"
                );
            }
        }
    }
}
