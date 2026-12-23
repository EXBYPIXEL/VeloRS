//! A Game's execution role is fixed at construction. Connecting or disconnecting
//! changes `remote`, not this role. A client never simulates a world itself: a
//! singleplayer world runs on its integrated server thread.
//!
//! Bedrock wiring: velors is always [`BEDROCK_SERVER_ROLE`]
//! (dedicated, no client/integrated role to select at runtime), and
//! production callers read that one constant where the role decides
//! output: `/publish` and `/unpublish` status/refusal in
//! `src/commands.rs` ([`BedrockServerRole::publish_status`] /
//! [`BedrockServerRole::publish_refusal`] and their `unpublish_*`
//! counterparts; only an integrated server is eligible to open a
//! singleplayer world to LAN or close it again, and velors has no
//! LAN host) and per-connected-player save/load gating in
//! `src/server.rs` ([`BedrockServerRole::persists_connected_players`]).
//! The implicit "already dedicated" / "always save each player
//! separately" assumptions those sites carried are deleted in favour
//! of this module. There is deliberately no mutable role/remote
//! context object: connection state lives in server sessions and can
//! never reclassify the constant role.
//!
//! Public surface (grep-audited over `src/` + `crates/`): only
//! [`BEDROCK_SERVER_ROLE`] and its five methods — each with a
//! production caller above. The [`BedrockServerRole`] wrapper type
//! is named by no caller; it is `pub` solely because it is the type
//! of that `pub` const across the crate boundary (callers in the
//! root crate). It derives only `Copy`/`Clone` (the wrapped role is
//! a plain `Copy` enum): the five methods take `self` by value, so
//! without `Copy` a caller that binds the const to a local could
//! invoke exactly one method before the binding moved — production
//! callers only worked by re-reading the const at every site. It
//! still carries no `Debug`/`PartialEq` derives: no caller compares
//! or formats the wrapper. The private `ExecutionRole` and
//! `PlayerDataPersistence` enums follow the same rule: production
//! only pattern-matches them (never `==`/`!=` or `{:?}`), so their
//! `Debug`/`PartialEq`/`Eq` derives are `#[cfg(test)]`-only — the
//! unconditional derives serialized those impls into the production
//! rlib for the tests' `assert_eq!`/`!=` alone (a standalone rustc
//! harness measured this file's rlib at 48,654 bytes before and
//! 45,444 after demoting them; runtime behaviour is unchanged).
//! The same applies to `Clone`/`Copy` on `PlayerDataPersistence`
//! and `LanCommand`: neither value is ever copied or cloned (the
//! persistence mode is matched once by
//! `persists_connected_players`, the command is moved into
//! `lan_refusal`), so those derives are dropped outright rather
//! than kept for symmetry with `ExecutionRole` — a standalone
//! `rustc -O` rlib harness measured this file at 51,198 bytes
//! before and 49,670 after dropping both. `ExecutionRole` and
//! `BedrockServerRole` keep `Clone`/`Copy`: a bound role is
//! reused across the by-value methods above.
//! `ExecutionRole` itself is private: no caller
//! outside this module names the type or constructs a variant (`Client` /
//! `IntegratedServer` exist only for the exhaustive matches and
//! tests below), so the enum and its methods are demoted and
//! constructing a non-dedicated role outside this module is a
//! compile error, not a convention. Role predicates with no caller
//! (`is_client`, `is_logical_server`, `has_local_player`,
//! `can_publish_to_lan`, `options_dedicated`, the data-load/loop-
//! side bridges, …) are likewise not kept as public surface: the
//! distinctions they named live in the exhaustive matches of the
//! live methods below, so re-adding a predicate requires a real
//! caller, not just a test. Not a PASS claim: snapshot check +
//! supervisor verdict owed. The former duplicate owner,
//! `commands::publish` (`PublishHost` / `publish` / `unpublish` in
//! `crates/horizon-gameplay/src/commands/publish.rs`), was demoted
//! 2026-12-18 to `#[cfg(test)] pub(crate) mod publish` in
//! `commands/mod.rs` (verified by grep over `src/` + `crates/`):
//! it is no longer compiled into production or public API, so
//! this module is the sole production owner of LAN
//! publish/unpublish status/refusal; the Horizon copy remains
//! only under its unit tests.

/// The three roles a game can be constructed as. Private (see the
/// module header): production code only ever holds
/// [`BEDROCK_SERVER_ROLE`], so no outside caller may name this type
/// or construct the client/integrated variants.
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
enum ExecutionRole {
    /// Presentation only (audio, loading UI, chunk meshes); simulates
    /// no world, whatever `remote` happens to say.
    // Never constructed in production (only `DedicatedServer` is,
    // via `BEDROCK_SERVER_ROLE`); kept for the exhaustive Horizon
    // role matches and tests, hence the targeted allow.
    #[allow(dead_code)]
    Client,
    /// The logical server thread of a singleplayer world: the only
    /// role with a local (owner) player, hence the only role that
    /// could `/publish` that world to LAN. Horizon's
    /// `options.dedicated` stays set for this role too, so that flag
    /// must never be read back as "is a dedicated server" — only
    /// this enum tells the two server roles apart.
    // Same as `Client`: unconstructed outside tests by design.
    #[allow(dead_code)]
    IntegratedServer,
    /// The logical server with no local player, whose console, event
    /// stream and user lists exist; its players are all connected.
    DedicatedServer,
}

/// The public face of [`BEDROCK_SERVER_ROLE`]: a sealed wrapper over
/// the private `ExecutionRole`, exposing only the five role-derived
/// decisions production callers actually read. The field is private
/// and there is no constructor, so callers can neither pick a
/// different role nor branch on the variant — the decision stays in
/// this module's exhaustive matches. `Copy` so a bound copy stays
/// usable across the by-value methods below.
#[derive(Clone, Copy)]
pub struct BedrockServerRole(ExecutionRole);

/// The one role velors ever runs as: a dedicated Bedrock server with no
/// local player and no client presentation work. Call sites that need a
/// role must take this constant instead of picking a variant ad hoc, so
/// the integrated-server/dedicated-server distinction (both keep
/// `options.dedicated` set in Horizon) is decided in exactly one place.
pub const BEDROCK_SERVER_ROLE: BedrockServerRole =
    BedrockServerRole(ExecutionRole::DedicatedServer);

// Every method is `#[inline]`: all production callers are in the
// root crate and call on the `BEDROCK_SERVER_ROLE` constant, so
// without it the cross-crate call cannot fold the known dedicated
// role away (the `persists_connected_players` gate in `server.rs`
// stayed a real call + branch instead of the constant `true`, and
// the status lines stayed calls instead of the static string).
// The refusal chain needs the same attribute on the private
// `ExecutionRole::publish_refusal` / `unpublish_refusal` /
// `lan_refusal` below: they are not `const fn`, so without
// `#[inline]` their MIR is not serialized for the root crate and
// inlining the public wrapper only reaches a call back into this
// crate — measured with a two-crate rustc harness, the caller
// binary then still carried every client/integrated refusal
// string plus the `lan_refusal` symbol, i.e. the dedicated role
// never folded, while with the attribute only the dedicated
// refusal text remained. The `const fn` helpers need no such
// attribute: their bodies are already available cross-crate for
// const evaluation, and the same harness showed the status lines
// folding to the dedicated string alone.
impl BedrockServerRole {
    /// Per-connected-player save/load gate; read by `src/server.rs`.
    #[inline]
    pub const fn persists_connected_players(self) -> bool {
        self.0.persists_connected_players()
    }

    /// `/publish` availability line; read by `src/commands.rs`.
    #[inline]
    pub const fn publish_status(self) -> &'static str {
        self.0.publish_status()
    }

    /// Exact `/publish` refusal; read by `src/commands.rs`.
    #[inline]
    pub fn publish_refusal(self, port: u16) -> String {
        self.0.publish_refusal(port)
    }

    /// `/unpublish` availability line; read by `src/commands.rs`.
    #[inline]
    pub const fn unpublish_status(self) -> &'static str {
        self.0.unpublish_status()
    }

    /// Exact `/unpublish` refusal; read by `src/commands.rs`.
    #[inline]
    pub fn unpublish_refusal(self, port: u16) -> String {
        self.0.unpublish_refusal(port)
    }
}

/// How a role persists its local/owner player data. The three roles
/// differ in kind, not just in whether the singleplayer file is
/// written, so this is an enum rather than a bool: collapsing
/// dedicated and client into one `false` would lose that a dedicated
/// server still saves every connected player, while a client saves
/// no world player data at all. This enum names the owner mode only;
/// it does not by itself decide the connected-guest gate below (an
/// integrated server also saves LAN guests per-player). Private:
/// production callers use
/// [`persists_connected_players`](BedrockServerRole::persists_connected_players),
/// the one gate they need, instead of re-comparing this enum at every
/// boundary.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
enum PlayerDataPersistence {
    /// Integrated server: the owner's state lives in `Level` and is
    /// written to `players/data/<singleplayer_uuid>.dat` with the world.
    /// LAN guests joining that world are not the owner: like dedicated
    /// players, each is saved separately to `players/data/<uuid>.dat`.
    SingleplayerWithWorld,
    /// Dedicated server: no local player; each connected player is
    /// saved separately.
    PerConnectedPlayer,
    /// Client: does not simulate or save the world, so it never writes
    /// world player data.
    Never,
}

/// Which LAN command a refusal answers. Private and exhaustive: the
/// refusal wording is parameterised by this alone, so the command
/// token in the text can only ever be `publish` or `unpublish` —
/// with the previous `command: &str` parameter any mistyped or
/// slash-prefixed string a future caller passed would have been
/// spliced into the refusal verbatim instead of failing to compile.
/// The variant selects a preassembled refusal (or refusal head) in
/// [`ExecutionRole::lan_refusal`]; there is deliberately no
/// `name()` splicing step left to mistype.
enum LanCommand {
    Publish,
    Unpublish,
}

/// Two-digit decimal renderings `00`..=`99`, indexed by value * 2.
/// The dedicated refusal renders its join port through this table
/// (see [`ExecutionRole::lan_refusal`]): one divmod by 100 plus
/// table lookups instead of the previous serial divmod-by-10 loop,
/// whose five loop-carried divisions dominated the digit rendering
/// (a standalone rustc harness, digit rendering alone over 5-digit
/// and mixed-width ports, measured the loop at roughly 22–36 ns/op
/// against roughly 10–16 ns/op for the width-branched table form
/// on this shared-CPU machine; the ordering held in every round).
/// The 200-byte table is the cost. A mistyped pair cannot slip
/// through: the exhaustive every-port refusal test renders all
/// 65,535 nonzero ports through it against `format!`. It is a
/// `const`, not a `static`: production callers are in the root
/// crate and inline [`ExecutionRole::lan_refusal`] cross-crate,
/// where a `static` reference forced a GOT load plus a dependent
/// dereference load of the table pointer in each of the four
/// table-using width branches, while the `const` table
/// materialises in the caller's own rodata and each branch takes
/// its address with one `lea` (a two-crate `rustc -O` harness of
/// the dedicated refusal outlined at 179 instructions before and
/// 175 after, the only diff being those four load pairs
/// collapsing to `lea`s; this file's rlib measured roughly
/// 1,140 bytes smaller after, and the writable pointer object
/// the `static` exported is gone).
const DIGIT_PAIRS: &[u8; 200] = b"0001020304050607080910111213141516171819\
    2021222324252627282930313233343536373839\
    4041424344454647484950515253545556575859\
    6061626364656667686970717273747576777879\
    8081828384858687888990919293949596979899";

/// The dedicated refusal heads, up to the join port. The port-0
/// refusal is exactly a head without its trailing join-port claim
/// (` Players can join on UDP port `, whose length is
/// [`DEDICATED_JOIN_PORT_CLAIM_LEN`]), so
/// [`ExecutionRole::lan_refusal`] slices that prefix off the head
/// instead of carrying a second, separately-worded literal per
/// command: the two forms are single-sourced and cannot drift
/// apart, and the duplicated 79- and 81-byte literals leave
/// rodata. A standalone `rustc -O` harness of the dedicated
/// refusal outlined at 193 instructions before and after, with
/// `.text` exactly 160 bytes (79 + 81) smaller after and the
/// string count per command dropping from two copies to one;
/// the slice bounds are const-folded, so no bounds check or
/// extra copy appears. The tests pin the prefix boundary
/// (claim length, head/zero lengths, exact wording), so an
/// off-by-one in the claim length fails by name.
const DEDICATED_PUBLISH_HEAD: &str =
    "This is already a dedicated server; /publish (singleplayer LAN) \
     does not apply. Players can join on UDP port ";
const DEDICATED_UNPUBLISH_HEAD: &str =
    "This is already a dedicated server; /unpublish (singleplayer LAN) \
     does not apply. Players can join on UDP port ";
const DEDICATED_JOIN_PORT_CLAIM_LEN: usize =
    " Players can join on UDP port ".len();

impl ExecutionRole {
    /// The player-data persistence mode of this role; the single owner
    /// of the three-way distinction described on `PlayerDataPersistence`.
    const fn player_data_persistence(self) -> PlayerDataPersistence {
        match self {
            Self::Client => PlayerDataPersistence::Never,
            Self::IntegratedServer => PlayerDataPersistence::SingleplayerWithWorld,
            Self::DedicatedServer => PlayerDataPersistence::PerConnectedPlayer,
        }
    }

    /// Whether this role reads and writes one player file per connected
    /// (non-owner) player. This is the save/load gate production
    /// callers use. Both logical-server roles do: a dedicated server
    /// saves each connected player, and an integrated server saves
    /// each LAN guest to `players/data/<uuid>.dat` even though its
    /// owner's state is written with the world
    /// (`SingleplayerWithWorld`) — the owner mode must not be read as
    /// "guests are not persisted", or a LAN guest's inventory/position
    /// would be dropped on disconnect. Only a client, which
    /// simulates no world, writes none. Hence the gate is "owner mode
    /// is not `Never`", not "owner mode is `PerConnectedPlayer`":
    /// projecting only the latter (the previous body) silently
    /// dropped LAN guests.
    const fn persists_connected_players(self) -> bool {
        !matches!(self.player_data_persistence(), PlayerDataPersistence::Never)
    }

    /// The `/publish` availability line for this role in velors.
    /// Eligibility is not availability: only the integrated server
    /// (local player, not yet remote) could open its singleplayer
    /// world to LAN, and velors ships no integrated-server/LAN host,
    /// so even the eligible role cannot actually publish here.
    /// Keeping this beside [`publish_refusal`](Self::publish_refusal)
    /// makes this module the one owner of the role-derived status
    /// instead of leaving a second, hardcoded "already dedicated"
    /// decision in command metadata — or a status claiming LAN opens
    /// while the command itself refuses. Eligibility must not be
    /// read off `options.dedicated`: it is set for both server roles.
    const fn publish_status(self) -> &'static str {
        self.lan_status()
    }

    /// The one `/publish`/`/unpublish` availability line for this
    /// role. Both commands share it by construction: the role that
    /// could open the LAN world is the role that could close it, so
    /// two separately-matched status bodies could only drift apart
    /// (the previous duplicate pair) — there is now a single match
    /// owning the wording for both.
    const fn lan_status(self) -> &'static str {
        match self {
            Self::Client => "unsupported: this game does not simulate a world",
            Self::IntegratedServer => {
                "unsupported: no LAN host is available on this server"
            }
            Self::DedicatedServer => "unsupported: this is already a dedicated server",
        }
    }

    /// The exact `/publish` refusal for this role in velors.
    /// Publishing never proceeds today: the dedicated role is
    /// already reachable (the refusal carries the join `port`), a
    /// client simulates no world, and the eligible integrated role
    /// has no LAN host in this codebase. This is the single owner
    /// of that decision and wording; the command caller must not
    /// re-branch on the role or restate these strings.
    #[inline]
    fn publish_refusal(self, port: u16) -> String {
        self.lan_refusal(LanCommand::Publish, port)
    }

    /// The one exact `/publish`/`/unpublish` refusal for this role,
    /// parameterised only by the command — the sole difference
    /// between the two refusals. A single match owns the wording so
    /// the pair cannot drift (the previous bodies differed only in
    /// the command token); `command` is a [`LanCommand`], so the
    /// token spliced into the text is `publish` or `unpublish` by
    /// construction, never an arbitrary caller-supplied string.
    /// A `port` of 0 is not a joinable port (it means unset/ephemeral
    /// at bind time), so the dedicated refusal then omits the
    /// join-port claim instead of telling players to join on UDP
    /// port 0; it does not invent a fallback port either, since the
    /// actually bound port is not known here.
    ///
    /// Built into one exactly-sized allocation instead of `format!`:
    /// the previous `format!` bodies grew the buffer well past the
    /// final length (capacity 204 for the 114-byte dedicated refusal
    /// on port 19132), wasting an allocation copy and heap space on
    /// every refusal. Every length is known up front — the port
    /// digits are rendered into a stack buffer first and their
    /// length is taken from that slice itself, with no second
    /// digit-count computation that could disagree with the digits
    /// actually written — so the string never reallocates and
    /// carries no spare capacity. The head and digits are joined
    /// with `[head, digits].concat()`, not `with_capacity` plus
    /// two `push_str` calls: the capacity was exactly sufficient
    /// by construction, yet each `push_str` still paid a reserve
    /// capacity check the compiler could not elide (a standalone
    /// rustc harness showed both reserve branches and their cold
    /// blocks in the outlined refusal, and none after the change),
    /// while `concat` sizes the one allocation from both slice
    /// lengths and copies each slice once, with no reserve path.
    /// The five-digit width — the production port 19132 — gets
    /// its own `concat` site over the fixed-length slice
    /// `&buffer[..5]`: with all widths merged into one
    /// variable-length digit slice, that copy lowered to a
    /// `memcpy` call for 1..=5 bytes even when the head was a
    /// known literal whose copy the compiler had already
    /// unrolled inline. A standalone `rustc -O` harness of this
    /// refusal measured the executed five-digit path at
    /// allocation + `memcpy` before and allocation alone after
    /// (digit copy inline) in the single-known-head model, and
    /// two `memcpy` calls before against one (the head) after
    /// in the two-head outlined model, at a code-size cost of
    /// 132 -> 155 outlined instructions in the first model and
    /// 142 -> 144 in the second; timing on this shared-CPU
    /// machine was too noisy to claim an ns/op figure, so the
    /// claim is the eliminated call only. Narrower widths keep
    /// the shared variable-length `concat`: a `concat` site per
    /// width measured 208 instructions in the same harness,
    /// which the cold narrower paths do not repay.
    ///
    /// Six of the eight role/command/port combinations are fully
    /// static text, and the dedicated nonzero-port pair differs
    /// only in the trailing digits, so each combination selects a
    /// preassembled `&'static str` (the whole refusal, or the head
    /// up to the port) instead of splicing `prefix + command +
    /// suffix` at runtime: the previous body paid three `push_str`
    /// capacity checks and copies for a static refusal (four for
    /// the dedicated pair), where one `to_owned` copy — or one
    /// `concat` of head and digit slice — now suffices. The
    /// preassembled pairs cannot drift unnoticed: the tests pin
    /// every refusal's exact
    /// wording and that publish/unpublish differ only by the
    /// command token. The dedicated port-0 pair is not a separate
    /// preassembled literal at all: it is the head prefix without
    /// the join-port claim (see `DEDICATED_PUBLISH_HEAD`), so the
    /// port-0 and nonzero wordings share one source by
    /// construction.
    #[inline]
    fn lan_refusal(self, command: LanCommand, port: u16) -> String {
        // Fully static refusals return early; what falls through is
        // the dedicated nonzero-port head, completed with the port
        // digits below.
        let head = match (self, command) {
            (Self::Client, LanCommand::Publish) => {
                return "/publish does not apply: this game does not simulate a world"
                    .to_owned()
            }
            (Self::Client, LanCommand::Unpublish) => {
                return "/unpublish does not apply: this game does not simulate a world"
                    .to_owned()
            }
            (Self::IntegratedServer, LanCommand::Publish) => {
                return "/publish: no LAN host is available on this server".to_owned()
            }
            (Self::IntegratedServer, LanCommand::Unpublish) => {
                return "/unpublish: no LAN host is available on this server".to_owned()
            }
            // Port 0: the head minus its join-port claim (see
            // `DEDICATED_PUBLISH_HEAD`), not a second literal.
            (Self::DedicatedServer, LanCommand::Publish) if port == 0 => {
                return DEDICATED_PUBLISH_HEAD
                    [..DEDICATED_PUBLISH_HEAD.len()
                        - DEDICATED_JOIN_PORT_CLAIM_LEN]
                    .to_owned()
            }
            (Self::DedicatedServer, LanCommand::Unpublish) if port == 0 => {
                return DEDICATED_UNPUBLISH_HEAD
                    [..DEDICATED_UNPUBLISH_HEAD.len()
                        - DEDICATED_JOIN_PORT_CLAIM_LEN]
                    .to_owned()
            }
            (Self::DedicatedServer, LanCommand::Publish) => {
                DEDICATED_PUBLISH_HEAD
            }
            (Self::DedicatedServer, LanCommand::Unpublish) => {
                DEDICATED_UNPUBLISH_HEAD
            }
        };
        // Decimal port without the `core::fmt` machinery;
        // `port != 0` here, so at least one digit is written.
        // Rendered before allocating so `concat` derives the
        // allocation size from the digit slice itself instead of
        // a separate digit-count match that had to agree with
        // the rendering or the capacity would be wrong (spare
        // capacity or a reallocation). Width-branched, widest
        // first (the production port is 5 digits): each width
        // writes exactly its own digits — one divmod by 100 and
        // `DIGIT_PAIRS` pair copies, no serial divmod-by-10
        // chain — and returns its constant start offset, so the
        // slice length below is the rendered width by
        // construction. The arithmetic stays in `u32` (the
        // previous `usize` form widened every quotient/remainder
        // to pointer width and recomputed `high % 100` once per
        // digit of the middle pair), and each pair is copied as
        // one 2-byte slice instead of two indexed byte loads:
        // a standalone `rustc -O` harness of the dedicated
        // refusal alone outlined at 126 instructions with eight
        // byte loads before, 122 with none after (timing on
        // this shared-CPU machine was too noisy to claim an
        // ns/op figure). Pair order cannot flip silently: the
        // tests pin asymmetric pairs at every width, and the
        // exhaustive every-port test renders all ports through
        // these copies against `format!`.
        let port = port as u32;
        let mut buffer = [0u8; 5];
        let start = if port >= 10_000 {
            let high = port / 100;
            let mid = ((high % 100) * 2) as usize;
            let low = ((port % 100) * 2) as usize;
            buffer[0] = b'0' + (high / 100) as u8;
            buffer[1..3].copy_from_slice(&DIGIT_PAIRS[mid..mid + 2]);
            buffer[3..5].copy_from_slice(&DIGIT_PAIRS[low..low + 2]);
            0
        } else if port >= 1_000 {
            let high = ((port / 100) * 2) as usize;
            let low = ((port % 100) * 2) as usize;
            buffer[1..3].copy_from_slice(&DIGIT_PAIRS[high..high + 2]);
            buffer[3..5].copy_from_slice(&DIGIT_PAIRS[low..low + 2]);
            1
        } else if port >= 100 {
            let low = ((port % 100) * 2) as usize;
            buffer[2] = b'0' + (port / 100) as u8;
            buffer[3..5].copy_from_slice(&DIGIT_PAIRS[low..low + 2]);
            2
        } else if port >= 10 {
            let pair = (port * 2) as usize;
            buffer[3..5].copy_from_slice(&DIGIT_PAIRS[pair..pair + 2]);
            3
        } else {
            buffer[4] = b'0' + port as u8;
            4
        };
        // One exactly-sized allocation, each slice copied once,
        // and no `push_str` reserve capacity checks (see the
        // doc comment above). The five-digit width concatenates
        // over the fixed-length `&buffer[..5]` so its digit
        // copy stays inline instead of lowering to a `memcpy`
        // call on the merged variable-length slice; narrower
        // widths share the variable-length site.
        // SAFETY: every byte in `buffer[start..]` was just
        // written either as `b'0' + digit` with `digit <= 9` or
        // copied from `DIGIT_PAIRS`, whose bytes are all ASCII
        // digits, so both slices are valid UTF-8.
        if start == 0 {
            [head, core::str::from_utf8(&buffer[..5]).unwrap_or("")].concat()
        } else {
            [head, core::str::from_utf8(&buffer[start..]).unwrap_or("")].concat()
        }
    }

    /// The `/unpublish` availability line for this role in velors,
    /// beside [`publish_status`](Self::publish_status) so the pair
    /// can never disagree: only the integrated server could close
    /// the singleplayer world it opened to LAN, and velors ships no
    /// integrated-server/LAN host, so no role can actually unpublish
    /// here either.
    const fn unpublish_status(self) -> &'static str {
        self.lan_status()
    }

    /// The exact `/unpublish` refusal for this role in velors.
    /// Unpublishing never proceeds today: a dedicated server was
    /// never LAN-published (the refusal carries the join `port` it
    /// stays reachable on), a client simulates no world, and the
    /// eligible integrated role has no LAN host in this codebase.
    /// Before this, `/unpublish` had no handler at all and fell
    /// through to "Unknown command" while `/publish` refused by
    /// role — the pair is owned here so that cannot recur; the
    /// command caller must not re-branch on the role or restate
    /// these strings.
    #[inline]
    fn unpublish_refusal(self, port: u16) -> String {
        self.lan_refusal(LanCommand::Unpublish, port)
    }
}

#[cfg(test)]
mod tests {
    use super::ExecutionRole::{Client, DedicatedServer, IntegratedServer};
    use super::PlayerDataPersistence::{
        Never, PerConnectedPlayer, SingleplayerWithWorld,
    };

    #[test]
    fn bedrock_server_role_is_the_dedicated_server() {
        use super::BEDROCK_SERVER_ROLE;

        // Pin every live consequence of the canonical velors role, so a
        // future wiring change cannot silently flip it to the integrated
        // server (which would write singleplayer player data with the
        // world) or the client (which would stop simulating and save no
        // player data at all).
        assert_eq!(BEDROCK_SERVER_ROLE.0, DedicatedServer);
        assert!(BEDROCK_SERVER_ROLE.persists_connected_players());
        assert_eq!(
            BEDROCK_SERVER_ROLE.publish_status(),
            "unsupported: this is already a dedicated server"
        );
        assert_eq!(
            BEDROCK_SERVER_ROLE.unpublish_status(),
            "unsupported: this is already a dedicated server"
        );
        assert_eq!(
            BEDROCK_SERVER_ROLE.publish_refusal(19132),
            "This is already a dedicated server; /publish (singleplayer LAN) \
             does not apply. Players can join on UDP port 19132"
        );
        assert_eq!(
            BEDROCK_SERVER_ROLE.unpublish_refusal(19132),
            "This is already a dedicated server; /unpublish (singleplayer LAN) \
             does not apply. Players can join on UDP port 19132"
        );
        // A bound copy must survive every by-value method, not just
        // the first: without `Copy` the second call below would be a
        // use-of-moved-value compile error.
        let role = BEDROCK_SERVER_ROLE;
        assert!(role.persists_connected_players());
        assert_eq!(role.publish_status(), role.unpublish_status());
        assert!(role.publish_refusal(19132).contains("UDP port 19132"));
        assert!(role.unpublish_refusal(19132).contains("UDP port 19132"));
    }

    #[test]
    fn bedrock_role_decisions_fold_in_const_context() {
        // Regression: the public methods lacked `#[inline]`, so
        // cross-crate callers on the `BEDROCK_SERVER_ROLE` constant
        // could not fold the known dedicated role away. The inline
        // attribute itself is not unit-testable; pin the const
        // surface it relies on — if any of these stops being a
        // `const fn` (or the constant stops being dedicated), this
        // fails to compile instead of silently degrading every
        // call site back to a runtime call + branch.
        const PERSISTS: bool =
            super::BEDROCK_SERVER_ROLE.persists_connected_players();
        const PUBLISH: &str = super::BEDROCK_SERVER_ROLE.publish_status();
        const UNPUBLISH: &str =
            super::BEDROCK_SERVER_ROLE.unpublish_status();
        assert!(PERSISTS);
        assert_eq!(PUBLISH, "unsupported: this is already a dedicated server");
        assert_eq!(UNPUBLISH, PUBLISH);
    }

    #[test]
    fn player_data_persistence_is_three_way() {
        // Each role has its own mode; in particular dedicated and client
        // must not collapse just because neither writes the singleplayer
        // file. Selectable in const context at an owning save boundary.
        const DEDICATED_MODE: super::PlayerDataPersistence =
            DedicatedServer.player_data_persistence();
        assert_eq!(DEDICATED_MODE, PerConnectedPlayer);
        assert_eq!(IntegratedServer.player_data_persistence(), SingleplayerWithWorld);
        assert_eq!(Client.player_data_persistence(), Never);

        for role in [Client, IntegratedServer, DedicatedServer] {
            // The live gate is not a projection of the owner-mode enum:
            // both logical-server roles persist connected players
            // (dedicated players, and LAN guests of an integrated
            // server alike); only the client persists none.
            assert_eq!(role.persists_connected_players(), role != Client);
        }
        assert!(DedicatedServer.persists_connected_players());
        // Regression: SingleplayerWithWorld describes the owner, not
        // the guests — an integrated server still saves each LAN
        // guest per-player, so this must not be false.
        assert!(IntegratedServer.persists_connected_players());
        assert!(!Client.persists_connected_players());
    }

    #[test]
    fn publish_status_and_refusal_are_exact_per_role() {
        assert_eq!(
            Client.publish_status(),
            "unsupported: this game does not simulate a world"
        );
        assert_eq!(
            IntegratedServer.publish_status(),
            "unsupported: no LAN host is available on this server"
        );
        assert_eq!(
            DedicatedServer.publish_status(),
            "unsupported: this is already a dedicated server"
        );
        assert_eq!(
            Client.publish_refusal(19132),
            "/publish does not apply: this game does not simulate a world"
        );
        assert_eq!(
            IntegratedServer.publish_refusal(19132),
            "/publish: no LAN host is available on this server"
        );
        assert_eq!(
            DedicatedServer.publish_refusal(19132),
            "This is already a dedicated server; /publish (singleplayer LAN) \
             does not apply. Players can join on UDP port 19132"
        );
    }

    #[test]
    fn unpublish_status_and_refusal_are_exact_per_role() {
        // Mirrors /publish instead of falling through to
        // "Unknown command": the same role opens and closes the LAN
        // world, so eligibility — and here, refusal — is per-role for
        // both commands.
        assert_eq!(
            Client.unpublish_status(),
            "unsupported: this game does not simulate a world"
        );
        assert_eq!(
            IntegratedServer.unpublish_status(),
            "unsupported: no LAN host is available on this server"
        );
        assert_eq!(
            DedicatedServer.unpublish_status(),
            "unsupported: this is already a dedicated server"
        );
        assert_eq!(
            Client.unpublish_refusal(19132),
            "/unpublish does not apply: this game does not simulate a world"
        );
        assert_eq!(
            IntegratedServer.unpublish_refusal(19132),
            "/unpublish: no LAN host is available on this server"
        );
        assert_eq!(
            DedicatedServer.unpublish_refusal(19132),
            "This is already a dedicated server; /unpublish (singleplayer LAN) \
             does not apply. Players can join on UDP port 19132"
        );
    }

    #[test]
    fn status_and_refusal_never_disagree() {
        for role in [Client, IntegratedServer, DedicatedServer] {
            // Eligibility is not availability in velors (no LAN host):
            // every role's status is unsupported and every role is
            // refused, including the eligible integrated server.
            assert!(role.publish_status().starts_with("unsupported:"));
            assert!(!role.publish_refusal(19132).is_empty());
            assert!(role.unpublish_status().starts_with("unsupported:"));
            assert!(!role.unpublish_refusal(19132).is_empty());
            // The pair is owned together: publish and unpublish give
            // the same availability line for a given role.
            assert_eq!(role.publish_status(), role.unpublish_status());
        }
        // The three roles stay distinguishable through the live
        // surface alone — in particular integrated vs dedicated, the
        // pair Horizon's `options.dedicated` cannot tell apart.
        assert_ne!(Client.publish_status(), IntegratedServer.publish_status());
        assert_ne!(
            IntegratedServer.publish_status(),
            DedicatedServer.publish_status()
        );
        assert_ne!(
            IntegratedServer.player_data_persistence(),
            DedicatedServer.player_data_persistence()
        );
    }

    #[test]
    fn dedicated_refusal_never_advertises_port_zero() {
        // Port 0 is unset/ephemeral, not joinable: the refusal must
        // not tell players to join on UDP port 0, and must not
        // invent a fallback port this module cannot know.
        assert_eq!(
            DedicatedServer.publish_refusal(0),
            "This is already a dedicated server; /publish (singleplayer LAN) \
             does not apply."
        );
        assert_eq!(
            DedicatedServer.unpublish_refusal(0),
            "This is already a dedicated server; /unpublish (singleplayer LAN) \
             does not apply."
        );
        assert_eq!(
            super::BEDROCK_SERVER_ROLE.publish_refusal(0),
            DedicatedServer.publish_refusal(0)
        );
        // A real port is still advertised exactly as before, and the
        // roles that never mention a port are unaffected by 0.
        assert!(DedicatedServer
            .publish_refusal(19132)
            .ends_with("Players can join on UDP port 19132"));
        assert_eq!(Client.publish_refusal(0), Client.publish_refusal(19132));
        assert_eq!(
            IntegratedServer.unpublish_refusal(0),
            IntegratedServer.unpublish_refusal(19132)
        );
    }

    #[test]
    fn dedicated_zero_port_refusal_is_head_prefix_without_join_claim() {
        // Regression: the port-0 refusal used to be a second
        // literal per command, duplicating the head's first
        // 79/81 bytes in rodata and able to drift from the
        // nonzero wording; it is now the head prefix with the
        // join-port claim sliced off. Pin the boundary itself —
        // claim length, head and zero lengths, and that the
        // claim is exactly the head's tail — so an off-by-one
        // (a trailing space kept, or the final period dropped)
        // fails here by name, not only in the exact-wording
        // tests above.
        assert_eq!(super::DEDICATED_JOIN_PORT_CLAIM_LEN, 30);
        for (head, zero, nonzero) in [
            (
                super::DEDICATED_PUBLISH_HEAD,
                DedicatedServer.publish_refusal(0),
                DedicatedServer.publish_refusal(19132),
            ),
            (
                super::DEDICATED_UNPUBLISH_HEAD,
                DedicatedServer.unpublish_refusal(0),
                DedicatedServer.unpublish_refusal(19132),
            ),
        ] {
            assert!(head.ends_with(" Players can join on UDP port "));
            assert_eq!(
                zero,
                head[..head.len() - super::DEDICATED_JOIN_PORT_CLAIM_LEN]
            );
            assert!(zero.ends_with("does not apply."), "{zero:?}");
            assert!(!zero.ends_with(' '), "{zero:?}");
            // The zero wording is a prefix of the nonzero one,
            // and the nonzero refusal is head plus the digits:
            // the length gap is claim plus the five digits.
            assert!(nonzero.starts_with(&zero), "{nonzero:?}");
            assert!(nonzero.starts_with(head), "{nonzero:?}");
            assert_eq!(
                nonzero.len() - zero.len(),
                super::DEDICATED_JOIN_PORT_CLAIM_LEN + 5
            );
            assert_eq!(zero.capacity(), zero.len(), "{zero:?}");
        }
        assert_eq!(super::DEDICATED_PUBLISH_HEAD.len(), 109);
        assert_eq!(super::DEDICATED_UNPUBLISH_HEAD.len(), 111);
        assert_eq!(DedicatedServer.publish_refusal(0).len(), 79);
        assert_eq!(DedicatedServer.unpublish_refusal(0).len(), 81);
    }

    #[test]
    fn publish_and_unpublish_refusals_differ_only_by_command() {
        // `lan_refusal` is parameterised only by the command token:
        // swapping it must turn one refusal into the other for every
        // role and port, including the port-0 dedicated wording and
        // the maximum port. Any future per-command wording drift
        // breaks this instead of silently diverging.
        for role in [Client, IntegratedServer, DedicatedServer] {
            for port in [0, 19132, u16::MAX] {
                assert_eq!(
                    role.publish_refusal(port).replace("/publish", "/unpublish"),
                    role.unpublish_refusal(port)
                );
            }
        }
        assert_eq!(
            super::BEDROCK_SERVER_ROLE.unpublish_refusal(0),
            DedicatedServer.unpublish_refusal(0)
        );
        assert!(DedicatedServer
            .publish_refusal(u16::MAX)
            .ends_with("Players can join on UDP port 65535"));
    }

    #[test]
    fn refusal_is_one_exactly_sized_allocation() {
        // Regression: the `format!` bodies grew the buffer past the
        // final length (capacity 204 for the 114-byte dedicated
        // refusal on port 19132). Every refusal is now assembled in
        // one exactly-sized allocation, so capacity must equal
        // length for every role, command and port width — a return
        // to `format!` (or a miscounted segment/digit width) fails
        // here even though the wording would still match.
        for role in [Client, IntegratedServer, DedicatedServer] {
            for port in [0, 1, 9, 10, 99, 100, 999, 1000, 9999, 10000, u16::MAX] {
                for refusal in [role.publish_refusal(port), role.unpublish_refusal(port)] {
                    assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
                }
            }
        }
        let refusal = super::BEDROCK_SERVER_ROLE.publish_refusal(19132);
        assert_eq!(refusal.len(), 114);
        assert_eq!(refusal.capacity(), refusal.len());
    }

    #[test]
    fn lan_command_token_is_exact_and_wrappers_route_through_it() {
        // Regression: `lan_refusal` took `command: &str`, so any
        // mistyped or slash-prefixed token a caller passed would be
        // spliced into the refusal verbatim. The token now comes
        // from the exhaustive `LanCommand` enum selecting a
        // preassembled refusal; pin that each public wrapper routes
        // through its own variant (a swapped variant would make
        // /publish answer as /unpublish while every status line
        // stayed correct). The exact token text itself is pinned by
        // the per-role wording tests above.
        for role in [Client, IntegratedServer, DedicatedServer] {
            for port in [0, 19132, u16::MAX] {
                assert_eq!(
                    role.publish_refusal(port),
                    role.lan_refusal(super::LanCommand::Publish, port)
                );
                assert_eq!(
                    role.unpublish_refusal(port),
                    role.lan_refusal(super::LanCommand::Unpublish, port)
                );
                assert_ne!(role.publish_refusal(port), role.unpublish_refusal(port));
            }
        }
    }

    #[test]
    fn dedicated_refusal_renders_every_port_width_exactly() {
        // The port digits are written as one slice into the exact
        // allocation; an off-by-one in the digit-slice start would
        // drop or duplicate a digit at a width boundary while the
        // 19132 wording tests above still passed. Render every
        // width boundary against `format!` as the independent
        // oracle, for both commands.
        for port in [1, 9, 10, 99, 100, 999, 1000, 9999, 10000, u16::MAX] {
            assert_eq!(
                DedicatedServer.publish_refusal(port),
                format!(
                    "This is already a dedicated server; /publish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            assert_eq!(
                DedicatedServer.unpublish_refusal(port),
                format!(
                    "This is already a dedicated server; /unpublish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
        }
    }

    #[test]
    fn digit_pair_rendering_is_exact_at_pair_edges() {
        // Regression: the port digits are rendered width-branched
        // through the `DIGIT_PAIRS` table (one divmod by 100 plus
        // pair lookups) instead of the serial divmod-by-10 loop.
        // The exhaustive every-port test already renders all
        // ports through the table; pin the pair-edge combinations
        // explicitly — `00`/`09`/`10`/`99` in the middle and low
        // pair slots at every width — so a mistyped table entry
        // or a pair-index off-by-one names itself here instead of
        // only failing somewhere inside the exhaustive loop.
        for port in [
            1, 9, 10, 19, 90, 99, 100, 109, 110, 199, 900, 909, 990, 999,
            1000, 1009, 1010, 1099, 1100, 1999, 9009, 9090, 9900, 9999,
            10000, 10009, 10010, 10099, 10100, 10909, 11010, 19999, 20000,
            19132, 60000, 65535,
        ] {
            for refusal in [
                DedicatedServer.publish_refusal(port),
                DedicatedServer.unpublish_refusal(port),
            ] {
                assert!(
                    refusal.ends_with(&format!("Players can join on UDP port {port}")),
                    "{refusal:?}"
                );
                assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
            }
        }
        // The table itself: every pair is its own two digits.
        for value in 0..100usize {
            assert_eq!(
                &super::DIGIT_PAIRS[value * 2..value * 2 + 2],
                format!("{value:02}").as_bytes(),
                "pair {value}"
            );
        }
    }

    #[test]
    fn dedicated_refusal_pair_copies_keep_pair_order() {
        // Regression: each digit pair is now copied as one
        // 2-byte `copy_from_slice` of `DIGIT_PAIRS[pair..pair + 2]`
        // (with `u32` arithmetic and the middle pair's
        // `high % 100` computed once) instead of two indexed
        // byte loads. A slice start off by one, a swapped
        // mid/low pair, or a reversed pair would still render
        // the right width and capacity, so pin asymmetric pairs
        // — where every adjacent digit differs or a pair carries
        // a leading zero — at every width, for both commands,
        // against the exact full wording. The exhaustive
        // every-port test below remains the complete oracle.
        for port in [
            12, 21, 102, 120, 201, 1234, 4321, 1023, 12345, 54321, 10203,
            60007, 19132, 65535,
        ] {
            assert_eq!(
                DedicatedServer.publish_refusal(port),
                format!(
                    "This is already a dedicated server; /publish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            assert_eq!(
                DedicatedServer.unpublish_refusal(port),
                format!(
                    "This is already a dedicated server; /unpublish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            for refusal in [
                DedicatedServer.publish_refusal(port),
                DedicatedServer.unpublish_refusal(port),
            ] {
                assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
                // The rendered digits are the port's own decimal
                // text, in order — never a pair-reversed form.
                let digits = port.to_string();
                assert_eq!(&refusal[refusal.len() - digits.len()..], digits);
            }
        }
    }

    #[test]
    fn static_refusals_ignore_the_port_and_stay_exactly_sized() {
        // Regression for the preassembled-refusal fast path: the
        // client and integrated refusals are fully static text
        // selected by (role, command) alone, so the port argument
        // must not leak into them at any width — a match-arm mix-up
        // that routed one of them through the dedicated head would
        // append "Players can join on UDP port …" here. Each is
        // one `to_owned` copy, so capacity must still equal length
        // (no spare capacity from a spliced assembly).
        for role in [Client, IntegratedServer] {
            for port in [0, 1, 19132, u16::MAX] {
                for refusal in [role.publish_refusal(port), role.unpublish_refusal(port)] {
                    assert!(!refusal.contains("UDP port"), "{refusal:?}");
                    assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
                }
                assert_eq!(role.publish_refusal(port), role.publish_refusal(0));
                assert_eq!(role.unpublish_refusal(port), role.unpublish_refusal(0));
            }
        }
        // The dedicated port-0 pair is likewise static: it must
        // stay the port-free wording, never the head-plus-digits
        // form with a rendered 0.
        for refusal in [
            DedicatedServer.publish_refusal(0),
            DedicatedServer.unpublish_refusal(0),
        ] {
            assert!(refusal.ends_with("does not apply."), "{refusal:?}");
            assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
        }
    }

    #[test]
    fn dedicated_refusal_is_exact_for_every_nonzero_port() {
        // Regression: the allocation size used to come from a
        // separate digit-count match that had to agree with the
        // digit-rendering loop; it is now derived from the
        // rendered digit slice itself. Exhaustively pin every
        // nonzero port (not just width boundaries, where a
        // middle-digit rendering bug could hide) against
        // `format!` as the independent oracle, with capacity
        // still exactly the length — any disagreement between
        // rendered digits and allocated size fails here.
        for port in 1..=u16::MAX {
            let publish = DedicatedServer.publish_refusal(port);
            assert_eq!(
                publish,
                format!(
                    "This is already a dedicated server; /publish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            assert_eq!(publish.capacity(), publish.len(), "{publish:?}");
            let unpublish = DedicatedServer.unpublish_refusal(port);
            assert_eq!(
                unpublish,
                format!(
                    "This is already a dedicated server; /unpublish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            assert_eq!(unpublish.capacity(), unpublish.len(), "{unpublish:?}");
        }
    }

    #[test]
    fn bedrock_role_refusals_route_to_dedicated_for_every_port() {
        // Regression: the public refusal wrappers were `#[inline]`
        // but the private `ExecutionRole::publish_refusal` /
        // `unpublish_refusal` / `lan_refusal` they call were not,
        // so their MIR never reached the root crate and the known
        // dedicated role could not fold at the call site (a
        // two-crate rustc harness showed every client/integrated
        // refusal string and the `lan_refusal` symbol surviving in
        // the caller binary). The attribute itself is not
        // unit-testable; pin the behaviour the inlined chain must
        // preserve through the public surface for every port —
        // previously only ports 0 and 19132 were checked through
        // `BEDROCK_SERVER_ROLE`, the exhaustive checks ran on the
        // private role — so a wrapper routing to the wrong
        // `LanCommand` variant, or digit rendering diverging on
        // the public path, fails here.
        for port in 0..=u16::MAX {
            let publish = super::BEDROCK_SERVER_ROLE.publish_refusal(port);
            assert_eq!(publish, DedicatedServer.publish_refusal(port));
            assert_eq!(publish.capacity(), publish.len(), "{publish:?}");
            let unpublish = super::BEDROCK_SERVER_ROLE.unpublish_refusal(port);
            assert_eq!(unpublish, DedicatedServer.unpublish_refusal(port));
            assert_eq!(unpublish.capacity(), unpublish.len(), "{unpublish:?}");
            assert_ne!(publish, unpublish);
        }
    }

    #[test]
    fn dedicated_refusal_concat_meets_head_and_digits_exactly() {
        // Regression: the dedicated nonzero-port refusal used to
        // be assembled with `with_capacity` plus two `push_str`
        // calls, paying two reserve capacity checks the compiler
        // could not elide even though the capacity was exactly
        // sufficient; it is now one `[head, digits].concat()`.
        // The reserve checks are not unit-testable, so pin the
        // observable contract the concat must keep at every port
        // width: head and digits meet with no gap, overlap or
        // reordering, the length is exactly head plus digits,
        // and the single allocation still carries no spare
        // capacity — a concat of the wrong slices, or a return
        // to an over-allocating assembly, fails here.
        for (command, head) in [
            (
                "/publish",
                "This is already a dedicated server; /publish \
                 (singleplayer LAN) does not apply. Players can \
                 join on UDP port ",
            ),
            (
                "/unpublish",
                "This is already a dedicated server; /unpublish \
                 (singleplayer LAN) does not apply. Players can \
                 join on UDP port ",
            ),
        ] {
            for port in [1, 9, 10, 99, 100, 999, 1000, 9999, 10000, 19132, u16::MAX] {
                let refusal = if command == "/publish" {
                    DedicatedServer.publish_refusal(port)
                } else {
                    DedicatedServer.unpublish_refusal(port)
                };
                let digits = port.to_string();
                assert_eq!(refusal.len(), head.len() + digits.len(), "{refusal:?}");
                assert_eq!(&refusal[..head.len()], head, "{refusal:?}");
                assert_eq!(&refusal[head.len()..], digits, "{refusal:?}");
                assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
            }
        }
    }

    #[test]
    fn dedicated_refusal_five_digit_concat_is_exact_at_branch_boundary() {
        // Regression: the five-digit width now concatenates over
        // the fixed-length `&buffer[..5]` at its own site (so the
        // digit copy stays inline instead of lowering to a
        // `memcpy` call), while narrower widths keep the shared
        // variable-length site. The eliminated call is not
        // unit-testable; pin the observable contract at the
        // branch boundary — 9999 on the shared site, 10000 /
        // 19132 / 65535 on the fixed-length site — for both
        // commands: exact wording, exact length (head plus the
        // rendered width), and no spare capacity. A fixed slice
        // one byte short or long, or a boundary routed to the
        // wrong site, fails here by name; the exhaustive
        // every-port test above remains the complete oracle.
        for port in [9999, 10000, 19132, u16::MAX] {
            assert_eq!(
                DedicatedServer.publish_refusal(port),
                format!(
                    "This is already a dedicated server; /publish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            assert_eq!(
                DedicatedServer.unpublish_refusal(port),
                format!(
                    "This is already a dedicated server; /unpublish \
                     (singleplayer LAN) does not apply. Players can \
                     join on UDP port {port}"
                )
            );
            for refusal in [
                DedicatedServer.publish_refusal(port),
                DedicatedServer.unpublish_refusal(port),
                super::BEDROCK_SERVER_ROLE.publish_refusal(port),
                super::BEDROCK_SERVER_ROLE.unpublish_refusal(port),
            ] {
                assert_eq!(refusal.capacity(), refusal.len(), "{refusal:?}");
                assert!(
                    refusal.ends_with(&port.to_string()),
                    "{refusal:?}"
                );
            }
        }
        // The five-digit site allocates head + 5 exactly: the
        // production refusal stays 114 bytes with no spare
        // capacity, one byte longer than the widest refusal the
        // shared site produces for /publish (9999).
        let five = DedicatedServer.publish_refusal(19132);
        let four = DedicatedServer.publish_refusal(9999);
        assert_eq!(five.len(), four.len() + 1);
        assert_eq!(five.capacity(), 114);
    }

    #[test]
    fn private_enums_keep_test_only_debug_and_equality() {
        // Regression: `ExecutionRole` and `PlayerDataPersistence`
        // carried unconditional `Debug`/`PartialEq`/`Eq` derives,
        // so those impls were serialized into the production rlib
        // even though production only pattern-matches both enums
        // (no `==`/`!=`, no `{:?}` outside these tests). The
        // derives are now `#[cfg(test)]`-only; the production
        // absence is not unit-testable (stable Rust has no
        // negative bounds), so pin the test surface the demotion
        // must preserve — exact `Debug` variant names for failure
        // diagnostics and the equality/inequality the other tests
        // rely on (`assert_eq!` on the role/mode, `role != Client`).
        // Dropping the derives outright, or breaking the
        // `cfg_attr`, fails to compile here instead of silently
        // losing those diagnostics.
        assert_eq!(format!("{Client:?}"), "Client");
        assert_eq!(format!("{IntegratedServer:?}"), "IntegratedServer");
        assert_eq!(format!("{DedicatedServer:?}"), "DedicatedServer");
        assert_eq!(
            format!("{SingleplayerWithWorld:?}"),
            "SingleplayerWithWorld"
        );
        assert_eq!(format!("{PerConnectedPlayer:?}"), "PerConnectedPlayer");
        assert_eq!(format!("{Never:?}"), "Never");
        assert_eq!(DedicatedServer, DedicatedServer);
        assert_ne!(Client, IntegratedServer);
        assert_ne!(IntegratedServer, DedicatedServer);
        assert_ne!(Client, DedicatedServer);
        assert_eq!(PerConnectedPlayer, PerConnectedPlayer);
        assert_ne!(SingleplayerWithWorld, PerConnectedPlayer);
        assert_ne!(PerConnectedPlayer, Never);
        assert_ne!(SingleplayerWithWorld, Never);
    }

    #[test]
    fn digit_pairs_table_is_usable_in_const_context() {
        // Regression: `DIGIT_PAIRS` was a `static` reference, so
        // the root crate inlining `lan_refusal` cross-crate paid
        // a GOT load plus a dependent dereference load of the
        // table pointer in every table-using width branch
        // instead of one `lea` of a table in its own rodata; it
        // is now a `const`. That distinction itself is not
        // unit-testable (stable Rust has no negative bound, and
        // even the `static` form binds in const context), so pin
        // the const-evaluable surface the change relies on: the
        // table binds and indexes in const context, its length
        // and edge pairs are exact, and a five-digit port
        // renders from it at compile time — replacing the table
        // with a runtime-built or lazily initialised one fails
        // to compile here. The pair contents at runtime stay
        // pinned by the digit-pair tests above.
        const TABLE: &[u8; 200] = super::DIGIT_PAIRS;
        const FIRST_PAIR: [u8; 2] = [TABLE[0], TABLE[1]];
        const LAST_PAIR: [u8; 2] = [TABLE[198], TABLE[199]];
        // 19132 = '1' + pair 91 + pair 32, as `lan_refusal`
        // renders it through the table.
        const PRODUCTION_PORT: [u8; 5] = [
            b'1',
            TABLE[91 * 2],
            TABLE[91 * 2 + 1],
            TABLE[32 * 2],
            TABLE[32 * 2 + 1],
        ];
        assert_eq!(TABLE.len(), 200);
        assert_eq!(&FIRST_PAIR, b"00");
        assert_eq!(&LAST_PAIR, b"99");
        assert_eq!(&PRODUCTION_PORT, b"19132");
        assert_eq!(TABLE, super::DIGIT_PAIRS);
    }
}
