//! Command system logic layer, ported from server.py: COMMAND_DEFS /
//! COMMAND_ENUMS / COMMAND_STATUS (9309-9772) and command execution
//! (15001-18413, 87 commands) including tokenizer and selectors.
//!
//! No network code. The server implements [`CommandContext`] (a
//! snapshot of its state plus the [`World`] block accessors), calls
//! [`execute_command`], sends `result.messages` as CommandOutput and
//! applies `result.effects` (teleports, packets, persistence...).
//! World-editing commands (setblock/fill/clone) mutate through the
//! [`World`] trait directly and report a `BlocksChanged` effect so
//! the server can broadcast UpdateBlock / resend chunks.
//!
//! Implementation status: 44 full, 68 partial, 5 unsupported
//! (honest errors, like Python). BH-lane18 added 6 Bedrock
//! commands (clearspawnpoint, daylock, titleraw, testfor,
//! testforblock, replaceitem) on top of the 87 Java/Paper-shaped
//! defs; the BH171 lane added the remaining Bedrock set
//! (tickingarea, structure, camera, camerashake, fog, hud,
//! inputpermission, dialogue, event, playanimation, mobevent,
//! setmaxplayers, allowlist, permission, changesetting,
//! scriptevent, ability, testforblocks, music, toggledownfall).
//! Of those, tickingarea/structure/allowlist/permission/
//! testforblocks/music/toggledownfall run live on existing
//! `Effect` channels. BH wave2 moved the packet-only ones
//! (camera/camerashake/fog/hud/inputpermission/dialogue/event/
//! playanimation/scriptevent/ability/changesetting/setmaxplayers)
//! from unsupported to honest partial; supervisor wave3 then
//! closed the same residual in `mobevent` set, making it the
//! 13th stored-not-applied row below (the wandering-trader
//! toggle has since been wired into its spawner and reports
//! success; patrol/dragon toggles remain stored-not-applied): Bedrock syntax and
//! targets are validated and the resulting state is stored
//! under `velors:commands` (fog stack,
//! hud/inputpermission/ability/mobevent state with real query
//! answers, camera/shake/dialogue/animation/event/script
//! records, allow-cheats/max-players settings), and every reply
//! says plainly that it is stored and not applied yet. Mutations
//! return `success: false` (message flag false too) while still
//! carrying the `Effect::DataStorage` that persists the state —
//! the server applies effects unconditionally, so the state is
//! wire-ready without faking client-visible success in
//! CommandOutput, command blocks, `execute` chaining, or plugin
//! events. Read-only queries (`inputpermission query`, `ability`
//! with no value, `mobevent` with no value) keep
//! `success: true`: they truthfully report the stored value
//! and say it is not applied. Adding an `Effect` variant for
//! them would break the server's exhaustive match. Integrator
//! note: `PACKET_ONLY_COMMANDS` is the machine-readable wiring
//! table (13 rows: command, storage-key shape, missing
//! packet/setter/consumer); to finish these, consume those
//! stored keys and emit the real packets/setters (Camera,
//! CameraShake, PlayerFog, SetHud, input permissions,
//! NpcDialogue, entity events into mob AI, AnimateEntity,
//! scriptevent dispatch, UpdateAbilities, max-players/
//! allow-cheats setters) or, for `mobevent`, make the mob
//! spawner read the stored `mobevent:*` toggles; until then
//! the client sees no change from these commands.
//!
//! Capture gate (docs/COMMAND_PACKET_EFFECTS_SPEC.md): the
//! spec's packet shapes are verified only against vendored
//! gophertunnel p766 source — that is not BDS capture
//! evidence, and every one of the 12 rows still has
//! capture-needed fields/semantics (per-row `blocker` in
//! `PACKET_ONLY_COMMANDS`). No row is wired from shape
//! alone: do not guess stop values, HUD show/element ids,
//! fog stack order/defaults, input-lock position/bit 0,
//! camera presets/target_block, dialogue scene content,
//! animation defaults/version, ability layer type, or
//! setting persistence/clamps. What this file can do
//! without that evidence, it now does: the stored values are
//! lossless last-action records (camera clear vs
//! remove_target, camerashake stop with its previous shake,
//! hud reset, resolved camera target entity ids / target
//! block coordinates, structured playanimation fields, fog
//! pairs kept in push order), so an integrator never has to
//! reconstruct a collapsed action from a deleted key. That
//! is still not wiring: no packet is sent and success stays
//! false. Wiring a row also needs a
//! typed `Effect` variant plus the server's exhaustive
//! match arm and (except `ability`, whose UpdateAbilities
//! encoder exists) a packets.rs encoder, then phone
//! verification — adding the variant in this file alone
//! would break the server match, so it is integrator work,
//! not a commands.rs-only change.
//!
//! Velors wiring: `velors-command` is called directly — Bedrock
//! selectors parse through `velors_command::selector::from_bedrock`
//! into `velors_command::args::Selector` and
//! `selector_filter` enforces that upstream record (names/tags/
//! types/gamemodes/teams/distance/level/rotations/scores/volume/
//! advancements, every repeated arg intersected; nbt=/predicate=
//! fail closed for lack of snapshot data, Bedrock family=/
//! hasitem= enforced beside it), range specs parse through its
//! `read_int_bounds` / `read_double_bounds` / `read_float_bounds`
//! (rotations), ids normalise through
//! its `normalize`, coordinates resolve through its `Coord` /
//! `Coordinates::Local`, and
//! block tokens parse through its `block::parse` against a
//! `Registries` built from the real Bedrock block registry
//! (`parse_block_arg`; Bedrock's separate `[states]` token through
//! `block::parse_property_list`), and item tokens shape its
//! `ItemInput` record. The remaining upstream Brigadier parsers
//! need Java selector syntax, so that token conversion stays here;
//! no mirrored record types or mirrored selector checks remain.
//! `velors-core` is likewise called directly for game modes;
//! dimension id/name/text mapping is single-sourced in
//! `velors_adapter` (`parse_bedrock_dimension` /
//! `bedrock_dimension_name_or_overworld` /
//! `bedrock_dimension_id`), no local copies here.
//! Java-only commands stay executable (console/Paper parity) but are not advertised to the Bedrock client
//! (`JAVA_ONLY_COMMANDS`, BH172).

use crate::velors_adapter::{
    bedrock_dimension_name_or_overworld, parse_bedrock_dimension,
};
use crate::inventory::{self, Inventory, SlotRef};
use crate::packets::{
    self, AvailableCommandsDef, BlockPos, CommandDef, CommandParam, CommandParamKind,
    GameRuleValue, ItemStack, Vec3,
};
use crate::registry::{registry, StateValue};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Static command definitions (generated verbatim from server.py)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// Raw ARG_* type value (see packets::ARG_*).
    Type(u32),
    Enum(&'static str),
    SoftEnum(&'static str),
    /// Integer with a unit suffix (e.g. `/xp <amount>L`),
    /// interned into the AvailableCommands suffix table by
    /// the packets writer (`CommandParamKind::Suffixed`).
    Suffixed(&'static str),
}

/// (name, description, permission, aliases, overloads);
/// overload = [(param_name, kind, optional)]. Permission 0 = everyone,
/// 1 = operator.
pub type StaticCommandDef = (
    &'static str,
    &'static str,
    u8,
    &'static [&'static str],
    &'static [&'static [(&'static str, ParamKind, bool)]],
);

// ---- generated verbatim from server.py COMMAND_DEFS (87) + 6 Bedrock (BH-lane18) ----
pub static COMMAND_DEFS: &[StaticCommandDef] = &[
    ("gamemode", "Sets a player's game mode", 1, &["gm"], &[&[("gameMode", ParamKind::Enum("GameMode"), false), ("player", ParamKind::Type(8), true)]]),
    ("give", "Gives an item to a player", 1, &[], &[&[("player", ParamKind::Type(8), false), ("itemName", ParamKind::SoftEnum("Item"), false), ("amount", ParamKind::Type(1), true), ("data", ParamKind::Type(1), true), ("components", ParamKind::Type(56), true)]]),
    ("tp", "Teleports entities", 1, &["teleport"], &[&[("victim", ParamKind::Type(8), false), ("destination", ParamKind::Type(8), false)], &[("destination", ParamKind::Type(65), false)], &[("victim", ParamKind::Type(8), false), ("destination", ParamKind::Type(65), false)]]),
    ("time", "Changes or queries the world's game time", 1, &[], &[&[("action", ParamKind::Enum("TimeAction"), false), ("amount", ParamKind::Type(1), false)], &[("action", ParamKind::Enum("TimeSet"), false), ("time", ParamKind::Enum("TimeSpec"), false)], &[("action", ParamKind::Enum("TimeQuery"), false), ("query", ParamKind::Enum("TimeQueryType"), false)]]),
    ("weather", "Sets the weather", 1, &[], &[&[("weather", ParamKind::Enum("Weather"), false), ("duration", ParamKind::Type(1), true)]]),
    ("kill", "Kills entities", 1, &[], &[&[("target", ParamKind::Type(8), true)]]),
    ("clear", "Clears items from player inventory", 1, &[], &[&[("player", ParamKind::Type(8), true), ("itemName", ParamKind::SoftEnum("Item"), true), ("data", ParamKind::Type(1), true), ("maxCount", ParamKind::Type(1), true)]]),
    ("say", "Sends a message in the chat to other players", 1, &[], &[&[("message", ParamKind::Type(68), false)]]),
    ("me", "Displays a message about yourself", 0, &[], &[&[("action", ParamKind::Type(68), false)]]),
    ("help", "Provides help/list of commands", 0, &["?"], &[&[("page", ParamKind::Type(1), true)], &[("command", ParamKind::Type(56), true)]]),
    ("spawnpoint", "Sets the spawn point for a player", 1, &[], &[&[("player", ParamKind::Type(8), true), ("spawnPos", ParamKind::Type(64), true)]]),
    ("setworldspawn", "Sets the world spawn", 1, &[], &[&[("spawnPos", ParamKind::Type(64), true)]]),
    ("difficulty", "Sets the difficulty level", 1, &[], &[&[("difficulty", ParamKind::Enum("Difficulty"), false)]]),
    ("gamerule", "Sets or queries a game rule value", 1, &[], &[&[("rule", ParamKind::Enum("GameRule"), false), ("value", ParamKind::Type(56), true)]]),
    ("list", "Lists players on the server", 0, &[], &[&[]]),
    ("advancement", "Grants, revokes or checks advancements", 1, &[], &[&[("action", ParamKind::Enum("AdvancementAction"), false), ("player", ParamKind::Type(8), false), ("advancement", ParamKind::Type(56), true)]]),
    ("attribute", "Queries or modifies entity attributes", 1, &[], &[&[("target", ParamKind::Type(8), false), ("attribute", ParamKind::Enum("Attribute"), false), ("action", ParamKind::Enum("AttributeAction"), true), ("value", ParamKind::Type(3), true)]]),
    ("ban", "Bans a player", 1, &[], &[&[("player", ParamKind::SoftEnum("Player"), false), ("reason", ParamKind::Type(68), true)]]),
    ("ban-ip", "Bans an IP address", 1, &[], &[&[("address", ParamKind::Type(56), false), ("reason", ParamKind::Type(68), true)]]),
    ("banlist", "Displays the ban list", 1, &[], &[&[("type", ParamKind::Enum("BanlistType"), true)]]),
    ("bossbar", "Creates and modifies boss bars", 1, &[], &[&[("action", ParamKind::Enum("BossbarAction"), false), ("id", ParamKind::Type(56), true), ("value", ParamKind::Type(68), true)]]),
    ("clone", "Copies blocks from one place to another", 1, &[], &[&[("begin", ParamKind::Type(64), false), ("end", ParamKind::Type(64), false), ("destination", ParamKind::Type(64), false), ("mode", ParamKind::Enum("CloneMode"), true)]]),
    // Bedrock /damage <target> <amount:int> [cause:DamageCause]
    // and /damage <target> <amount:int> <cause> entity <damager>
    // (Microsoft Learn "damage Command"; amount is int, not the
    // Java float, and cause is the DamageCause enum below, not
    // a free-form damageType string).
    ("damage", "Applies damage to entities", 1, &[], &[&[("target", ParamKind::Type(8), false), ("amount", ParamKind::Type(1), false), ("cause", ParamKind::Enum("DamageCause"), true)], &[("target", ParamKind::Type(8), false), ("amount", ParamKind::Type(1), false), ("cause", ParamKind::Enum("DamageCause"), false), ("origin", ParamKind::Enum("DamageOrigin"), false), ("damager", ParamKind::Type(8), false)]]),
    ("data", "Gets, merges, modifies or removes entity/block data", 1, &[], &[&[("action", ParamKind::Enum("DataAction"), false), ("target", ParamKind::Enum("DataTarget"), false), ("path", ParamKind::Type(68), true)]]),
    ("datapack", "Controls loaded data packs", 1, &[], &[&[("action", ParamKind::Enum("DatapackAction"), false), ("name", ParamKind::Type(56), true)]]),
    ("debug", "Starts or stops a debug profiling session", 1, &[], &[&[("action", ParamKind::Enum("DebugAction"), false)]]),
    ("defaultgamemode", "Sets the default game mode", 1, &[], &[&[("gameMode", ParamKind::Enum("GameMode"), false)]]),
    ("deop", "Revokes operator status", 1, &[], &[&[("player", ParamKind::SoftEnum("Player"), false)]]),
    // Bedrock /effect <player:target> <effect:enum>
    // [seconds:int] [amplifier:int] [hideParticles:Boolean]
    // and /effect <player:target> clear [effect:enum] are
    // the advertised overloads (Microsoft Learn "effect
    // Command"; param types 8=target, 1=int per vendored
    // gophertunnel v1.43.0 p766, as for /xp above). The
    // Java give|clear-first form cmd_effect also accepts
    // stays third, as a validated extension; advertising
    // it first (the old single overload) made the Bedrock
    // client offer/validate a shape vanilla does not have.
    ("effect", "Adds or removes status effects", 1, &[], &[&[("player", ParamKind::Type(8), false), ("effect", ParamKind::Enum("Effect"), false), ("seconds", ParamKind::Type(1), true), ("amplifier", ParamKind::Type(1), true), ("hideParticles", ParamKind::Enum("Boolean"), true)], &[("player", ParamKind::Type(8), false), ("mode", ParamKind::Enum("EffectClear"), false), ("effect", ParamKind::Enum("Effect"), true)], &[("action", ParamKind::Enum("EffectAction"), false), ("player", ParamKind::Type(8), false), ("effect", ParamKind::Enum("Effect"), true), ("seconds", ParamKind::Type(1), true), ("amplifier", ParamKind::Type(1), true), ("hideParticles", ParamKind::Enum("Boolean"), true)]]),
    ("enchant", "Enchants a player's held item", 1, &[], &[&[("player", ParamKind::Type(8), false), ("enchantment", ParamKind::Enum("Enchantment"), false), ("level", ParamKind::Type(1), true)]]),
    ("execute", "Executes a command in a modified context", 1, &[], &[&[("command", ParamKind::Type(68), false)]]),
    ("dimension", "Travels to another dimension", 1, &[], &[&[("dimension", ParamKind::Enum("Dimension"), false), ("player", ParamKind::Type(8), true)]]),
    ("fill", "Fills a region with a block", 1, &[], &[&[("from", ParamKind::Type(64), false), ("to", ParamKind::Type(64), false), ("block", ParamKind::SoftEnum("Block"), false), ("mode", ParamKind::Enum("FillMode"), true)]]),
    ("fillbiome", "Fills a region with a biome", 1, &[], &[&[("from", ParamKind::Type(64), false), ("to", ParamKind::Type(64), false), ("biome", ParamKind::SoftEnum("Biome"), false)]]),
    ("forceload", "Forces chunks to stay loaded", 1, &[], &[&[("action", ParamKind::Enum("ForceloadAction"), false), ("from", ParamKind::Type(64), true), ("to", ParamKind::Type(64), true)]]),
    ("function", "Runs a datapack function", 1, &[], &[&[("name", ParamKind::Type(56), false)]]),
    ("item", "Manipulates items in inventories", 1, &[], &[&[("action", ParamKind::Enum("ItemAction"), false), ("target", ParamKind::Type(8), false), ("slot", ParamKind::Type(56), false), ("item", ParamKind::SoftEnum("Item"), true), ("count", ParamKind::Type(1), true)]]),
    ("jfr", "Starts or stops Java Flight Recorder profiling", 1, &[], &[&[("action", ParamKind::Enum("DebugAction"), false)]]),
    ("kick", "Kicks a player from the server", 1, &[], &[&[("player", ParamKind::Type(8), false), ("reason", ParamKind::Type(68), true)]]),
    ("locate", "Locates the nearest structure or biome", 1, &[], &[&[("type", ParamKind::Enum("LocateType"), false), ("name", ParamKind::Type(56), false)]]),
    ("loot", "Drops items from a loot table", 1, &[], &[&[("action", ParamKind::Enum("LootAction"), false), ("target", ParamKind::Type(8), true), ("table", ParamKind::Type(56), true)]]),
    ("msg", "Sends a private message to a player", 0, &["tell", "w"], &[&[("player", ParamKind::Type(8), false), ("message", ParamKind::Type(68), false)]]),
    ("op", "Grants operator status", 1, &[], &[&[("player", ParamKind::SoftEnum("Player"), false)]]),
    ("pardon", "Removes a player from the ban list", 1, &[], &[&[("player", ParamKind::SoftEnum("Player"), false)]]),
    ("pardon-ip", "Removes an IP from the ban list", 1, &[], &[&[("address", ParamKind::Type(56), false)]]),
    // Bedrock /particle <particle> <position> [variable...]
    // (docs/audit-freeze/plan-particles2.md: the Molang
    // variable tail replaces Java's count; position is
    // required). Position type 65 = packets::ARG_POSITION.
    // The Molang tail is NOT advertised: no Molang param
    // kind is verified in the packets writer, so guessing
    // one would risk a broken AvailableCommands entry;
    // cmd_particle errors honestly on a variable tail
    // instead of misparsing it as a count. The legacy
    // no-position / count forms stay handler-only
    // validated extensions, never advertised.
    ("particle", "Creates particles", 1, &[], &[&[("particle", ParamKind::SoftEnum("Particle"), false), ("position", ParamKind::Type(65), false)]]),
    ("perf", "Captures performance metrics", 1, &[], &[&[("action", ParamKind::Enum("DebugAction"), false)]]),
    ("place", "Places a structure or feature", 1, &[], &[&[("type", ParamKind::Enum("PlaceType"), false), ("name", ParamKind::Type(56), false), ("pos", ParamKind::Type(64), true)]]),
    // Bedrock /playsound <sound> [player] [position]
    // [volume] [pitch] [minimumVolume] is the advertised
    // overload (Microsoft Learn "playsound Command";
    // param types 8=target, 65=position, 3=float per
    // vendored gophertunnel p766, as for /xp above).
    // Bedrock has no Java <source> argument: advertising
    // it second made the client offer/validate a shape
    // vanilla does not have and hid minimumVolume.
    // cmd_playsound still accepts a typed Java source as
    // a handler-only validated extension, disclosed as
    // not applied; minimumVolume likewise stays
    // disclosed (no channel in Effect::PlaySound).
    ("playsound", "Plays a sound", 1, &[], &[&[("sound", ParamKind::SoftEnum("Sound"), false), ("player", ParamKind::Type(8), true), ("position", ParamKind::Type(65), true), ("volume", ParamKind::Type(3), true), ("pitch", ParamKind::Type(3), true), ("minimumVolume", ParamKind::Type(3), true)]]),
    ("publish", "Opens a singleplayer world to LAN", 1, &[], &[&[]]),
    ("unpublish", "Closes a singleplayer world opened to LAN", 1, &[], &[&[]]),
    ("random", "Rolls a random number", 0, &[], &[&[("action", ParamKind::Enum("RandomAction"), false), ("range", ParamKind::Type(56), true)]]),
    ("recipe", "Gives or takes crafting recipes", 1, &[], &[&[("action", ParamKind::Enum("RecipeAction"), false), ("player", ParamKind::Type(8), false), ("recipe", ParamKind::Type(56), false)]]),
    ("reload", "Reloads server configuration and plugins", 1, &["rl"], &[&[]]),
    ("return", "Returns a value from a function", 1, &[], &[&[("value", ParamKind::Type(1), true)]]),
    ("ride", "Makes entities ride other entities", 1, &[], &[&[("target", ParamKind::Type(8), false), ("action", ParamKind::Enum("RideAction"), false), ("vehicle", ParamKind::Type(8), true)]]),
    ("rotate", "Rotates an entity", 1, &[], &[&[("target", ParamKind::Type(8), false), ("yaw", ParamKind::Type(56), false), ("pitch", ParamKind::Type(56), false)], &[("target", ParamKind::Type(8), false), ("facing", ParamKind::Type(56), false), ("destination", ParamKind::Type(68), false)]]),
    ("save-all", "Saves the world to disk", 1, &[], &[&[("flush", ParamKind::Enum("SaveFlush"), true)]]),
    ("save-off", "Disables automatic world saving", 1, &[], &[&[]]),
    ("save-on", "Enables automatic world saving", 1, &[], &[&[]]),
    ("schedule", "Schedules a function to run later", 1, &[], &[&[("action", ParamKind::Enum("ScheduleAction"), false), ("function", ParamKind::Type(56), true), ("time", ParamKind::Type(56), true)]]),
    ("scoreboard", "Manages scoreboard objectives and scores", 1, &[], &[&[("section", ParamKind::Enum("ScoreboardSection"), false), ("args", ParamKind::Type(68), true)]]),
    ("seed", "Displays the world seed", 1, &[], &[&[]]),
    ("setblock", "Changes a block to another block", 1, &[], &[&[("pos", ParamKind::Type(64), false), ("block", ParamKind::SoftEnum("Block"), false), ("mode", ParamKind::Enum("SetblockMode"), true)]]),
    ("setidletimeout", "Sets the idle kick timeout in minutes", 1, &[], &[&[("minutes", ParamKind::Type(1), false)]]),
    ("spectate", "Makes a spectator watch an entity", 1, &[], &[&[("target", ParamKind::Type(8), true)]]),
    ("spreadplayers", "Teleports entities to random locations", 1, &[], &[&[("center", ParamKind::Type(65), false), ("spreadDistance", ParamKind::Type(3), false), ("maxRange", ParamKind::Type(3), false), ("respectTeams", ParamKind::Enum("Boolean"), false), ("targets", ParamKind::Type(8), false)]]),
    ("stop", "Stops the server", 1, &[], &[&[]]),
    // Bedrock /stopsound <player> [sound] is the
    // advertised overload (Microsoft Learn "stopsound
    // Command": player target required, sound id
    // optional; no Java <source> argument). A typed
    // Java source stays a handler-only honest error in
    // cmd_stopsound, never advertised.
    ("stopwatch", "Manages stopwatches", 1, &[], &[&[("action", ParamKind::Type(56), false), ("id", ParamKind::Type(56), false), ("scale", ParamKind::Type(56), true)]]),
    ("stopsound", "Stops a sound", 1, &[], &[&[("player", ParamKind::Type(8), false), ("sound", ParamKind::SoftEnum("Sound"), true)]]),
    ("summon", "Summons an entity", 1, &[], &[&[("entity", ParamKind::SoftEnum("Entity"), false), ("spawnPos", ParamKind::Type(65), true), ("spawnEvent", ParamKind::Type(56), true), ("nameTag", ParamKind::Type(56), true)], &[("entity", ParamKind::SoftEnum("Entity"), false), ("nameTag", ParamKind::Type(56), false), ("spawnPos", ParamKind::Type(65), true)]]),
    ("swing", "Makes entities swing an arm", 1, &[], &[&[("targets", ParamKind::Type(8), true), ("hand", ParamKind::Type(56), true)]]),
    ("tag", "Controls entity tags", 1, &[], &[&[("target", ParamKind::Type(8), false), ("action", ParamKind::Enum("TagAction"), false), ("name", ParamKind::Type(56), true)]]),
    ("team", "Manages teams", 1, &[], &[&[("action", ParamKind::Enum("TeamAction"), false), ("team", ParamKind::Type(56), true), ("args", ParamKind::Type(68), true)]]),
    ("teammsg", "Sends a message to your team", 0, &["tm"], &[&[("message", ParamKind::Type(68), false)]]),
    ("tellraw", "Sends a JSON text message to players", 1, &[], &[&[("player", ParamKind::Type(8), false), ("message", ParamKind::Type(68), false)]]),
    ("tick", "Controls the tick rate", 1, &[], &[&[("action", ParamKind::Enum("TickAction"), false), ("value", ParamKind::Type(56), true)]]),
    // Bedrock /title <player> clear|reset,
    // /title <player> title|subtitle|actionbar
    // <titleText: message>, and /title <player> times
    // <fadeIn: int> <stay: int> <fadeOut: int> are the
    // advertised overloads (Microsoft Learn "title
    // Command"; param types 8=target, 1=int per vendored
    // gophertunnel v1.43.0 p766, as for /xp above, and
    // 68=message as already used for /say). The old single
    // overload offered optional text after clear/reset/
    // times and no int times at all, a shape vanilla does
    // not have; cmd_title already implements all three
    // forms. TitleAction stays for /titleraw only.
    ("title", "Manages screen titles", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("TitleClearReset"), false)], &[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("TitleSet"), false), ("titleText", ParamKind::Type(68), false)], &[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("TitleTimes"), false), ("fadeIn", ParamKind::Type(1), false), ("stay", ParamKind::Type(1), false), ("fadeOut", ParamKind::Type(1), false)]]),
    ("transfer", "Transfers a player to another server", 1, &[], &[&[("address", ParamKind::Type(56), false), ("port", ParamKind::Type(1), true), ("player", ParamKind::Type(8), true)]]),
    ("trigger", "Sets a trigger scoreboard objective", 0, &[], &[&[("objective", ParamKind::Type(56), false), ("action", ParamKind::Enum("TriggerAction"), true), ("value", ParamKind::Type(1), true)]]),
    ("whitelist", "Manages the server whitelist", 1, &[], &[&[("action", ParamKind::Enum("WhitelistAction"), false), ("player", ParamKind::SoftEnum("Player"), true)]]),
    ("worldborder", "Manages the world border", 1, &[], &[&[("action", ParamKind::Enum("WorldborderAction"), false), ("value", ParamKind::Type(68), true)]]),
    // Bedrock /xp <amount:int> [player:target] and
    // /xp <amount:int>L [player:target] are the advertised
    // overloads (Microsoft Learn "xp Command"; param types
    // 1=int, 8=target per vendored gophertunnel v1.43.0 p766
    // CommandArgTypeInt/Target). The level form's amount is
    // ParamKind::Suffixed("L"): the packets writer interns
    // "L" into the AvailableCommands suffix table and emits
    // ARG_SUFFIXED | index with no ARG_VALID (PocketMine
    // ARG_FLAG_POSTFIX), and cmd_xp parses the <amount>L
    // token the client then sends. The Java add|set|query
    // overload stays third, as the validated extension
    // cmd_xp implements.
    ("xp", "Adds or removes experience", 1, &["experience"], &[&[("amount", ParamKind::Type(1), false), ("player", ParamKind::Type(8), true)], &[("amount", ParamKind::Suffixed("L"), false), ("player", ParamKind::Type(8), true)], &[("action", ParamKind::Enum("XpAction"), false), ("player", ParamKind::Type(8), false), ("amount", ParamKind::Type(1), true), ("type", ParamKind::Enum("XpType"), true)]]),
    // /plugins is the plugin-manager command (server-intercepted,
    // op or `velors.plugins` node), not a public listing: advertise
    // permission 1 with the management overloads, matching the def
    // plugins.rs supplies as an extra (merge dedups the two).
    ("plugins", "List/manage velors plugins", 1, &["pl"], &[&[], &[("action", ParamKind::Type(56), true)], &[("action", ParamKind::Type(56), false), ("plugin", ParamKind::Type(56), false)]]),
    ("version", "Displays server version information", 0, &["ver", "about"], &[&[("plugin", ParamKind::Type(56), true)]]),
    ("restart", "Restarts the server", 1, &[], &[&[]]),
    ("timings", "Manages performance profiling reports", 1, &[], &[&[("action", ParamKind::Enum("TimingsAction"), true)]]),
    ("tps", "Displays server ticks per second", 1, &[], &[&[]]),
    ("mspt", "Displays milliseconds per tick", 1, &[], &[&[]]),
    ("spark", "Performance profiler", 1, &[], &[&[("action", ParamKind::Enum("SparkAction"), true), ("args", ParamKind::Type(68), true)]]),
    ("paper", "Paper server commands", 1, &[], &[&[("action", ParamKind::Enum("PaperAction"), false), ("args", ParamKind::Type(68), true)]]),
    // Bedrock-only commands (BH-lane18 subset, then BH171 lane:
    // the rest of the Bedrock set below; packet-only ones are
    // advertised with Bedrock overloads and, since BH wave2,
    // store validated state with an honest "not applied yet"
    // reply, never faked client-visible success).
    ("clearspawnpoint", "Clears a player's spawn point", 1, &[], &[&[("player", ParamKind::Type(8), true)]]),
    ("daylock", "Locks or unlocks the day-night cycle", 1, &["alwaysday"], &[&[("lock", ParamKind::Enum("Boolean"), true)]]),
    ("titleraw", "Controls screen titles with raw JSON text", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("TitleAction"), false), ("rawtext", ParamKind::Type(68), true)]]),
    ("testfor", "Tests whether entities match a selector", 1, &[], &[&[("target", ParamKind::Type(8), false)]]),
    ("testforblock", "Tests whether a block is at a position", 1, &[], &[&[("position", ParamKind::Type(64), false), ("block", ParamKind::SoftEnum("Block"), false)]]),
    ("replaceitem", "Replaces an item in an inventory slot", 1, &[], &[&[("mode", ParamKind::Enum("ReplaceItemMode"), false), ("target", ParamKind::Type(8), false), ("slotType", ParamKind::Type(56), false), ("slotId", ParamKind::Type(1), false), ("itemName", ParamKind::SoftEnum("Item"), false), ("amount", ParamKind::Type(1), true), ("data", ParamKind::Type(1), true), ("components", ParamKind::Type(56), true)]]),
    ("tickingarea", "Adds, removes, or lists ticking areas", 1, &[], &[&[("action", ParamKind::Enum("TickingAreaAdd"), false), ("from", ParamKind::Type(64), false), ("to", ParamKind::Type(64), false), ("name", ParamKind::Type(56), true), ("preload", ParamKind::Enum("Boolean"), true)], &[("action", ParamKind::Enum("TickingAreaAdd"), false), ("shape", ParamKind::Enum("TickingAreaShape"), false), ("center", ParamKind::Type(64), false), ("radius", ParamKind::Type(1), false), ("name", ParamKind::Type(56), true), ("preload", ParamKind::Enum("Boolean"), true)], &[("action", ParamKind::Enum("TickingAreaRemove"), false), ("position", ParamKind::Type(64), false)], &[("action", ParamKind::Enum("TickingAreaRemove"), false), ("name", ParamKind::Type(56), false)], &[("action", ParamKind::Enum("TickingAreaRemoveAll"), false)], &[("action", ParamKind::Enum("TickingAreaList"), false), ("allDimensions", ParamKind::Enum("TickingAreaAllDimensions"), true)], &[("action", ParamKind::Enum("TickingAreaPreload"), false), ("position", ParamKind::Type(64), false), ("preload", ParamKind::Enum("Boolean"), true)], &[("action", ParamKind::Enum("TickingAreaPreload"), false), ("name", ParamKind::Type(56), false), ("preload", ParamKind::Enum("Boolean"), true)]]),
    ("structure", "Saves or loads a structure in the world", 1, &[], &[&[("action", ParamKind::Enum("StructureSave"), false), ("name", ParamKind::Type(56), false), ("from", ParamKind::Type(64), false), ("to", ParamKind::Type(64), false), ("includeEntities", ParamKind::Enum("Boolean"), true), ("saveMode", ParamKind::Enum("StructureSaveMode"), true), ("includeBlocks", ParamKind::Enum("Boolean"), true)], &[("action", ParamKind::Enum("StructureLoad"), false), ("name", ParamKind::Type(56), false), ("position", ParamKind::Type(64), false), ("rotation", ParamKind::Enum("StructureRotation"), true), ("mirror", ParamKind::Enum("StructureMirror"), true), ("animationMode", ParamKind::Enum("StructureAnimationMode"), true), ("animationSeconds", ParamKind::Type(3), true), ("includeEntities", ParamKind::Enum("Boolean"), true), ("includeBlocks", ParamKind::Enum("Boolean"), true), ("waterlogged", ParamKind::Enum("Boolean"), true), ("integrity", ParamKind::Type(3), true), ("seed", ParamKind::Type(56), true)], &[("action", ParamKind::Enum("StructureDelete"), false), ("name", ParamKind::Type(56), false)], &[("action", ParamKind::Enum("StructureList"), false), ("all", ParamKind::Enum("StructureListAll"), true)]]),
    ("testforblocks", "Tests whether the blocks in two regions match", 1, &[], &[&[("begin", ParamKind::Type(64), false), ("end", ParamKind::Type(64), false), ("destination", ParamKind::Type(64), false), ("mode", ParamKind::Enum("TestForBlocksMode"), true)]]),
    ("allowlist", "Manages the server allowlist", 1, &[], &[&[("action", ParamKind::Enum("WhitelistAction"), false), ("player", ParamKind::SoftEnum("Player"), true)]]),
    ("permission", "Sets or lists player permission levels", 1, &[], &[&[("action", ParamKind::Enum("PermissionList"), false)], &[("player", ParamKind::SoftEnum("Player"), false), ("level", ParamKind::Enum("PermissionLevel"), false)]]),
    ("mobevent", "Enables or disables mob events", 1, &[], &[&[("event", ParamKind::Enum("MobEvent"), false), ("value", ParamKind::Enum("Boolean"), true)]]),
    ("music", "Controls playing music tracks", 1, &[], &[&[("action", ParamKind::Enum("MusicPlay"), false), ("trackName", ParamKind::Type(56), false), ("player", ParamKind::Type(8), true), ("volume", ParamKind::Type(3), true), ("fadeSeconds", ParamKind::Type(3), true), ("repeatMode", ParamKind::Enum("MusicRepeatMode"), true)], &[("action", ParamKind::Enum("MusicQueue"), false), ("trackName", ParamKind::Type(56), false), ("player", ParamKind::Type(8), true), ("volume", ParamKind::Type(3), true), ("fadeSeconds", ParamKind::Type(3), true), ("repeatMode", ParamKind::Enum("MusicRepeatMode"), true)], &[("action", ParamKind::Enum("MusicStop"), false), ("player", ParamKind::Type(8), true), ("fadeSeconds", ParamKind::Type(3), true)], &[("action", ParamKind::Enum("MusicVolume"), false), ("volume", ParamKind::Type(3), false)]]),
    ("toggledownfall", "Toggles the weather", 1, &[], &[&[]]),
    ("camera", "Controls the player's camera", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("CameraClear"), false)], &[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("CameraFade"), false), ("time", ParamKind::Enum("CameraFadeTime"), false), ("fadeInSeconds", ParamKind::Type(3), false), ("holdSeconds", ParamKind::Type(3), false), ("fadeOutSeconds", ParamKind::Type(3), false), ("color", ParamKind::Enum("CameraFadeColor"), false), ("red", ParamKind::Type(1), false), ("green", ParamKind::Type(1), false), ("blue", ParamKind::Type(1), false)], &[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("CameraSet"), false), ("preset", ParamKind::Type(56), false), ("args", ParamKind::Type(68), true)], &[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("CameraTarget"), false), ("args", ParamKind::Type(68), true)]]),
    ("camerashake", "Adds or stops camera shake", 1, &[], &[&[("action", ParamKind::Enum("CameraShakeAdd"), false), ("player", ParamKind::Type(8), false), ("intensity", ParamKind::Type(3), false), ("seconds", ParamKind::Type(3), false), ("shakeType", ParamKind::Enum("CameraShakeType"), true)], &[("action", ParamKind::Enum("CameraShakeStop"), false), ("player", ParamKind::Type(8), true)]]),
    ("fog", "Manages fog settings for a player", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("FogAction"), false), ("fogId", ParamKind::Type(56), true), ("userProvidedId", ParamKind::Type(56), true)]]),
    ("hud", "Controls HUD elements for a player", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("HudAction"), false), ("hudElement", ParamKind::Enum("HudElement"), true)]]),
    ("inputpermission", "Sets or queries input permissions", 1, &[], &[&[("action", ParamKind::Enum("InputPermissionSet"), false), ("player", ParamKind::Type(8), false), ("permission", ParamKind::Enum("InputPermission"), false), ("state", ParamKind::Enum("InputPermissionState"), false)], &[("action", ParamKind::Enum("InputPermissionQuery"), false), ("player", ParamKind::Type(8), false), ("permission", ParamKind::Enum("InputPermission"), false)]]),
    ("dialogue", "Opens or changes NPC dialogue", 1, &[], &[&[("action", ParamKind::Enum("DialogueOpen"), false), ("npc", ParamKind::Type(8), false), ("player", ParamKind::Type(8), false), ("sceneName", ParamKind::Type(56), true)], &[("action", ParamKind::Enum("DialogueChange"), false), ("npc", ParamKind::Type(8), false), ("sceneName", ParamKind::Type(56), false), ("players", ParamKind::Type(8), true)]]),
    ("event", "Triggers an entity event", 1, &[], &[&[("mode", ParamKind::Enum("EventMode"), false), ("target", ParamKind::Type(8), false), ("eventName", ParamKind::Type(56), false)]]),
    ("playanimation", "Plays an animation on an entity", 1, &[], &[&[("entity", ParamKind::Type(8), false), ("animation", ParamKind::Type(56), false), ("nextState", ParamKind::Type(56), true), ("blendOutTime", ParamKind::Type(3), true), ("stopExpression", ParamKind::Type(56), true), ("controller", ParamKind::Type(56), true)]]),
    ("scriptevent", "Triggers a script event", 1, &[], &[&[("messageId", ParamKind::Type(56), false), ("message", ParamKind::Type(68), true)]]),
    ("ability", "Grants or revokes a player ability", 1, &[], &[&[("player", ParamKind::Type(8), false), ("ability", ParamKind::Enum("Ability"), false), ("value", ParamKind::Enum("Boolean"), true)]]),
    ("changesetting", "Changes a server setting while it is running", 1, &[], &[&[("setting", ParamKind::Enum("ChangeSetting"), false), ("value", ParamKind::Enum("Boolean"), false)]]),
    ("setmaxplayers", "Sets the maximum number of players", 1, &[], &[&[("maxPlayers", ParamKind::Type(1), false)]]),
];

pub static COMMAND_ENUMS: &[(&str, &[&str])] = &[
    // Advertised values owned by velors-core game_mode (names,
    // ids, s/c/a aliases, wire order) — never restated here.
    ("GameMode", &velors_core::game_mode::GameMode::BEDROCK_COMMAND_VALUES),
    ("TimeAction", &["set", "add"]),
    ("TimeSet", &["set"]),
    ("TimeSpec", &["day", "night", "noon", "midnight", "sunrise", "sunset"]),
    ("TimeQuery", &["query"]),
    ("TimeQueryType", &["daytime", "gametime", "day"]),
    ("Weather", &["clear", "rain", "thunder"]),
    ("Difficulty", &["peaceful", "easy", "normal", "hard", "0", "1", "2", "3"]),
    ("GameRule", &["commandblockoutput", "dodaylightcycle", "doentitydrops", "dofiretick", "doimmediaterespawn", "doinsomnia", "domobloot", "domobspawning", "dotiledrops", "doweathercycle", "drowningdamage", "falldamage", "firedamage", "freezedamage", "keepinventory", "maxcommandchainlength", "mobgriefing", "naturalregeneration", "pvp", "randomtickspeed", "respawnblocksexplode", "sendcommandfeedback", "showcoordinates", "showdeathmessages", "spawnradius", "tntexplodes", "dolimitedcrafting", "commandblocksenabled", "functioncommandlimit", "playerssleepingpercentage", "recipesunlock", "showbordereffect", "showdaysplayed", "showrecipemessages", "showtags"]),
    ("Boolean", &["true", "false"]),
    // All 36 names packets::effect_id knows (ids 1..=36);
    // trial_omen/raid_omen/wind_charged/weaving/oozing/
    // infested (31..=36) were handled but not advertised.
    ("Effect", &["absorption", "bad_omen", "blindness", "conduit_power", "darkness", "fatal_poison", "fire_resistance", "haste", "health_boost", "hero_of_the_village", "hunger", "infested", "instant_damage", "instant_health", "invisibility", "jump_boost", "levitation", "mining_fatigue", "nausea", "night_vision", "oozing", "poison", "raid_omen", "regeneration", "resistance", "saturation", "slow_falling", "slowness", "speed", "strength", "trial_omen", "water_breathing", "weakness", "weaving", "wind_charged", "wither"]),
    ("EffectAction", &["give", "clear"]),
    ("EffectClear", &["clear"]),
    // No `sweeping_edge`: Java-only, no Bedrock enchantment
    // id, so advertising it let /enchant claim a success the
    // Bedrock client can never show or use (plan-1999). A
    // typed name now gets the honest unknown-enchantment
    // error; gameplay's own guards stay untouched.
    ("Enchantment", &["aqua_affinity", "bane_of_arthropods", "blast_protection", "breach", "channeling", "curse_of_binding", "curse_of_vanishing", "density", "depth_strider", "efficiency", "feather_falling", "fire_aspect", "fire_protection", "flame", "fortune", "frost_walker", "impaling", "infinity", "knockback", "looting", "loyalty", "luck_of_the_sea", "lure", "mending", "multishot", "piercing", "power", "projectile_protection", "protection", "punch", "quick_charge", "respiration", "riptide", "sharpness", "silk_touch", "smite", "soul_speed", "swift_sneak", "thorns", "unbreaking", "wind_burst"]),
    // Advertised names owned by the Bedrock player supplier table
    // (velors_world::attributes::entity) — never restated here.
    ("Attribute", &velors_world::attributes::entity::BEDROCK_PLAYER_ATTRIBUTE_NAMES),
    ("AttributeAction", &["get", "base", "modifier"]),
    ("AdvancementAction", &["grant", "revoke", "test"]),
    ("BanlistType", &["players", "ips"]),
    ("BossbarAction", &["add", "remove", "list", "get", "set"]),
    ("CloneMode", &["replace", "masked", "filtered", "force", "move", "normal"]),
    ("DataAction", &["get", "merge", "modify", "remove"]),
    ("DataTarget", &["entity", "block", "storage"]),
    ("DatapackAction", &["list", "enable", "disable"]),
    ("DebugAction", &["start", "stop", "report"]),
    // No `strict`: that mode is Java 1.21.5+ only. Bedrock
    // FillMode is destroy/hollow/keep/outline/replace and
    // setblock is destroy/keep/replace (Microsoft Learn
    // Bedrock command reference), so advertising `strict`
    // offered Bedrock clients a mode vanilla does not have.
    // A typed `strict` still gets an honest error below.
    ("FillMode", &["replace", "destroy", "keep", "hollow", "outline"]),
    ("SetblockMode", &["replace", "destroy", "keep"]),
    ("ForceloadAction", &["add", "remove", "query"]),
    ("ItemAction", &["replace", "modify"]),
    ("LocateType", &["structure", "biome", "poi"]),
    // Single owner: core `Dimension`'s advertised enum table.
    ("Dimension", &velors_core::dimension::Dimension::BEDROCK_ENUM_VALUES),
    ("LootAction", &["give", "spawn", "insert", "replace"]),
    ("PlaceType", &["structure", "feature", "template", "jigsaw"]),
    ("RandomAction", &["value", "roll", "reset"]),
    ("RecipeAction", &["give", "take"]),
    ("RideAction", &["mount", "dismount"]),
    ("SaveFlush", &["flush"]),
    ("ScheduleAction", &["function", "clear"]),
    ("ScoreboardSection", &["objectives", "players"]),
    ("TagAction", &["add", "remove", "list"]),
    ("TeamAction", &["add", "remove", "empty", "join", "leave", "list", "modify"]),
    ("TickAction", &["query", "rate", "freeze", "unfreeze", "step", "sprint"]),
    ("TitleAction", &["clear", "reset", "title", "subtitle", "actionbar", "times"]),
    // Literal-branch enums for the Bedrock /title overloads
    // above (TitleAction remains /titleraw's single enum).
    ("TitleClearReset", &["clear", "reset"]),
    ("TitleSet", &["title", "subtitle", "actionbar"]),
    ("TitleTimes", &["times"]),
    ("TriggerAction", &["add", "set"]),
    ("ReplaceItemMode", &["entity", "block"]),
    ("WhitelistAction", &["on", "off", "add", "remove", "list", "reload"]),
    ("WorldborderAction", &["set", "add", "center", "damage", "warning", "get"]),
    ("XpAction", &["add", "set", "query"]),
    ("XpType", &["levels", "points"]),
    ("TimingsAction", &["on", "off", "paste", "report", "reset", "merged"]),
    ("SparkAction", &["tps", "healthreport", "profiler", "gc", "heapdump"]),
    ("PaperAction", &["version", "reload", "chunkinfo", "entity", "dumpitem", "dumpplugins", "mobcaps", "playermobcaps", "fixlight", "holderinfo", "debug", "heap", "syncloadinfo", "dumplisteners"]),
    // Bedrock enums (BH171). Single-word literal enums are how
    // Bedrock overloads branch (tickingarea add/remove/...).
    ("TickingAreaAdd", &["add"]),
    ("TickingAreaRemove", &["remove"]),
    ("TickingAreaRemoveAll", &["remove_all"]),
    ("TickingAreaList", &["list"]),
    ("TickingAreaPreload", &["preload"]),
    ("TickingAreaShape", &["circle"]),
    ("TickingAreaAllDimensions", &["all-dimensions"]),
    ("StructureSave", &["save"]),
    ("StructureLoad", &["load"]),
    ("StructureDelete", &["delete"]),
    ("StructureList", &["list"]),
    ("StructureListAll", &["all"]),
    ("StructureSaveMode", &["memory", "disk"]),
    ("StructureRotation", &["0_degrees", "90_degrees", "180_degrees", "270_degrees"]),
    ("StructureMirror", &["none", "x", "z", "xz"]),
    ("StructureAnimationMode", &["block_by_block", "layer_by_layer"]),
    ("TestForBlocksMode", &["all", "masked"]),
    ("PermissionList", &["list"]),
    ("PermissionLevel", &["visitor", "member", "operator"]),
    ("MobEvent", &["minecraft:ender_dragon_event", "minecraft:pillager_patrols_event", "minecraft:wandering_trader_event", "events_enabled"]),
    ("MusicPlay", &["play"]),
    ("MusicQueue", &["queue"]),
    ("MusicStop", &["stop"]),
    ("MusicVolume", &["volume"]),
    ("MusicRepeatMode", &["play_once", "loop"]),
    ("CameraClear", &["clear"]),
    ("CameraFade", &["fade"]),
    ("CameraFadeTime", &["time"]),
    ("CameraFadeColor", &["color"]),
    ("CameraSet", &["set"]),
    ("CameraTarget", &["target_entity", "target_block", "remove_target"]),
    ("CameraShakeAdd", &["add"]),
    ("CameraShakeStop", &["stop"]),
    ("CameraShakeType", &["positional", "rotational"]),
    ("FogAction", &["push", "pop", "remove"]),
    ("HudAction", &["hide", "show", "reset"]),
    ("HudElement", &["paperdoll", "armor", "tooltips", "touch_controls", "crosshair", "hotbar", "health", "progress_bar", "hunger", "air_bubbles", "horse_health", "status_effects", "item_text"]),
    ("InputPermissionSet", &["set"]),
    ("InputPermissionQuery", &["query"]),
    ("InputPermission", &["camera", "movement"]),
    ("InputPermissionState", &["enabled", "disabled"]),
    ("DialogueOpen", &["open"]),
    ("DialogueChange", &["change"]),
    ("EventMode", &["entity"]),
    ("Ability", &["worldbuilder", "mayfly", "mute"]),
    ("ChangeSetting", &["allow-cheats"]),
    // Microsoft Learn "damage Command" DamageCause values.
    ("DamageCause", &["anvil", "block_explosion", "campfire", "charging", "contact", "drowning", "entity_attack", "entity_explosion", "fall", "falling_block", "fire", "fire_tick", "fireworks", "fly_into_wall", "freezing", "lava", "lightning", "mace_smash", "magic", "magma", "none", "override", "piston", "projectile", "ram_attack", "self_destruct", "sonic_boom", "soul_campfire", "stalactite", "stalagmite", "starve", "suffocation", "temperature", "thorns", "void", "wither"]),
    ("DamageOrigin", &["entity"]),
];

pub static COMMAND_STATUS: &[(&str, &str)] = &[
    ("advancement", "partial: grant/revoke/test stored per player (revoke everything expands to the stored names; grant everything is an honest error, no advancement catalog); no criteria engine or advancement UI"),
    ("attribute", "partial: base get/set + modifiers stored and applied for movement/max-health/attack/knockback/follow-range; modifier value get is an honest error (snapshot carries modifier names, not amounts)"),
    ("bossbar", "partial: real BossEvent packets; bar is not tied to a living boss entity"),
    ("data", "partial: get entity/block/storage, merge/modify/remove on storage and player fields; no full NBT tree"),
    ("datapack", "unsupported: this server has no datapack loader; only the built-in pack exists"),
    ("debug", "partial: real tick-time report on stop/report; start is an honest error (no profiling session state), no Java debug profiler"),
    ("enchant", "partial: enchantments stored on the item and applied where this server simulates them; client tooltip NBT is not encoded"),
    ("execute", "partial: all 11 Bedrock subcommands (align/anchored/as/at/facing/if/unless/in/positioned/rotated/run) with per-context forking, plus Java if biome/dimension; Java-only store/summon/on and if data/predicate/items/loaded are honest errors"),
    ("dimension", "full: travel to overworld/nether/the_end (portal rules for coordinates); added for dimension testing"),
    ("function", "unsupported: no datapack functions exist to run"),
    ("item", "partial: replace/modify entity slots (count only; custom_name modify is not applied server-side and is disclosed, never counted as changed); block containers are not implemented"),
    ("jfr", "partial: tick-time report on stop/report; start is an honest error (no profiling session state), no Java Flight Recorder"),
    ("loot", "partial: delegates to structures REAL_LOOT_TABLES/roll_real_loot_table (49 definitions = 38 identity tables incl. spawn_bonus_chest + 11 generic dagger stopgaps, not 49 real tables; unknown tables are honest errors, no generic fallback, e.g. gameplay/fishing is not defined there); not datapack tables; enchant/map/damage roll intent is not materialised in the command ItemStack"),
    ("perf", "partial: tick-time report on stop/report; start is an honest error (no profiling session state), no Java perf profiler"),
    ("place", "partial: structure/feature placement from the generator; template/jigsaw unsupported"),
    (
        "publish",
        velors_gameplay::execution_role::BEDROCK_SERVER_ROLE.publish_status(),
    ),
    (
        "unpublish",
        velors_gameplay::execution_role::BEDROCK_SERVER_ROLE.unpublish_status(),
    ),
    ("random", "partial: value/roll/reset on velors-items RandomSequences (server-owned, snapshot write-back); sequences persisted in random-sequences.txt snapshot"),
    ("recipe", "partial: give/take validated against the crafting recipe table, * expands to every known recipe id and Effect::Recipe updates the server unlock set/mirror; no UnlockedRecipes (0xC7) client recipe-book sync and no recipe-unlock toast is sent for /recipe yet (the ingredient-pickup ToastRequest is a different path)"),
    ("reload", "full: re-reads server.properties + whitelist/ops/bans, rescans pack folders, flushes chunk cache"),
    ("restart", "partial: saves, then re-executes the server process; on Android the app may need a manual restart"),
    ("return", "unsupported outside a datapack function"),
    ("ride", "partial: real SetActorLink packets, mount/dismount counts only entities whose link actually changes; no vehicle physics"),
    ("rotate", "partial: yaw/pitch and facing entity/location set live (player rotation sync, mob MoveActorAbsolute to seers); Java-only, not advertised to Bedrock"),
    ("swing", "partial: mainhand swing sent live (player Animate 1, mob ActorEvent 4); Java offhand/animation/duration tail has no Bedrock channel and is an honest error; Java-only, not advertised to Bedrock"),
    ("save-all", "partial: flushes the server snapshot (edits/rules/bans/ops); not a vanilla world folder"),
    ("schedule", "partial: schedule clear works; scheduling datapack functions is unsupported (none exist)"),
    ("scoreboard", "partial: objectives/players (incl. Bedrock players random/test, * = tracked holders) and display with real scoreboard packets; criteria are dummy/trigger only (others are honest errors, never tracked); setdisplay descending is an honest error (server SetDisplayObjective sort_order is hardcoded ascending, the effect carries no sort field)"),
    ("spectate", "partial: spectator mode + teleport to target; no true first-person spectating"),
    ("summon", "partial: listed types spawn with server AI; unlisted types are rejected, not faked; Bedrock spawnEvent/nameTag are parsed and validated but not applied yet (warning shown, not silent)"),
    ("give", "partial: Bedrock components JSON is encoded into item NBT (item_lock/keep_on_death reach the client; CanPlaceOn/CanDestroy ride the NBT compound, wire extra lists still empty)"),
    ("team", "partial: teams/membership/prefix stored; no friendly-fire or collision rules"),
    ("tick", "partial: rate/freeze/step/sprint/query on the tick loop"),
    ("timings", "partial: real tick timings report; on/off/reset/paste/merged are honest errors (no timings session state or paste upload); deprecated in Paper too"),
    ("spark", "partial: tps/healthreport/gc from real measurements; no sampling profiler"),
    ("paper", "partial: version/reload/chunkinfo/entity/dumpitem from real server state; dumpplugins/mobcaps are not in the command snapshot and report honestly instead of inventing plugin counts or cap numbers; JVM-only subcommands report honestly"),
    ("fillbiome", "partial: biome overrides stored and sent in chunks; terrain/decoration do not regenerate"),
    ("locate", "partial: structure/biome search over the generator; poi unsupported; Bedrock useNewChunksOnly is validated and disclosed in the reply as not applied yet (search does not distinguish generated chunks)"),
    ("worldborder", "partial: size/center/damage/warning enforced by damage ticks; no border wall rendering"),
    ("transfer", "partial: real Transfer packet to another server"),
    ("titleraw", "partial: rawtext JSON flattened to plain text like /title; selector/score rawtext parts are not evaluated"),
    ("replaceitem", "partial: entity slots only; block containers are not implemented; components JSON is validated but not encoded into item NBT yet (warning shown)"),
    ("tickingarea", "partial: add/circle/remove/remove_all/list run on the force-load chunk set with named areas stored server-side; preload set is stored-not-applied, success=false (no preload consumer reads the flag yet; query stays success=true); chunks are not ticked like vanilla and the set is not per-dimension or persisted yet"),
    ("structure", "partial: save/load/delete/list of block names + entities in server memory (not .mcstructure files, not persisted, block states not stored); rotation/mirror/integrity applied, load animation is instant"),
    ("allowlist", "partial: same store as /whitelist; join enforcement is server-side"),
    ("permission", "partial: list + operator/member via the op store; visitor level has no server state yet and is an honest error"),
    ("mobevent", "partial: wandering_trader_event is applied (spawner reads it, success=true); events_enabled reaches only that spawner; patrol/dragon toggles stored-not-applied (not applied yet), success=false"),
    ("music", "partial: play/queue map to a sound at the player; stop/volume/fade/repeat need a music packet effect"),
    ("camera", "partial: validated camera state (clear/fade/set/target) stored per player; no Camera packet is sent yet; stored-not-applied, success=false until wired"),
    ("camerashake", "partial: validated shake state stored per player, stop records the stopped shake; no CameraShake packet is sent yet; stored-not-applied, success=false until wired"),
    ("fog", "partial: real per-player fog stack stored (push/pop/remove, pop of an unknown id errors); no PlayerFog packet is sent yet; stored-not-applied, success=false until wired"),
    ("hud", "partial: per-player HUD element visibility stored, hide/show/reset recorded per element/all (all-elements supersedes stale per-element records); no SetHud packet is sent yet; stored-not-applied, success=false until wired"),
    ("inputpermission", "partial: set/query run on stored per-player camera/movement state (default enabled); no input-permission packet is sent yet; stored-not-applied, success=false until wired"),
    ("dialogue", "partial: validated dialogue scene stored per NPC/player; no NPC dialogue packet is sent yet; stored-not-applied, success=false until wired"),
    ("event", "partial: validated entity events are queued/counted in storage; mob AI does not consume them yet; stored-not-applied, success=false until wired"),
    ("playanimation", "partial: validated animation request stored per entity; no AnimateEntity packet is sent yet; stored-not-applied, success=false until wired"),
    ("scriptevent", "partial: validated script events are queued/counted in storage; no script engine receives them yet; stored-not-applied, success=false until wired"),
    ("ability", "partial: set/query run on stored per-player worldbuilder/mayfly/mute state (mayfly defaults from gamemode); UpdateAbilities encoder exists but no override/resend/enforcement is wired yet; stored-not-applied, success=false until wired"),
    ("changesetting", "partial: allow-cheats value stored; cheat enforcement does not read it yet; stored-not-applied, success=false until wired"),
    ("setmaxplayers", "partial: requested max-players stored but not applied; no live max-players setter is wired yet and the enforced limit still comes from server.properties; stored-not-applied, success=false until wired"),
    ("clear", "partial: clears by item name/maxCount; a data value above 0 is an honest error (refusing to clear every variant of the item), data 0/-1 clear the named item"),
    ("setblock", "partial: replace/destroy/keep run live; strict is Java-only (not a Bedrock mode), is not advertised, and a typed strict is an honest error, never faked as replace"),
    ("fill", "partial: replace/destroy/keep/hollow/outline run live with filter block states enforced (inline or Bedrock separate [states] after the filter block); strict is Java-only (not a Bedrock mode), is not advertised, and a typed strict is an honest error, never faked as replace"),
    ("clone", "partial: replace/masked/filtered (filter states enforced, inline or Bedrock separate [states]; Bedrock filtered <cloneMode> <block> order accepted beside Java filtered <block>) and move/force/normal overlap rules run live; block entities are not cloned and the advertised overload still shows a single mode param"),
    ("testforblock", "partial: block name and block states are tested; a legacy numeric data value above 0 is an honest error (refusing to report a match that was not checked), data 0/-1 test the named block"),
    ("weather", "partial: weather kind is set live; a duration is disclosed as not applied yet (server weather has no duration timer)"),
    ("particle", "partial: Bedrock /particle <particle> <position> runs live and is now the advertised AvailableCommands overload (required position, no Java count param); one particle packet is sent live, the Bedrock Molang variable tail is not advertised or implemented yet (a variable tail is an honest error, never misparsed as a count), and the legacy handler-only count form discloses a count above 1 as not applied yet"),
    ("playsound", "partial: Bedrock /playsound <sound> [player] [position] [volume] [pitch] [minimumVolume] runs live and is now the advertised AvailableCommands overload (no Java source param); minimumVolume is disclosed as not applied yet (Effect::PlaySound has no min-volume channel), and a typed Java source stays a handler-only validated extension, likewise disclosed as not applied"),
    ("stopsound", "partial: Bedrock /stopsound <player> [sound] stops by sound name live and is now the advertised AvailableCommands overload (no Java source param); a typed Java source argument is a handler-only honest error (refusing to stop sounds outside the named source)"),
    ("spreadplayers", "partial: players are spread live; respectTeams=true is disclosed as not applied yet (teammates are spread individually)"),
    ("forceload", "partial: add/remove/query run on the force-load chunk set; chunks are generated and cached, not ticked like vanilla"),
    ("xp", "partial: Bedrock /xp <amount> [player] and /xp <amount>L [player] both run live and are both advertised AvailableCommands overloads (int/target types from the vendored gophertunnel p766 reference; the level amount is Suffixed(\"L\") through the packets suffix table, and cmd_xp parses the <amount>L token), player defaults to the executor, negative points are an honest error, negative levels subtract, bar progress scales proportionally with level changes, and totals are capped at the level-24791 attribute maximum; still partial because the non-vanilla Java add|set|query extension stays advertised as a third overload the Bedrock client can see"),
    ("effect", "partial: Bedrock /effect <player> <effect> [seconds] [amplifier] [hideParticles] and /effect <player> clear [effect] run live for player targets and are now the advertised AvailableCommands overloads (all 36 effect names, incl. trial_omen..infested), with the Java give|clear form as a validated extension; mob targets are not applied server-side (the ApplyEffect/ClearEffects server arms resolve players only), seconds above 1000000 are treated as 1000000 like Bedrock, and the infinite-duration form is not advertised"),
    ("damage", "partial: Bedrock /damage <target> <amount:int> [cause:DamageCause] and /damage <target> <amount:int> <cause> entity <damager> run live and are now the advertised AvailableCommands overloads (int amount, DamageCause enum validated, default cause none); still partial because a named damager is validated (exactly one entity) but not attributed yet (Effect::Damage has no damager channel, disclosed in the reply)"),
    ("title", "partial: Bedrock /title <player> clear|reset, /title <player> title|subtitle|actionbar <titleText>, and /title <player> times <fadeIn> <stay> <fadeOut> (int ticks) run live and are now the advertised AvailableCommands overloads (no optional text after clear/reset/times); still partial because Bedrock plain title text that looks like JSON is flattened like /titleraw instead of shown literally, and negative times are an honest error instead of being treated as 0"),
];
/// Bedrock gamerules missing from packets::default_gamerules (26);
/// defaults are the Bedrock 1.21.50 vanilla values (W109). Velors
/// (Java) gamerule.rs only queries/sets by name, so the table is the
/// Bedrock harmonization. Integrator: packets::default_gamerules
/// should also carry these so StartGame syncs them before any set;
/// until then /gamerule query falls back here and set emits
/// Effect::SetGameRule, which the server stores + broadcasts.
pub static BEDROCK_EXTRA_GAMERULES: &[(&str, bool, i64)] = &[
    // (name, is_bool, default: bool as 0/1 or int value)
    ("dolimitedcrafting", true, 0),
    ("commandblocksenabled", true, 1),
    ("functioncommandlimit", false, 10000),
    ("playerssleepingpercentage", false, 100),
    ("recipesunlock", true, 1),
    ("showbordereffect", true, 1),
    ("showdaysplayed", true, 0),
    ("showrecipemessages", true, 1),
    ("showtags", true, 1),
];

/// Default value of a known gamerule (extra Bedrock table first,
/// then the packets defaults), for query-before-set.
pub fn gamerule_default(rule: &str) -> Option<GameRuleValue> {
    if let Some((_, is_bool, v)) =
        BEDROCK_EXTRA_GAMERULES.iter().find(|(n, _, _)| *n == rule)
    {
        return Some(if *is_bool {
            GameRuleValue::Bool(*v != 0)
        } else {
            GameRuleValue::Int(*v)
        });
    }
    packets::default_gamerules()
        .into_iter()
        .find(|(n, _)| n == rule)
        .map(|(_, v)| v)
}

/// packets defaults + Bedrock extras, de-duplicated (snapshot use).
pub fn all_default_gamerules() -> Vec<(String, GameRuleValue)> {
    let mut rules = packets::default_gamerules();
    for (name, _, _) in BEDROCK_EXTRA_GAMERULES {
        if !rules.iter().any(|(n, _)| n == name) {
            if let Some(v) = gamerule_default(name) {
                rules.push((name.to_string(), v));
            }
        }
    }
    rules
}

/// Vanilla value range for int gamerules, if bounded.
pub fn gamerule_int_range(rule: &str) -> Option<(i64, i64)> {
    match rule {
        // Bedrock caps: randomtickspeed 0..=4096, spawnradius 0..=128.
        "randomtickspeed" => Some((0, 4096)),
        "spawnradius" => Some((0, 128)),
        "maxcommandchainlength" | "functioncommandlimit" => Some((0, i64::MAX)),
        // playerssleepingpercentage is unclamped in vanilla:
        // <= 0 means one sleeper skips the night, > 100 means never.
        _ => None,
    }
}

pub static SUMMONABLE_ENTITIES: &[&str] = &["zombie", "husk", "drowned", "skeleton", "stray", "wither_skeleton", "zombified_piglin", "magma_cube", "creeper", "spider", "enderman", "pig", "cow", "sheep", "chicken", "horse", "wolf", "cat", "villager", "iron_golem", "snow_golem", "slime", "blaze", "ghast", "witch", "pillager", "vindicator", "evoker", "ravager", "warden", "ender_dragon", "wither", "bat", "bee", "fox", "frog", "goat", "llama", "panda", "polar_bear", "rabbit", "turtle", "squid", "cod", "salmon", "piglin", "hoglin", "shulker", "silverfish", "endermite", "dolphin", "axolotl", "allay", "armadillo", "camel", "sniffer", "breeze", "bogged", "tnt", "arrow", "snowball", "egg", "ender_pearl", "experience_orb", "item", "falling_block", "armor_stand", "boat", "minecart", "fireball", "small_fireball", "trident", "fishing_hook", "lightning_bolt", "area_effect_cloud", "marker", "interaction", "text_display", "block_display", "item_display"];
pub static COMMON_SOUNDS: &[&str] = &["random.levelup", "random.orb", "random.pop", "random.click", "random.explode", "random.anvil_land", "random.bow", "random.eat", "random.drink", "random.door_open", "random.door_close", "random.chestopen", "random.chestclosed", "random.fizz", "random.splash", "mob.zombie.say", "mob.skeleton.say", "mob.creeper.say", "mob.pig.say", "mob.cow.say", "mob.cat.meow", "mob.wolf.bark", "note.harp", "note.bd", "note.snare", "note.hat", "note.bass", "ambient.weather.thunder", "ambient.weather.rain", "fire.fire", "liquid.water", "entity.player.levelup", "entity.experience_orb.pickup", "block.anvil.land", "ui.button.click"];
pub static COMMON_PARTICLES: &[&str] = &["minecraft:basic_flame_particle", "minecraft:basic_smoke_particle", "minecraft:heart_particle", "minecraft:critical_hit_emitter", "minecraft:explosion_particle", "minecraft:water_splash_particle", "minecraft:lava_particle", "minecraft:portal_particle", "minecraft:endrod", "minecraft:villager_happy", "minecraft:villager_angry", "minecraft:note_particle", "minecraft:enchanting_table_particle", "minecraft:mob_portal", "minecraft:totem_particle", "minecraft:soul_particle", "minecraft:sonic_explosion", "minecraft:falling_border_dust_particle"];
// Command-side enchant table: Bedrock enchantments only.
// `sweeping_edge` is Java-only (no Bedrock id) and must not
// be claimable via /enchant (plan-1999); gameplay keeps its
// own table/guards for grandfathered data.
pub static ENCHANTMENTS: &[(&str, i32)] = &[("protection",4), ("fire_protection",4), ("feather_falling",4), ("blast_protection",4), ("projectile_protection",4), ("thorns",3), ("respiration",3), ("depth_strider",3), ("aqua_affinity",1), ("sharpness",5), ("smite",5), ("bane_of_arthropods",5), ("knockback",2), ("fire_aspect",2), ("looting",3), ("efficiency",5), ("silk_touch",1), ("unbreaking",3), ("fortune",3), ("power",5), ("punch",2), ("flame",1), ("infinity",1), ("luck_of_the_sea",3), ("lure",3), ("frost_walker",2), ("mending",1), ("curse_of_binding",1), ("curse_of_vanishing",1), ("impaling",5), ("riptide",3), ("loyalty",3), ("channeling",1), ("multishot",1), ("quick_charge",3), ("piercing",4), ("soul_speed",3), ("swift_sneak",3), ("wind_burst",3), ("density",5), ("breach",4)];
pub static STRUCTURE_ALIASES: &[(&str, &str)] = &[("village","village"), ("village_plains","village"), ("village_desert","village"), ("village_savanna","village"), ("village_snowy","village"), ("village_taiga","village"), ("desert_pyramid","desert_temple"), ("desert_temple","desert_temple"), ("jungle_pyramid","jungle_temple"), ("jungle_temple","jungle_temple"), ("pillager_outpost","pillager_outpost"), ("outpost","pillager_outpost"), ("mansion","woodland_mansion"), ("woodland_mansion","woodland_mansion"), ("monument","ocean_monument"), ("ocean_monument","ocean_monument"), ("ocean_ruin","ocean_ruin"), ("ocean_ruin_warm","ocean_ruin"), ("ocean_ruin_cold","ocean_ruin"), ("shipwreck","shipwreck"), ("igloo","igloo"), ("swamp_hut","witch_hut"), ("witch_hut","witch_hut"), ("ruined_portal","ruined_portal"), ("ancient_city","ancient_city"), ("trail_ruins","trail_ruins"), ("mineshaft","mineshaft"), ("stronghold","stronghold"), ("fossil","fossil"), ("fortress","nether_fortress"), ("nether_fortress","nether_fortress"), ("bastion_remnant","bastion_remnant"), ("bastion","bastion_remnant"), ("end_city","end_city"), ("buried_treasure","buried_treasure"), ("trial_chambers","trial_chambers"), ("trial_chamber","trial_chambers"),
    // Bedrock /locate feature names (no underscores) + Java ids.
    ("buriedtreasure","buried_treasure"), ("endcity","end_city"),
    ("pillageroutpost","pillager_outpost"), ("ruinedportal","ruined_portal"),
    ("oceanruin","ocean_ruin"), ("ancientcity","ancient_city"),
    ("trailruins","trail_ruins"), ("bastionremnant","bastion_remnant"),
    ("netherfortress","nether_fortress"), ("woodlandmansion","woodland_mansion"),
    ("oceanmonument","ocean_monument"), ("desertpyramid","desert_temple"),
    ("junglepyramid","jungle_temple"), ("swamphut","witch_hut")];
pub static EFFECT_ALIASES: &[(&str, &str)] = &[("jump","jump_boost"), ("fatigue","mining_fatigue"), ("healing","instant_health"), ("harming","instant_damage"), ("confusion","nausea"), ("regen","regeneration"), ("damage_resistance","resistance"), ("village_hero","hero_of_the_village")];
/// Full Bedrock biome id <-> definition-name table
/// (87 entries), re-exported directly from the one
/// definition table,
/// `biome_params::BEDROCK_DEFINITION_BIOMES`. Kept for
/// the advertised Biome soft enum (and its other
/// readers); `/fillbiome` + `/locate biome` name
/// resolution does NOT use it -- see
/// resolve_biome_name below.
pub use crate::biome_params::BEDROCK_DEFINITION_BIOMES as BIOME_NAMES;

/// Resolve a user-typed biome name to the canonical
/// `(id, Bedrock definition name)` pair, for `/fillbiome`,
/// `/locate biome` and `execute if/unless biome` (the one
/// shared resolver; former duplicate alias matches and the
/// execute arm's string compare are deleted).
///
/// The alias/definition owner is `biome_params`: a
/// shipped Bedrock definition identifier
/// (`BEDROCK_DEFINITION_BIOMES`, 87 entries) resolves to
/// its own id, and a Java name that differs from the
/// shipped identifier (`JAVA_BIOME_ALIASES`) resolves to
/// that biome's Bedrock id. So `hell` and `nether_wastes`
/// are both `(8, "hell")`, `soulsand_valley` and
/// `soul_sand_valley` are both `(178, "soulsand_valley")`,
/// and `extreme_hills_mutated` / Java
/// `windswept_gravelly_hills` are `(131,
/// "extreme_hills_mutated")` -- never 20, which is
/// `extreme_hills_edge` and has no Java alias. (Through
/// the former Java-named table the mutated spelling
/// used to resolve to 20, and `hell`/`soulsand_valley`
/// did not resolve at all.) Legacy `redwood_taiga` is
/// carried as an alias for `(32, "mega_taiga")` -- not
/// 160,
/// `redwood_taiga_mutated`. A spelling in neither
/// table (e.g. `unknown_biome`) is unknown, not guessed.
///
/// Only a bare name or one `minecraft:` prefix is
/// accepted (case-insensitively, as commands have always
/// lowercased): a foreign or repeated namespace
/// (`foo:plains`, `minecraft:minecraft:plains`) is
/// unknown, not silently stripped.
fn resolve_biome_name(raw: &str) -> Option<(i32, &'static str)> {
    let lowered = raw.to_lowercase();
    let bare = match lowered.split_once(':') {
        Some(("minecraft", rest)) if !rest.contains(':') => rest,
        Some(_) => return None,
        None => lowered.as_str(),
    };
    let id = crate::biome_params::bedrock_biome_id_for_name(bare)?;
    let name = crate::biome_params::bedrock_definition_name(id)?;
    Some((id, name))
}

/// Look up a command definition by canonical name.
pub fn command_def(name: &str) -> Option<&'static StaticCommandDef> {
    COMMAND_DEFS.iter().find(|d| d.0 == name)
}

/// Alias -> canonical name. The alias table is single-owned by
/// `velors_gameplay::commands::BEDROCK_COMMAND_ALIASES` (exactly
/// the aliases COMMAND_DEFS advertises); no local copy here.
pub fn canonical_command_name(raw: &str) -> &str {
    velors_gameplay::commands::canonical_bedrock_command_name(raw)
}

/// Python COMMAND_STATUS text for a command, if it is not full.
pub fn command_status(name: &str) -> Option<&'static str> {
    COMMAND_STATUS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImplementationStatus {
    Full,
    Partial,
    Unsupported,
}

pub fn implementation_status(name: &str) -> ImplementationStatus {
    // Rows are "full: ..." / "partial: ..." / "unsupported...";
    // a missing row means full. (dimension/reload rows carry an
    // explicit "full:" note and must not count as partial.)
    match command_status(name) {
        None => ImplementationStatus::Full,
        Some(s) if s.starts_with("full") => ImplementationStatus::Full,
        Some(s) if s.starts_with("unsupported") => {
            ImplementationStatus::Unsupported
        }
        Some(_) => ImplementationStatus::Partial,
    }
}

/// Java/Paper-only commands (BH172): handlers stay reachable by
/// typing/console for parity, but advertising them in
/// AvailableCommands makes the Bedrock client offer commands
/// vanilla Bedrock does not have, so `command_defs` omits them.
/// The table is single-owned by
/// `velors_gameplay::commands::JAVA_ONLY_COMMANDS`; no local copy.
pub use velors_gameplay::commands::JAVA_ONLY_COMMANDS;

/// True when a command is advertised to the Bedrock client
/// (decision single-owned by
/// `velors_gameplay::commands::bedrock_command_advertised`).
pub fn is_advertised(name: &str) -> bool {
    // Every command with a handler is listed for the client
    // (EXBY 2026-12-24: commands that work must appear in the
    // list); permission level still gates operator commands
    // client-side and at dispatch.
    let _ = name;
    true
}

/// (full, partial, unsupported) counts over all commands.
pub fn status_counts() -> (usize, usize, usize) {
    let mut counts = (0, 0, 0);
    for def in COMMAND_DEFS {
        match implementation_status(def.0) {
            ImplementationStatus::Full => counts.0 += 1,
            ImplementationStatus::Partial => counts.1 += 1,
            ImplementationStatus::Unsupported => counts.2 += 1,
        }
    }
    counts
}

/// One stored-not-applied Bedrock command: validated and
/// stored, but no packet/setter/consumer applies it yet (for
/// `mobevent` the missing piece is the patrol/dragon
/// spawners reading the stored toggles, not a packet — the
/// wandering-trader toggle is already read by its spawner),
/// so the remaining mutations report
/// `success: false` (see module doc). This table is the
/// integrator's wiring checklist — when a row's `missing`
/// packet/setter/consumer lands in the server, flip that
/// handler to a real success reply, drop the row, and update
/// its `COMMAND_STATUS` text; the counts (44 full / 68
/// partial / 5 unsupported) only move when a row actually
/// leaves (or a disclosed sub-field moves a command from
/// full to partial, as weather/particle/playsound/
/// stopsound/spreadplayers/forceload/xp/effect/title/damage did).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketOnlyCommand {
    pub name: &'static str,
    /// Key shape under `BEDROCK_COMMAND_STORAGE`
    /// (`velors:commands`); `<player>` is the
    /// lowercased player name, `<id>` a runtime entity id.
    pub storage_key: &'static str,
    /// Packet/setter/consumer the server must emit/apply/read
    /// to finish it.
    pub missing: &'static str,
    /// Why it is not wired yet: the BDS-capture / content /
    /// consumer evidence still owed (see
    /// docs/COMMAND_PACKET_EFFECTS_SPEC.md). Verified
    /// gophertunnel p766 shape alone is not capture evidence;
    /// nothing in here may be guessed into an encoder.
    pub blocker: &'static str,
}

pub static PACKET_ONLY_COMMANDS: &[PacketOnlyCommand] = &[
    PacketOnlyCommand { name: "camera", storage_key: "camera:<player>", missing: "CameraInstruction (300) + CameraPresets (198) packets", blocker: "capture: vanilla CameraPresets list/index space (never sent yet), set sub-arg field mapping, target_block encoding (no such field), clear vs remove_target optional; stored record is lossless (action + resolved entity ids/block coords), set tail still raw" },
    PacketOnlyCommand { name: "camerashake", storage_key: "camerashake:<player>", missing: "CameraShake (159) packet", blocker: "capture: intensity/duration/type sent on stop (previous shake is stored with the stop record), and whether add replaces or stacks; shape only is verified" },
    PacketOnlyCommand { name: "fog", storage_key: "fog:<player>:<userProvidedId>", missing: "PlayerFog (160) packet, full stack resent per change", blocker: "capture: winning end of the stack (stored pairs are kept in push order), whether biome/default fogs ride in the stack, join/biome-change resend, empty stack on last pop" },
    PacketOnlyCommand { name: "hud", storage_key: "hud:<player>:<element>", missing: "SetHud (308) packet + reset on connect", blocker: "capture: show visibility (only hide=0/reset=1 known), status_effects/item_text wire ids (past known 0-10), all-elements expansion packet count" },
    PacketOnlyCommand { name: "inputpermission", storage_key: "inputpermission:<player>:<camera|movement>", missing: "UpdateClientInputLocks (196) packet, combined bitset", blocker: "capture: Position field purpose/value and bit 0 meaning; plus server-side enforcement of locked input does not exist" },
    PacketOnlyCommand { name: "dialogue", storage_key: "dialogue:<npc-id>:<player> / dialogue-scene:<npc-id>", missing: "NPCDialogue (169) packet", blocker: "blocked on content, not just capture: no behavior-pack scene loader for Dialogue/NPCName/ActionJSON (only scene name stored); capture change action and NPC unique-id space" },
    PacketOnlyCommand { name: "event", storage_key: "event:<entity-id>:<event> (count)", missing: "entity-event dispatch into mob AI (no client packet; do not misuse ChangeMobProperty 182)", blocker: "blocked: no behavior-pack entity-event definitions and no mob-AI consumer to drain/apply component changes" },
    PacketOnlyCommand { name: "playanimation", storage_key: "playanimation:<entity-id>", missing: "AnimateEntity (158) packet to viewers", blocker: "capture: omitted-optional defaults and StopConditionVersion, runtime-id space and viewer set; stored fields are structured per argument position" },
    PacketOnlyCommand { name: "scriptevent", storage_key: "scriptevent:<id> (count|message)", missing: "script/plugin dispatch (no client packet; do not fake ScriptMessage 177 / ScriptCustomEvent 117)", blocker: "blocked: no script engine and no plugin dispatch design (event name/payload/cancel); stored count+last message loses bursts" },
    PacketOnlyCommand { name: "ability", storage_key: "ability:<player>:<ability>", missing: "UpdateAbilities (187) resend from per-player overrides (encoder exists in packets.rs) + enforcement", blocker: "capture: ability layer Type for command grants (base 1 vs commands 3) and gamemode-change clearing; mute/mayfly/worldbuilder enforcement missing server-side" },
    PacketOnlyCommand { name: "changesetting", storage_key: "setting:allow-cheats", missing: "live allow-cheats config setter/enforcement (no packet)", blocker: "capture: persistence to server.properties, cheats-gate exemption for turning cheats back on, AvailableCommands resend on toggle" },
    PacketOnlyCommand { name: "setmaxplayers", storage_key: "setting:max-players", missing: "live max-players config setter for login + server-list (no packet)", blocker: "capture: vanilla clamp (BH config 1..=1000 is unverified for the command), limit below online count, persistence to server.properties" },
    // 13th row (supervisor wave3 residual): not a packet — the
    // set form stored its toggle but claimed success while no
    // spawner reads it; the query form stays success:true.
    PacketOnlyCommand { name: "mobevent", storage_key: "mobevent:<event>", missing: "patrol/dragon mob spawner consumers reading the stored mobevent:* toggles (wandering-trader spawner already does)", blocker: "blocked: patrol/dragon spawner consumers do not read the toggles yet (not a packet/capture row)" },
];

/// Wire-ready row for a packet-only command, if it is one.
pub fn packet_only_command(name: &str) -> Option<&'static PacketOnlyCommand> {
    PACKET_ONLY_COMMANDS.iter().find(|c| c.name == name)
}

/// packets::CommandDef list for AvailableCommands (Bedrock
/// advertised set only; see `JAVA_ONLY_COMMANDS`).
pub fn command_defs() -> Vec<CommandDef> {
    COMMAND_DEFS
        .iter()
        .map(|(name, desc, perm, aliases, overloads)| CommandDef {
            name: name.to_string(),
            description: desc.to_string(),
            permission: *perm,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            overloads: overloads
                .iter()
                .map(|ov| {
                    ov.iter()
                        .map(|(pname, kind, optional)| {
                            CommandParam::new(
                                *pname,
                                match kind {
                                    ParamKind::Type(t) => CommandParamKind::Type(*t),
                                    ParamKind::Enum(e) => {
                                        CommandParamKind::Enum(e.to_string())
                                    }
                                    ParamKind::SoftEnum(e) => {
                                        CommandParamKind::SoftEnum(e.to_string())
                                    }
                                    ParamKind::Suffixed(suffix) => {
                                        CommandParamKind::Suffixed(
                                            suffix.to_string(),
                                        )
                                    }
                                },
                                *optional,
                            )
                        })
                        .collect()
                })
                .collect(),
        })
        .collect()
}

/// Merge built-in defs with extra (plugin) defs into the single
/// advertised table. The merge policy (normalisation, first-wins
/// dedup, the `/plugins` management replacement, permission
/// clamping, alias de-collision) is owned by
/// `velors_command::network::merge_advertised_commands` — the
/// AvailableCommands harmonization of Brigadier's same-named-child
/// merge; this adapter only describes the defs to it and applies
/// its plan, repairing an empty overload list so every kept def
/// gets at least one (possibly empty) overload the client can send.
fn merge_command_defs(
    base: Vec<CommandDef>,
    extra: Vec<CommandDef>,
) -> Vec<CommandDef> {
    use velors_command::network::{merge_advertised_commands, AdvertisedCommand};
    let describe = |defs: &[CommandDef]| -> Vec<AdvertisedCommand> {
        defs.iter()
            .map(|d| AdvertisedCommand {
                name: d.name.clone(),
                permission: d.permission,
                aliases: d.aliases.clone(),
            })
            .collect()
    };
    let plan = merge_advertised_commands(&describe(&base), &describe(&extra));
    let mut all: Vec<Option<CommandDef>> =
        base.into_iter().chain(extra).map(Some).collect();
    let mut merged: Vec<CommandDef> = plan
        .into_iter()
        .map(|kept| {
            let mut def = all[kept.index].take().expect("plan index kept once");
            def.name = kept.name;
            def.permission = kept.permission;
            def.aliases = kept.aliases;
            if def.overloads.is_empty() {
                def.overloads.push(Vec::new());
            }
            def
        })
        .collect();
    // Advertised order is vanilla's root registration order
    // (velors_command::vanilla_order), not the local COMMAND_DEFS
    // declaration order; Bedrock-only/plugin names keep their
    // relative order after the ranked ones.
    velors_command::vanilla_order::sort_by_vanilla_order(
        "",
        &mut merged,
        |def| def.name.as_str(),
    );
    merged
}

/// Full AvailableCommands payload data (Python available_commands_packet
/// inputs): enums + soft enums (Item/Player/Block/Entity/Biome/Sound/
/// Particle) + the 87 command defs.
pub fn available_commands_def(player_names: &[String]) -> AvailableCommandsDef {
    available_commands_def_with(player_names, Vec::new())
}

/// AvailableCommands plus extra (plugin) command definitions,
/// de-duplicated and permission-normalised by `merge_command_defs`.
pub fn available_commands_def_with(
    player_names: &[String],
    extra_commands: Vec<CommandDef>,
) -> AvailableCommandsDef {
    let reg = registry();
    let item_names: Vec<String> = reg
        .items
        .iter()
        .map(|(n, _, _)| n.clone())
        .filter(|n| n != "minecraft:air")
        .collect();
    let mut block_names = reg.block_order.clone();
    block_names.sort();
    block_names.dedup();
    let mut entity_names: Vec<String> = SUMMONABLE_ENTITIES
        .iter()
        .map(|e| format!("minecraft:{}", e))
        .collect();
    entity_names.push("minecraft:player".into());
    entity_names.sort();
    entity_names.dedup();
    let mut biome_names: Vec<String> = BIOME_NAMES
        .iter()
        .map(|(_, n)| format!("minecraft:{}", n))
        .collect();
    biome_names.sort();
    biome_names.dedup();
    AvailableCommandsDef {
        enums: COMMAND_ENUMS
            .iter()
            .map(|(n, vs)| {
                let mut values: Vec<String> =
                    vs.iter().map(|v| v.to_string()).collect();
                // Literal-branch enums whose values are vanilla
                // tree children follow vanilla_order, not the
                // local COMMAND_ENUMS declaration order.
                let path = match *n {
                    "DatapackAction" => Some("datapack"),
                    "ItemAction" => Some("item"),
                    _ => None,
                };
                if let Some(path) = path {
                    velors_command::vanilla_order::sort_by_vanilla_order(
                        path,
                        &mut values,
                        |v| v.as_str(),
                    );
                }
                (n.to_string(), values)
            })
            .collect(),
        soft_enums: vec![
            ("Item".into(), item_names),
            ("Player".into(), player_names.to_vec()),
            ("Block".into(), block_names),
            ("Entity".into(), entity_names),
            ("Biome".into(), biome_names),
            (
                "Sound".into(),
                COMMON_SOUNDS.iter().map(|s| s.to_string()).collect(),
            ),
            (
                "Particle".into(),
                COMMON_PARTICLES.iter().map(|s| s.to_string()).collect(),
            ),
        ],
        commands: merge_command_defs(command_defs(), extra_commands),
    }
}

// ---------------------------------------------------------------------------
// Snapshot / entity view the executor runs against
// ---------------------------------------------------------------------------

/// One player or summoned entity, as command logic needs to see it.
#[derive(Clone, Debug)]
pub struct EntityRef {
    pub id: u64,
    pub name: String,
    /// e.g. "minecraft:player", "minecraft:zombie".
    pub kind: String,
    pub is_player: bool,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dimension: i32,
    pub gamemode: i32,
    pub op: bool,
    pub health: f32,
    pub hunger: f32,
    pub xp_total: i64,
    pub selected_slot: usize,
    pub inventory: Vec<Option<ItemStack>>,
    pub armor: Vec<Option<ItemStack>>,
    pub offhand: Vec<Option<ItemStack>>,
    /// (effect name, amplifier, remaining ticks)
    pub effects: Vec<(String, i32, i64)>,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub custom_name: Option<String>,
    pub attributes: Vec<(String, f32)>,
    pub attr_modifiers: Vec<String>,
    pub advancements: Vec<String>,
    pub recipes: Vec<String>,
    pub trigger_enabled: Vec<String>,
    pub riding: Option<u64>,
    pub ip: Option<String>,
}

impl EntityRef {
    pub fn new_player(id: u64, name: impl Into<String>, position: Vec3) -> Self {
        Self {
            id,
            name: name.into(),
            kind: "minecraft:player".into(),
            is_player: true,
            position,
            yaw: 0.0,
            pitch: 0.0,
            dimension: 0,
            gamemode: 0,
            // Member by default: an unknown/fallback sender
            // must never inherit operator permission.
            op: false,
            health: 20.0,
            hunger: 20.0,
            xp_total: 0,
            selected_slot: 0,
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            effects: Vec::new(),
            tags: Vec::new(),
            team: None,
            custom_name: None,
            attributes: Vec::new(),
            attr_modifiers: Vec::new(),
            advancements: Vec::new(),
            recipes: Vec::new(),
            trigger_enabled: Vec::new(),
            riding: None,
            ip: None,
        }
    }
    pub fn new_mob(id: u64, kind: impl Into<String>, position: Vec3) -> Self {
        let kind = kind.into();
        let name = kind.rsplit(':').next().unwrap_or(&kind).to_string();
        let mut e = Self::new_player(id, name, position);
        e.kind = kind;
        e.is_player = false;
        e.op = false;
        e
    }
    pub fn label(&self) -> &str {
        if self.is_player {
            &self.name
        } else if let Some(n) = &self.custom_name {
            n
        } else {
            &self.kind
        }
    }
    pub fn held_item(&self) -> Option<&ItemStack> {
        self.inventory
            .get(self.selected_slot % 9)
            .and_then(|s| s.as_ref())
    }
    pub fn attribute(&self, name: &str) -> f32 {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
            .unwrap_or_else(|| attribute_default(name))
    }
}

pub fn attribute_default(name: &str) -> f32 {
    // The Bedrock player supplier row is owned by
    // velors_world::attributes::entity; no local table.
    velors_world::attributes::entity::bedrock_attribute_default(name) as f32
}

#[derive(Clone, Debug)]
pub struct Objective {
    pub name: String,
    pub criteria: String,
    pub display: String,
}

#[derive(Clone, Debug, Default)]
pub struct Team {
    pub name: String,
    pub display: String,
    pub members: Vec<String>,
    pub prefix: String,
    pub suffix: String,
    pub color: String,
    pub friendly_fire: bool,
}

#[derive(Clone, Debug)]
pub struct Bossbar {
    pub id: String,
    pub name: String,
    pub value: i64,
    pub max: i64,
    pub color: u8,
    pub overlay: u8,
    pub visible: bool,
    pub players: Vec<String>,
}

/// The single world-border state: Velors's `BorderGeometry`
/// (geometry/border.rs) owns size/centre/damage/warning and the
/// vanilla caps; no local duplicate border struct beside it.
pub type WorldBorder = velors_core::geometry::border::BorderGeometry;

/// Everything command logic may query. The server fills this from its
/// live state; defaults mirror Python's `_init_command_state`.
#[derive(Clone, Debug)]
pub struct ContextSnapshot {
    pub sender_id: u64,
    pub players: Vec<EntityRef>,
    /// Non-player entities (mobs, item entities, projectiles...).
    pub entities: Vec<EntityRef>,
    pub item_entity_count: usize,
    pub projectile_count: usize,
    pub seed: i64,
    pub time_of_day: i64,
    pub total_ticks: i64,
    pub weather: String,
    pub difficulty: i32,
    pub gamerules: Vec<(String, GameRuleValue)>,
    pub world_spawn: Vec3,
    pub default_gamemode: i32,
    pub max_players: u32,
    pub port: u16,
    pub software_version: String,
    pub bans: Vec<(String, String)>,
    pub ip_bans: Vec<(String, String)>,
    pub whitelist_enabled: bool,
    pub whitelist: Vec<String>,
    pub ops: Vec<String>,
    pub idle_timeout_minutes: i64,
    pub objectives: Vec<Objective>,
    /// (objective, holder, score)
    pub scores: Vec<(String, String, i32)>,
    /// (slot, objective)
    pub score_display: Vec<(String, String)>,
    pub teams: Vec<Team>,
    pub bossbars: Vec<Bossbar>,
    pub worldborder: WorldBorder,
    pub forceload_chunks: Vec<(i32, i32)>,
    pub loaded_chunks: usize,
    pub cached_chunk_payloads: usize,
    /// /data storage: (storage id, [(path, value)])
    pub storage_data: Vec<(String, Vec<(String, String)>)>,
    pub scheduled_functions: Vec<String>,
    pub tick_rate: f64,
    pub tick_frozen: bool,
    pub save_enabled: bool,
    pub tps: f64,
    pub mspt: f64,
    pub mspt_min: f64,
    pub mspt_max: f64,
    pub tick_samples: usize,
    pub command_count: u64,
    /// 072-perf phase report appended to /mspt and /spark.
    pub perf_report: String,
    /// Seed for command RNG (loot/random/spread/particle jitter).
    pub random_seed: u64,
    /// Named `/random` sequences (velors-items owner), cloned from
    /// the server; cmd_random writes changes back via
    /// Effect::RandomSequences.
    pub random_sequences: velors_items::random_sequences::RandomSequences,
}

impl Default for ContextSnapshot {
    fn default() -> Self {
        Self {
            sender_id: 1,
            players: vec![EntityRef::new_player(1, "Player", (8.5, 4.0, 8.5))],
            entities: Vec::new(),
            item_entity_count: 0,
            projectile_count: 0,
            seed: crate::config::WORLD_SEED,
            time_of_day: 6000,
            total_ticks: 0,
            weather: "clear".into(),
            difficulty: 1,
            gamerules: all_default_gamerules(),
            world_spawn: (8.5, 4.0, 8.5),
            default_gamemode: 0,
            max_players: 20,
            port: 19132,
            software_version: format!(
                "{} {}",
                crate::config::SOFTWARE_NAME,
                crate::config::software_version_label()
            ),
            bans: Vec::new(),
            ip_bans: Vec::new(),
            whitelist_enabled: false,
            whitelist: Vec::new(),
            ops: Vec::new(),
            idle_timeout_minutes: 0,
            objectives: Vec::new(),
            scores: Vec::new(),
            score_display: Vec::new(),
            teams: Vec::new(),
            bossbars: Vec::new(),
            worldborder: WorldBorder::default(),
            forceload_chunks: Vec::new(),
            loaded_chunks: 0,
            cached_chunk_payloads: 0,
            storage_data: Vec::new(),
            scheduled_functions: Vec::new(),
            tick_rate: 20.0,
            tick_frozen: false,
            save_enabled: true,
            tps: 20.0,
            mspt: 0.0,
            mspt_min: 0.0,
            mspt_max: 0.0,
            tick_samples: 0,
            command_count: 0,
            perf_report: String::new(),
            random_seed: 0x5eed,
            random_sequences: Default::default(),
        }
    }
}

impl ContextSnapshot {
    pub fn sender(&self) -> Option<&EntityRef> {
        // No first-player fallback: a non-player executor
        // (console/command block, sender_id matching nobody)
        // must not silently become players[0] -- that phantom
        // default made e.g. Bedrock `/xp 7` from a console
        // grant the first player instead of failing for want
        // of a player executor.
        self.players
            .iter()
            .chain(self.entities.iter())
            .find(|e| e.id == self.sender_id)
    }
    pub fn score(&self, objective: &str, holder: &str) -> i32 {
        self.scores
            .iter()
            .find(|(o, h, _)| o == objective && h == holder)
            .map(|(_, _, s)| *s)
            .unwrap_or(0)
    }
    pub fn set_score(&mut self, objective: &str, holder: &str, value: i32) {
        if let Some(entry) = self
            .scores
            .iter_mut()
            .find(|(o, h, _)| o == objective && h == holder)
        {
            entry.2 = value;
        } else {
            self.scores
                .push((objective.to_string(), holder.to_string(), value));
        }
    }
}

// ---------------------------------------------------------------------------
// Effects: what the server must apply after execution
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Broadcast(String),
    Message { targets: Vec<u64>, text: String },
    Teleport {
        target: u64,
        position: Vec3,
        yaw: Option<f32>,
        pitch: Option<f32>,
    },
    ChangeDimension {
        target: u64,
        dimension: i32,
        position: Vec3,
    },
    SetGamemode { target: u64, mode: i32 },
    Give { target: u64, stack: ItemStack },
    DropItem { stack: ItemStack, position: Vec3 },
    ClearInventory {
        target: u64,
        item: Option<String>,
        max_count: i32,
        removed: i32,
    },
    Kill { target: u64 },
    Damage { target: u64, amount: f32, cause: String },
    SetHealth { target: u64, health: f32 },
    ApplyEffect {
        target: u64,
        effect: String,
        amplifier: i32,
        seconds: i64,
        hide_particles: bool,
    },
    ClearEffects { target: u64, effect: Option<String> },
    EnchantHeld {
        target: u64,
        enchantment: String,
        level: i32,
    },
    SetXp { target: u64, total: i64 },
    SetAttribute { target: u64, name: String, value: f32 },
    AttributeModifier {
        target: u64,
        name: String,
        modifier: String,
        amount: f32,
        operation: String,
    },
    RemoveAttributeModifier { target: u64, modifier: String },
    SetItemSlot {
        target: u64,
        slot: SlotRef,
        stack: Option<ItemStack>,
    },
    ModifyItem {
        target: u64,
        slot: SlotRef,
        count: Option<i32>,
        custom_name: Option<String>,
    },
    SetSpawnpoint { target: u64, position: Vec3, dimension: i32 },
    SetWorldSpawn { position: Vec3 },
    SetTime { time_of_day: i64 },
    SetWeather { weather: String, duration: Option<i64> },
    SetDifficulty { difficulty: i32 },
    SetGameRule { rule: String, value: GameRuleValue },
    SetDefaultGamemode { mode: i32 },
    SetIdleTimeout { minutes: i64 },
    /// Blocks were already written via World; broadcast/resync these.
    BlocksChanged {
        dimension: i32,
        positions: Vec<BlockPos>,
    },
    FillBiome {
        dimension: i32,
        from: BlockPos,
        to: BlockPos,
        biome_id: i32,
        biome_name: String,
    },
    Summon {
        kind: String,
        position: Vec3,
        dimension: i32,
    },
    Title {
        targets: Vec<u64>,
        action: String,
        text: String,
        times: Option<(i64, i64, i64)>,
    },
    PlaySound {
        targets: Vec<u64>,
        sound: String,
        position: Option<Vec3>,
        volume: f32,
        pitch: f32,
    },
    StopSound {
        targets: Vec<u64>,
        sound: String,
    },
    Particle {
        name: String,
        position: Vec3,
        count: i32,
    },
    Kick { target: u64, reason: String },
    Ban { name: String, reason: String },
    BanIp { address: String, reason: String },
    Pardon { name: String },
    PardonIp { address: String },
    SetOp { name: String, op: bool },
    Whitelist { action: String, name: Option<String> },
    Tag {
        targets: Vec<u64>,
        action: String,
        name: String,
    },
    Spectate { target: u64, spectating: Option<String> },
    Ride { rider: u64, vehicle: Option<u64> },
    /// /rotate: set yaw/pitch in place (no teleport/dismount).
    Rotate { target: u64, yaw: f32, pitch: f32 },
    /// /swing mainhand: player Animate 1 / mob ActorEvent 4.
    Swing { target: u64 },
    Transfer {
        targets: Vec<u64>,
        address: String,
        port: u16,
    },
    Scoreboard(ScoreboardEffect),
    Team(TeamEffect),
    Bossbar(BossbarEffect),
    WorldBorder(WorldBorder),
    Forceload { chunks: Vec<(i32, i32)>, add: bool },
    DataStorage {
        storage_id: String,
        pairs: Vec<(String, String)>,
        remove: Option<String>,
    },
    DataEntity {
        target: u64,
        field: String,
        value: Option<String>,
    },
    Advancement {
        targets: Vec<u64>,
        action: String,
        name: String,
    },
    Recipe {
        targets: Vec<u64>,
        action: String,
        name: String,
    },
    ScheduleClear { function: String },
    /// cmd_random drew/reset named sequences; replace server state.
    RandomSequences(velors_items::random_sequences::RandomSequences),
    Debug { action: String },
    Tick(TickEffect),
    SaveAll,
    SetSaveEnabled { enabled: bool },
    Stop { restart: bool },
    Reload,
    Timings { action: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScoreboardEffect {
    AddObjective { name: String, criteria: String, display: String },
    RemoveObjective { name: String },
    SetDisplay { slot: String, objective: Option<String> },
    ModifyDisplayName { name: String, display: String },
    SetScore { objective: String, holder: String, value: i32 },
    ResetScore { objective: String, holder: String },
    EnableTrigger { objective: String, holder: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TeamEffect {
    Add { name: String, display: String },
    Remove { name: String },
    Empty { name: String },
    Join { name: String, targets: Vec<u64> },
    Leave { targets: Vec<u64> },
    Modify { name: String, option: String, value: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum BossbarEffect {
    Add { id: String, name: String, players: Vec<String> },
    Remove { id: String },
    Set { id: String, option: String, value: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TickEffect {
    Rate(f64),
    Freeze(bool),
    Step(i64),
    Sprint(i64),
}

#[derive(Clone, Debug, Default)]
pub struct CommandResult {
    pub success: bool,
    /// (ok, text) — Python's message list; send as CommandOutput.
    pub messages: Vec<(bool, String)>,
    pub effects: Vec<Effect>,
}

impl CommandResult {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            success: true,
            messages: vec![(true, message.into())],
            effects: Vec::new(),
        }
    }
    pub fn err(message: impl Into<String>) -> Self {
        Self {
            success: false,
            messages: vec![(false, message.into())],
            effects: Vec::new(),
        }
    }
    /// Stored-but-not-applied partial (packet-only commands):
    /// the state change is real and `effects` persist it for a
    /// future integrator, but nothing reached the client, so
    /// this is a failure reply — never `success: true`. The
    /// server applies `effects` regardless of `success`, which
    /// is what keeps the stored state wire-ready.
    pub fn stored_not_applied(
        message: impl Into<String>,
        effects: Vec<Effect>,
    ) -> Self {
        Self {
            success: false,
            messages: vec![(false, message.into())],
            effects,
        }
    }
    pub fn with_effects(mut self, effects: Vec<Effect>) -> Self {
        self.effects = effects;
        self
    }
}

// ---------------------------------------------------------------------------
// World / CommandContext traits (implemented by the server later)
// ---------------------------------------------------------------------------

/// Block/world access for world-editing and query commands.
/// Defaults are air/no-op so a minimal context still runs pure
/// commands; the real server overrides these.
pub trait World {
    fn block_name(&mut self, _pos: BlockPos, _dimension: i32) -> String {
        "minecraft:air".into()
    }
    fn block_runtime(&mut self, pos: BlockPos, dimension: i32) -> i32 {
        let name = self.block_name(pos, dimension);
        registry().runtime_id(&name, &[])
    }
    /// Write a block; returns its runtime id.
    fn set_block(
        &mut self,
        _pos: BlockPos,
        _dimension: i32,
        name: &str,
        states: &[(String, String)],
    ) -> i32 {
        block_runtime_for(name, states)
    }
    /// Write a block preserving an exact runtime id (clone).
    fn set_block_runtime(
        &mut self,
        pos: BlockPos,
        dimension: i32,
        name: &str,
        _runtime_id: i32,
    ) -> i32 {
        self.set_block(pos, dimension, name, &[])
    }
    fn surface_height(&mut self, _x: i32, _z: i32, _dimension: i32) -> i32 {
        64
    }
    fn biome_at(&mut self, _x: i32, _z: i32, _dimension: i32) -> Option<String> {
        None
    }
    /// Nearest structure origin (generator structure name), if the
    /// world implementation can search. Default: cannot.
    fn locate_structure(
        &mut self,
        _structure: &str,
        _from: Vec3,
        _dimension: i32,
    ) -> Option<BlockPos> {
        None
    }
    /// Place a generator structure; Ok(blocks placed).
    fn place_structure(
        &mut self,
        _structure: &str,
        _pos: BlockPos,
        _dimension: i32,
    ) -> Result<usize, String> {
        Err("structure placement is not available in this world implementation".into())
    }
    fn place_feature(
        &mut self,
        _feature: &str,
        _pos: BlockPos,
        _dimension: i32,
    ) -> Result<usize, String> {
        Err("feature placement is not available in this world implementation".into())
    }
}

pub trait CommandContext: World {
    fn snapshot(&mut self) -> ContextSnapshot;
}

// ---------------------------------------------------------------------------
// Tokenizer / selector / coordinate / block-arg parsing (pure)
// ---------------------------------------------------------------------------

/// Python `_tokenize_command`: split respecting quotes, [...] and
/// {...} (JSON for tellraw/title, selector args, block states).
pub fn tokenize_command(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.trim().chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' && in_string {
            current.push(ch);
            escaped = true;
        } else if ch == '"' {
            in_string = !in_string;
            current.push(ch);
        } else if !in_string && (ch == '[' || ch == '{') {
            depth += 1;
            current.push(ch);
        } else if !in_string && (ch == ']' || ch == '}') {
            depth = (depth - 1).max(0);
            current.push(ch);
        } else if ch.is_whitespace() && depth == 0 && !in_string {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    /// "@s" | "@p" | "@a" | "@e" | "@r" (lowercased)
    pub kind: String,
    pub args: Vec<(String, String)>,
}

impl Selector {
    pub fn arg(&self, key: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    /// All values for a repeatable key (Bedrock allows tag= twice).
    pub fn args_all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.args
            .iter()
            .filter(move |(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// Bedrock -> `velors-command` records (BH lane7, direct calls).
///
/// The records are upstream's own (`velors_command::args::*`).
/// Selector parsing/folding itself lives in
/// `velors_command::selector::from_bedrock` (see `Selector::to_velors`);
/// Bedrock-only selector args with no Velors field (`family=`,
/// `hasitem=`) stay on [`Selector`] and keep being enforced
/// by `selector_filter` beside that record; `c=` folds into the
/// record's limit/sort upstream (only its x/y/z-origin ordering
/// stays in `selector_filter`).
use velors_command::args::{
    AdvCondition, Coordinates, DoubleRange, IntRange,
    ItemInput, Selector as VelorsSelector, Sort,
};

/// Int bounds, same legacy contract as the selector distance fold
/// in `velors_command::selector`
/// (bare = exact, junk = match-all, swapped = match-none).
fn int_bounds_legacy(spec: &str) -> Option<IntRange> {
    match velors_command::args::bedrock_int_range(spec) {
        Some(range) => Some(range),
        None => match spec.trim().split_once("..") {
            Some((lo, hi))
                if matches!(
                    (
                        velors_command::args::bedrock_int(lo.trim(), i32::MIN, i32::MAX),
                        velors_command::args::bedrock_int(hi.trim(), i32::MIN, i32::MAX),
                    ),
                    (Some(lo), Some(hi)) if lo > hi
                ) =>
            {
                Some((Some(1), Some(0)))
            }
            _ => None,
        },
    }
}


/// Does `value` fall inside an upstream range (open ends unbounded)?
fn double_range_contains(range: DoubleRange, value: f64) -> bool {
    range.0.map_or(true, |lo| value >= lo)
        && range.1.map_or(true, |hi| value <= hi)
}
fn int_range_contains(range: IntRange, value: i32) -> bool {
    range.0.map_or(true, |lo| value >= lo)
        && range.1.map_or(true, |hi| value <= hi)
}

fn inverted(value: &str) -> (String, bool) {
    match value.strip_prefix('!') {
        Some(rest) => (rest.to_string(), true),
        None => (value.to_string(), false),
    }
}

impl Selector {
    /// This Bedrock selector as the upstream
    /// `velors_command::args::Selector` record, parsed/folded by
    /// its single owner `velors_command::selector::from_bedrock`.
    pub fn to_velors(&self) -> VelorsSelector {
        velors_command::selector::from_bedrock(&self.kind, &self.args)
    }
}

/// Bedrock entity families (selector family=), harmonized from the
/// Bedrock family components; Velors (Java) has no family=, it uses
/// type=/#tags, so this table is the Bedrock adaptation.
pub fn entity_families(kind: &str) -> &'static [&'static str] {
    let k = kind.rsplit(':').next().unwrap_or(kind);
    match k {
        "player" => &["player", "mob"],
        "zombie" | "husk" | "drowned" | "zombie_villager" | "skeleton"
        | "stray" | "wither_skeleton" | "bogged" | "phantom"
        | "zombified_piglin" | "zoglin" | "skeleton_horse"
        | "zombie_horse" => &["monster", "mob", "undead"],
        "spider" | "cave_spider" | "silverfish" | "endermite" | "bee" => {
            &["monster", "mob", "arthropod"]
        }
        "pillager" | "vindicator" | "evoker" | "ravager" | "illusioner" => {
            &["monster", "mob", "illager"]
        }
        "creeper" | "enderman" | "witch" | "slime" | "magma_cube"
        | "blaze" | "ghast" | "guardian" | "elder_guardian" | "shulker"
        | "warden" | "breeze" | "piglin" | "piglin_brute" | "hoglin"
        | "vex" | "wither" | "ender_dragon" => &["monster", "mob"],
        "villager" | "wandering_trader" => &["mob", "villager", "npc"],
        "item" | "experience_orb" | "arrow" | "snowball" | "egg"
        | "ender_pearl" | "tnt" | "falling_block" | "armor_stand"
        | "boat" | "minecart" | "fireball" | "small_fireball"
        | "trident" | "fishing_hook" | "lightning_bolt"
        | "area_effect_cloud" | "marker" | "interaction"
        | "text_display" | "block_display" | "item_display" => {
            &["inanimate"]
        }
        _ => &["mob"],
    }
}

/// Python `_parse_selector`, with top-level comma splitting so
/// scores={...} values survive.
pub fn parse_selector(token: &str) -> Selector {
    // Only @-kinds are case-insensitive; a bare token is a player
    // name and its case must survive (Velors player_name).
    let kind_of = |raw: &str| {
        if raw.starts_with('@') {
            raw.to_lowercase()
        } else {
            raw.to_string()
        }
    };
    if !token.contains('[') {
        return Selector {
            kind: kind_of(token),
            args: Vec::new(),
        };
    }
    let kind = kind_of(token.split('[').next().unwrap_or(""));
    // Strip only the selector's own closing bracket: a nested
    // list value (Bedrock hasitem=[{...},{...}]) ends in "]]"
    // and trim_end_matches would eat its bracket too, handing
    // hasitem_matches a truncated "[{...}" value.
    let rest = &token[token.find('[').unwrap() + 1..];
    let inner = rest.strip_suffix(']').unwrap_or(rest);
    let mut args = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut current = String::new();
    let mut pieces = Vec::new();
    for ch in inner.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' && in_string {
            current.push(ch);
            escaped = true;
        } else if ch == '"' {
            // A quoted value (name="a,b") keeps its commas and
            // brackets literal; they are not selector syntax.
            in_string = !in_string;
            current.push(ch);
        } else if !in_string && (ch == '{' || ch == '[') {
            depth += 1;
            current.push(ch);
        } else if !in_string && (ch == '}' || ch == ']') {
            depth = (depth - 1).max(0);
            current.push(ch);
        } else if ch == ',' && depth == 0 && !in_string {
            pieces.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    for piece in pieces {
        if let Some((key, value)) = piece.split_once('=') {
            // Unquote one surrounding pair only; trim_matches
            // would also strip quote characters that are part
            // of the value itself.
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            // Argument names are vocabulary, case-insensitive
            // like the @-kind above (and every other keyword in
            // this file): storing `TYPE=` verbatim made every
            // lookup (`arg("type")`, `args_all("family")`, the
            // upstream fold) miss it, so `@e[TYPE=zombie]`
            // silently matched every entity instead of only
            // zombies. Values keep their case (name=/tag=).
            args.push((
                key.trim().to_ascii_lowercase(),
                value.to_string(),
            ));
        }
    }
    Selector { kind, args }
}

/// Java->Bedrock block-state name mapping (the one piece
/// upstream `BlockInput` cannot know).
fn bedrock_block_states(
    properties: Vec<(String, String)>,
) -> Vec<(String, String)> {
    properties
        .into_iter()
        .map(|(key, value)| {
            let key = match key.as_str() {
                "axis" => "pillar_axis".to_string(),
                "half" => "vertical_half".to_string(),
                "facing" => {
                    "minecraft:cardinal_direction".to_string()
                }
                _ => key,
            };
            (key, value)
        })
        .collect()
}

/// `Registries` for upstream `velors_command::block::parse`, built
/// once from the real Bedrock registry: every block id with its
/// state keys and the allowed values those keys actually take
/// across the block's states. Bool states also accept
/// `true`/`false` (Bedrock syntax) beside the stored `0`/`1`, and
/// the Java property names `axis`/`half`/`facing` are registered as
/// aliases of `pillar_axis`/`vertical_half`/
/// `minecraft:cardinal_direction` so both spellings parse;
/// `bedrock_block_states` maps them back after parsing.
fn bedrock_block_registries() -> &'static velors_command::args::Registries {
    static REG: std::sync::OnceLock<velors_command::args::Registries> =
        std::sync::OnceLock::new();
    REG.get_or_init(|| {
        let reg = registry();
        let mut out = velors_command::args::Registries::default();
        for name in &reg.block_order {
            let Some(def) = reg.blocks.get(name) else {
                continue;
            };
            let mut props: Vec<(String, Vec<String>)> = Vec::new();
            for (i, key) in def.state_keys.iter().enumerate() {
                let mut values: Vec<String> = Vec::new();
                for state in &def.states {
                    if let Some(v) = state.get(i) {
                        let text = match v {
                            StateValue::Int(n) => n.to_string(),
                            StateValue::Str(text) => text.clone(),
                        };
                        if !values.contains(&text) {
                            values.push(text);
                        }
                    }
                }
                if reg.state_key_types.get(key) == Some(&'b') {
                    for v in ["true", "false"] {
                        if !values.iter().any(|x| x == v) {
                            values.push(v.to_string());
                        }
                    }
                }
                props.push((key.clone(), values.clone()));
                let alias = match key.as_str() {
                    "pillar_axis" => Some("axis"),
                    "vertical_half" => Some("half"),
                    "minecraft:cardinal_direction" => Some("facing"),
                    _ => None,
                };
                if let Some(alias) = alias {
                    if !props.iter().any(|(n, _)| n == alias) {
                        props.push((alias.to_string(), values));
                    }
                }
            }
            out.blocks.insert(name.clone(), props);
        }
        out
    })
}

/// 'minecraft:stone' / 'oak_log[axis=y]' -> (a trailing `{...}`
/// NBT compound is refused below: Bedrock has no such syntax and
/// this caller cannot apply it, so it must not be dropped)
/// (name, states), parsed by upstream `velors_command::block`
/// against the Bedrock registry above: an unknown block, property
/// or value is an error here, not a silently coerced no-op. Only
/// the state names are remapped to Bedrock's afterwards. Bedrock
/// tokens may be typed in any case while upstream identifiers are
/// lowercase-only, so the token is lower-cased first (block ids,
/// state keys and values are all lowercase vocabulary).
pub fn parse_block_arg(
    token: &str,
) -> Result<(String, Vec<(String, String)>), String> {
    let lowered = token.to_lowercase();
    let mut reader = velors_command::Reader::new(&lowered);
    let input = velors_command::block::parse(
        &mut reader,
        bedrock_block_registries(),
        false,
    )
    .map_err(|e| {
        if e.key == "argument.block.id.invalid"
            || e.key == "argument.block.tag.disallowed"
        {
            format!("Unknown block: {}", token)
        } else {
            format!("Invalid block argument: {} ({})", token, e.key)
        }
    })?;
    if reader.cursor != lowered.len() {
        return Err(format!("Unknown block: {}", token));
    }
    if input.nbt.is_some() {
        return Err(format!(
            "Block NBT is not supported on this server; refusing to use {} without it: {}",
            input.id, token
        ));
    }
    Ok((input.id, bedrock_block_states(input.properties)))
}

/// Bedrock block-state argument: `["minecraft:cardinal_direction"
/// ="east","open_bit"=true]` as its own command token
/// (072-wave2-D: setblock/fill ignored it, so repeater/comparator/
/// piston always decoded with default south/down states).
/// Parsed by upstream `velors_command::block::parse_property_list`
/// and validated against `name`'s registered states (upstream
/// `validate_properties`, `existing` inline states counted for
/// duplicates): a malformed list or an unknown/duplicate/invalid
/// state is an error the caller reports, never silently dropped
/// states beside a claimed success.
pub fn parse_block_states_arg(
    token: &str,
    name: &str,
    existing: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let token = token.trim().to_lowercase();
    let shaped = if token.starts_with('[') {
        token
    } else {
        format!("[{}]", token)
    };
    let mut reader = velors_command::Reader::new(&shaped);
    let properties = velors_command::block::parse_property_list(&mut reader)
        .ok()
        .filter(|_| reader.cursor == shaped.len())
        .ok_or_else(|| format!("Invalid block states: {}", shaped))?;
    let validated = velors_command::block::validate_properties(
        bedrock_block_registries(),
        name,
        existing,
        properties,
    )
    .map_err(|e| format!("Invalid block states: {} ({})", shaped, e.key))?;
    Ok(bedrock_block_states(validated))
}

/// Runtime id for a block name + string states (ints/bools converted).
/// Keys/values are coerced against the block's real state table:
/// `minecraft:facing_direction="east"` on a piston (int state
/// `facing_direction`) and `facing_direction=5` on a block whose
/// state is the string form both resolve instead of silently
/// falling back to the default state.
pub fn block_runtime_for(name: &str, states: &[(String, String)]) -> i32 {
    let def = registry().blocks.get(name);
    let plain: Vec<(String, StateValue)> = states
        .iter()
        .map(|(k, v)| {
            let mut key = k.clone();
            if let Some(d) = def {
                if !d.state_keys.contains(&key) {
                    let stripped = key.strip_prefix("minecraft:")
                        .unwrap_or(&key).to_string();
                    let prefixed = format!("minecraft:{}", stripped);
                    if d.state_keys.contains(&stripped) {
                        key = stripped;
                    } else if d.state_keys.contains(&prefixed) {
                        key = prefixed;
                    }
                }
            }
            let mut value = match v.as_str() {
                "true" => StateValue::Int(1),
                "false" => StateValue::Int(0),
                _ => match velors_core::text::parse_java_long(v) {
                    Some(i) => StateValue::Int(i),
                    None => StateValue::Str(v.clone()),
                },
            };
            if let Some(d) = def {
                if let Some(i) = d.state_keys.iter()
                    .position(|x| *x == key)
                {
                    match (&d.states[d.default_index][i], &value) {
                        (StateValue::Int(_), StateValue::Str(sv)) => {
                            let dir = velors_world::level::states::direction_from_name(sv)
                                .map(velors_world::level::states::bedrock_facing_id);
                            if let Some(dir) = dir {
                                value = StateValue::Int(dir);
                            }
                        }
                        (StateValue::Str(_), StateValue::Int(iv)) => {
                            let dir = velors_world::level::states::bedrock_direction_from_facing_id(*iv)
                                .map(velors_world::level::states::direction_name);
                            if let Some(dir) = dir {
                                value = StateValue::Str(dir.into());
                            }
                        }
                        _ => {}
                    }
                }
            }
            (key, value)
        })
        .collect();
    registry().runtime_id(name, &plain)
}

/// Direct `velors_core::game_mode::GameMode` (the type
/// velors-command's `GameModeArgument` also yields); unknown ids
/// keep the historical Bedrock fallback to survival.
pub fn gamemode_name(mode: i32) -> &'static str {
    velors_core::game_mode::GameMode::by_id(mode).name()
}

// ---------------------------------------------------------------------------
// Selector resolution (Python resolve_targets / resolve_entities /
// _selector_filter; scores= is implemented properly here — Python
// excluded every candidate when scores= was present)
// ---------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next_u64(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn range_i64(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        // The span can be 2^64 (lo = i64::MIN, hi = i64::MAX):
        // truncating it `as u64` gives 0 and `% span` panics;
        // every u64 draw is already uniform over that full
        // range. Spans wider than i64 also need i128 addition:
        // casting the offset `as i64` wraps it negative and
        // `lo + offset` then overflows in debug builds even
        // though the mathematical result is inside [lo, hi].
        let span = hi as i128 - lo as i128 + 1;
        if span > u64::MAX as i128 {
            return self.next_u64() as i64;
        }
        (lo as i128 + (self.next_u64() % span as u64) as i128) as i64
    }
    fn range_f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next_u64() as f64 / u64::MAX as f64) * (hi - lo)
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next_u64() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn dist2(a: Vec3, b: Vec3) -> f32 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)
}

/// Bedrock `hasitem=` (no Velors field, like `family=`):
/// `{item=stone,quantity=2..,data=0,location=slot.hotbar,slot=0}`
/// or a list of such groups, every group must hold. Quantity is
/// the summed count over the stacks the location/slot/data
/// filters admit (omitted quantity means at least one; an
/// explicit range containing 0 also matches having none).
fn hasitem_matches(
    cand: &EntityRef,
    groups: &[Vec<(String, String)>],
) -> bool {
    // Group/pair shaping is the upstream packrat grammar
    // (`velors_command::packrat::parse_bedrock_hasitem`); the
    // local hand splitter that duplicated it is deleted. Only
    // interpreting the pairs stays here. The caller parses the
    // groups once per selector scan: parsing (and cloning the
    // cached parse) per candidate entity made `@e[hasitem=...]`
    // repeat identical work for every entity in the pool.
    // (stack, location, slot index within that location)
    let mut stacks: Vec<(&ItemStack, &str, i32)> = Vec::new();
    for (i, stack) in cand.inventory.iter().enumerate() {
        if let Some(stack) = stack {
            stacks.push((stack, "slot.inventory", i as i32));
            if i < 9 {
                stacks.push((stack, "slot.hotbar", i as i32));
            }
            if i == cand.selected_slot % 9 {
                stacks.push((
                    stack,
                    velors_core::equipment_slot::EquipmentSlot::MainHand
                        .bedrock_location_name(),
                    0,
                ));
            }
        }
    }
    for (i, stack) in cand.armor.iter().enumerate() {
        if let Some(stack) = stack {
            // Location spellings are the slot owner's
            // (`bedrock_location_name` via the armour-container
            // index); the aggregate `slot.armor` fallback names no
            // single slot and stays here.
            let location =
                velors_core::equipment_slot::EquipmentSlot::from_bedrock_armor_index(i)
                    .map(|slot| slot.bedrock_location_name())
                    .unwrap_or("slot.armor");
            stacks.push((stack, location, 0));
            stacks.push((stack, "slot.armor", i as i32));
        }
    }
    for stack in cand.offhand.iter().flatten() {
        stacks.push((
            stack,
            velors_core::equipment_slot::EquipmentSlot::OffHand.bedrock_location_name(),
            0,
        ));
    }
    // Normalised stack names once, not once per group per
    // stack (the filter below used to lower-case + normalise
    // every stack name again for every hasitem group).
    let normalized: Vec<String> = stacks
        .iter()
        .map(|(stack, _, _)| {
            velors_command::args::normalize(&stack.name.to_lowercase())
        })
        .collect();
    groups.iter().all(|pairs| {
        let mut item: Option<String> = None;
        let mut quantity: Option<IntRange> = None;
        let mut data: Option<i64> = None;
        let mut location: Option<String> = None;
        let mut slot: Option<IntRange> = None;
        for (key, val) in pairs {
            let val = val.as_str();
            {
                match key.as_str() {
                    "item" => {
                        item = Some(
                            velors_command::args::normalize(
                                &val.to_lowercase(),
                            ),
                        )
                    }
                    "quantity" => {
                        quantity = Some(
                            int_bounds_legacy(val)
                                .unwrap_or((Some(1), Some(0))),
                        )
                    }
                    "data" => data = velors_core::text::parse_java_long(val),
                    "location" => {
                        location = Some(val.to_lowercase())
                    }
                    "slot" => {
                        slot = Some(
                            int_bounds_legacy(val)
                                .unwrap_or((Some(1), Some(0))),
                        )
                    }
                    _ => {}
                }
            }
        }
        let Some(item) = item else { return false };
        // Without a location, count each physical stack once:
        // the inventory entries are the canonical copies (the
        // hotbar/mainhand/armor aliases would double-count).
        let total: i32 = stacks
            .iter()
            .zip(&normalized)
            .filter(|((stack, loc, index), name)| {
                *name == &item
                    && data.is_none_or(|d| {
                        d < 0 || i64::from(stack.meta) == d
                    })
                    && match &location {
                        Some(want) => loc == want,
                        None => matches!(
                            *loc,
                            "slot.inventory"
                                | "slot.armor"
                                | "slot.weapon.offhand"
                        ),
                    }
                    && slot
                        .is_none_or(|r| int_range_contains(r, *index))
            })
            .map(|((stack, _, _), _)| stack.count)
            .sum();
        match quantity {
            Some(range) => int_range_contains(range, total),
            None => total >= 1,
        }
    })
}

fn selector_filter(
    snap: &ContextSnapshot,
    sender_pos: Vec3,
    // References, not owned clones: EntityRef carries the
    // inventory/armor/tags/advancements vectors, and cloning
    // the whole @e/@a pool per selector token (often several
    // per command, and per /execute fork) dwarfed the filter
    // itself. Only the survivors after sort+limit are cloned
    // into the returned Vec below.
    candidates: Vec<&EntityRef>,
    sel: &Selector,
    rng: &mut Rng,
) -> Vec<EntityRef> {
    // The upstream velors-command record is authoritative:
    // Bedrock aliases (m=/r=/rm=/l=/lm=/rx*/ry*) were folded
    // into its fields by `velors_command::selector::from_bedrock`, and every
    // repeated arg (name=/tag=/type=/gamemode=/team=/family=)
    // must hold, not just the first.
    let velors_sel = sel.to_velors();
    // Non-finite x/y/z/dx/dy/dz fail closed: NaN volume
    // bounds compare false on both sides, so `x=NaN,dx=5`
    // matched everyone and `dx=NaN` matched half the world;
    // `x=-Infinity,dx=Infinity` likewise. A finite origin
    // past f32 range (x=1e300) casts to inf below and
    // breaks r=/c= ordering the same way `parse_coord`
    // rejects it. Junk still parses to None and is ignored.
    // The same holds for the distance/rotation ranges: a
    // huge digit string (`distance=..999...`, 400 digits)
    // is all `[0-9.]`, so the strict upstream parser reads
    // it successfully as an infinite upper bound and never
    // reaches the tolerant fold's non-finite guard --
    // `dist <= inf` then matched everyone. Enforce it here,
    // where the record is consumed, for every range field.
    if velors_sel
        .pos
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || !(*v as f32).is_finite())
        || velors_sel
            .delta
            .iter()
            .flatten()
            .any(|v| !v.is_finite())
        || [
            velors_sel.distance,
            velors_sel.x_rotation,
            velors_sel.y_rotation,
        ]
        .into_iter()
        .flatten()
        .any(|(lo, hi)| {
            lo.is_some_and(|v| !v.is_finite())
                || hi.is_some_and(|v| !v.is_finite())
        })
    {
        return Vec::new();
    }
    // Bedrock x/y/z without dx/dy/dz moves the search origin
    // used by r=/rm=/c= (Java distance= uses the executor
    // position instead, unless r=/rm= supplied the range).
    let origin = (
        velors_sel.pos[0].map_or(sender_pos.0, |v| v as f32),
        velors_sel.pos[1].map_or(sender_pos.1, |v| v as f32),
        velors_sel.pos[2].map_or(sender_pos.2, |v| v as f32),
    );
    let radius_origin =
        if sel.arg("r").is_some() || sel.arg("rm").is_some() {
            origin
        } else {
            sender_pos
        };
    // Bedrock-only args are fixed for the whole scan, so
    // prepare them once here: `family=` used to re-allocate
    // its inverted value and `hasitem=` re-parse its groups
    // for every candidate entity in the pool. Family names
    // are vocabulary (the `entity_families` table is all
    // lowercase), so fold the value once here like the
    // argument names `parse_selector` lowercases:
    // `family=Monster` matched nothing and
    // `family=!MONSTER` failed to exclude monsters, so
    // `/kill @e[family=!MONSTER]` killed them too.
    let families: Vec<(String, bool)> = sel
        .args_all("family")
        .map(|value| {
            let (want, neg) = inverted(value);
            (want.to_ascii_lowercase(), neg)
        })
        .collect();
    let hasitem_groups: Vec<Vec<Vec<(String, String)>>> = sel
        .args_all("hasitem")
        .map(velors_command::packrat::parse_bedrock_hasitem)
        .collect();
    // `entity_families` is a wide string match and the
    // candidate name splits the kind; each is consulted only
    // by specific args (`type=#tag` / `family=`, resp.
    // `name=`), so a plain @e/@a/@p scan must not pay for
    // either per candidate. When the flag is off the value
    // below is never read: the only readers are the
    // `type=#tag` arm, the `family=` loop, and the `name=`
    // loop, all empty in that case.
    let need_families = !families.is_empty()
        || velors_sel
            .types
            .iter()
            .any(|(want, _)| want.starts_with('#'));
    let need_name = !velors_sel.names.is_empty();
    let mut out: Vec<&EntityRef> = Vec::new();
    'cand: for cand in candidates {
        let cand_families: &[&str] = if need_families {
            entity_families(&cand.kind)
        } else {
            &[]
        };
        let cand_name = if !need_name {
            ""
        } else if cand.is_player {
            cand.name.as_str()
        } else {
            cand.custom_name.as_deref().unwrap_or_else(|| {
                cand.kind.rsplit(':').next().unwrap_or("")
            })
        };
        for (want, neg) in &velors_sel.names {
            if cand_name.eq_ignore_ascii_case(want) == *neg {
                continue 'cand;
            }
        }
        // tag= with empty value = has no tags.
        for (want, neg) in &velors_sel.tags {
            let has = if want.is_empty() {
                cand.tags.is_empty()
            } else {
                cand.tags.iter().any(|t| t == want)
            };
            if has == *neg {
                continue 'cand;
            }
        }
        // type= ids are upstream-normalised; type=#tag checks
        // the Bedrock family table (Java entity-type tags).
        for (want, neg) in &velors_sel.types {
            let is = match want.strip_prefix('#') {
                Some(tag) => cand_families.contains(
                    &tag.rsplit(':').next().unwrap_or(tag),
                ),
                None => cand.kind == *want,
            };
            if is == *neg {
                continue 'cand;
            }
        }
        // Bedrock family= / family=!x (no Velors field).
        for (want, neg) in &families {
            if cand_families.contains(&want.as_str()) == *neg {
                continue 'cand;
            }
        }
        // gamemode=/m= (canonical names upstream). Non-players
        // never match a positive gamemode.
        for (want, neg) in &velors_sel.gamemodes {
            let is = cand.is_player
                && gamemode_name(cand.gamemode) == want.as_str();
            if is == *neg {
                continue 'cand;
            }
        }
        if let Some(range) = velors_sel.distance {
            let dist =
                f64::from(dist2(cand.position, radius_origin).sqrt());
            if !double_range_contains(range, dist) {
                continue;
            }
        }
        if let Some(range) = velors_sel.level {
            let (level, _) =
                packets::xp_level_and_progress(cand.xp_total);
            if !int_range_contains(
                range,
                i32::try_from(level).unwrap_or(i32::MAX),
            ) {
                continue;
            }
        }
        if let Some(range) = velors_sel.x_rotation {
            if !double_range_contains(range, f64::from(cand.pitch)) {
                continue;
            }
        }
        if let Some(range) = velors_sel.y_rotation {
            if !double_range_contains(range, f64::from(cand.yaw)) {
                continue;
            }
        }
        // team= with empty name = no team.
        for (want, neg) in &velors_sel.teams {
            let is = if want.is_empty() {
                cand.team.is_none()
            } else {
                cand.team.as_deref() == Some(want.as_str())
            };
            if is == *neg {
                continue 'cand;
            }
        }
        for (objective, range) in &velors_sel.scores {
            let value = snap.score(objective, &cand.name);
            if !int_range_contains(*range, value) {
                continue 'cand;
            }
        }
        // advancements= against the stored per-player list
        // (names compared upstream-normalised on both sides;
        // non-players have none). Criteria have no stored
        // progress, so they collapse to granted/not-granted:
        // any true criterion needs the advancement, all-false
        // needs its absence. Previously converted but never
        // enforced, so advancements={x=true} matched everyone.
        for (id, cond) in &velors_sel.advancements {
            let has = cand.is_player
                && cand.advancements.iter().any(|stored| {
                    velors_command::args::normalize(
                        &stored.to_lowercase(),
                    ) == *id
                });
            let want = match cond {
                AdvCondition::Done(done) => *done,
                AdvCondition::Criteria(criteria) => {
                    criteria.iter().any(|(_, done)| *done)
                }
            };
            if has != want {
                continue 'cand;
            }
        }
        // nbt=/predicate= have no snapshot data to test
        // against. Fail closed on the positive form (matching
        // everyone made /kill @e[nbt={...}] kill everything);
        // the negated form cannot be disproven and passes.
        if velors_sel.nbt.iter().any(|(_, neg)| !neg)
            || velors_sel.predicates.iter().any(|(_, neg)| !neg)
        {
            continue;
        }
        // Bedrock hasitem= (no Velors field).
        for groups in &hasitem_groups {
            if !hasitem_matches(cand, groups) {
                continue 'cand;
            }
        }
        // x/y/z + dx/dy/dz volume (upstream pos/delta). A delta
        // without its axis origin measures from the executor
        // (vanilla getPosition defaults), not "no constraint".
        let pos = [cand.position.0, cand.position.1, cand.position.2];
        let sender = [sender_pos.0, sender_pos.1, sender_pos.2];
        for axis in 0..3 {
            if let Some(d) = velors_sel.delta[axis] {
                let o = velors_sel.pos[axis]
                    .unwrap_or_else(|| f64::from(sender[axis]));
                let (lo, hi) =
                    if d >= 0.0 { (o, o + d) } else { (o + d, o) };
                let v = f64::from(pos[axis]);
                if v < lo || v > hi {
                    continue 'cand;
                }
            }
        }
        out.push(cand);
    }
    // Distance key computed once per survivor, not twice per
    // sort comparison (the comparator form recomputed dist2
    // O(n log n) times on a large @e pool). Stable sort plus
    // the same partial_cmp/Equal fallback keeps tie order --
    // including the c<0 reverse flipping ties -- identical.
    fn sort_by_dist<'a>(
        out: Vec<&'a EntityRef>,
        at: Vec3,
        furthest: bool,
    ) -> Vec<&'a EntityRef> {
        let mut keyed: Vec<(f32, &EntityRef)> = out
            .into_iter()
            .map(|e| (dist2(e.position, at), e))
            .collect();
        keyed.sort_by(|a, b| {
            let ord = a
                .0
                .partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal);
            if furthest {
                ord.reverse()
            } else {
                ord
            }
        });
        keyed.into_iter().map(|(_, e)| e).collect()
    }
    // Bedrock c= count: positive = nearest N, negative =
    // furthest N (from the x/y/z origin). It overrides the
    // per-kind sort/limit defaults (@p[c=-1] is the furthest
    // player, not the nearest truncated to one first); an
    // explicit limit= still truncates afterwards.
    if let Some(c) = sel.arg("c").and_then(velors_core::text::parse_java_long) {
        if c == 0 {
            return Vec::new();
        }
        {
            let mut out = sort_by_dist(out, origin, false);
            if c < 0 {
                out.reverse();
            }
            // Truncate by the upstream record's limit (the `c=`
            // fold there already intersected repeated counts and
            // any explicit limit=), never re-apply the first `c=`
            // here: @e[c=5,c=2] is two, not five.
            out.truncate(velors_sel.limit);
            return out.into_iter().cloned().collect();
        }
    }
    // Sort/limit from the upstream velors-command record.
    let mut out = match velors_sel.sort {
        Sort::Nearest => sort_by_dist(out, sender_pos, false),
        Sort::Furthest => sort_by_dist(out, sender_pos, true),
        Sort::Random => {
            rng.shuffle(&mut out);
            out
        }
        Sort::Arbitrary => out,
    };
    // limit=0 is match-none (see `selector::from_bedrock`); every
    // kind now carries a real default limit, so always apply it.
    out.truncate(velors_sel.limit);
    out.into_iter().cloned().collect()
}

/// Resolve @s/@p/@a/@r/@e[...] or a player name to players
/// (Python resolve_targets).
pub fn resolve_targets(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    token: Option<&str>,
) -> Vec<EntityRef> {
    let mut rng = Rng(snap.random_seed ^ 0x7a9e);
    resolve_targets_rng(snap, sender, sender.position, token, &mut rng)
}

/// Does the selector positively name a non-player entity type?
/// Only that switches @r/@e target pools to all entities;
/// negated type=, type=#tag and family= filter the player pool
/// in `selector_filter` (the old first-type= string check sent
/// @a[type=!zombie] / @a[family=mob] to an empty pool).
fn positive_nonplayer_type(sel: &Selector) -> bool {
    sel.to_velors().types.iter().any(|(t, neg)| {
        !neg && t != "minecraft:player" && !t.starts_with('#')
    })
}

fn resolve_targets_rng(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    // Selector search origin (r=/rm=/c=/distance=, sorting).
    // Separate from `sender` (the executor, at its real
    // position): /execute `as` forks the executor and origin
    // without moving the execution position, and at/positioned
    // move the origin without changing the executor, so neither
    // sender.position nor the execution position alone is it.
    origin: Vec3,
    token: Option<&str>,
    rng: &mut Rng,
) -> Vec<EntityRef> {
    let token = match token {
        None => return vec![sender.clone()],
        Some(t) => t,
    };
    if token.starts_with('@') {
        let sel = parse_selector(token);
        return match sel.kind.as_str() {
            // @s, and Bedrock @initiator (the NPC/dialogue initiator;
            // outside dialogue it is the executor, like @s).
            "@s" | "@initiator" => {
                selector_filter(snap, origin, vec![sender], &sel, rng)
            }
            // Velors/Java @n: nearest entity (players included).
            "@n" => {
                let mut sel = sel;
                if sel.arg("sort").is_none() && sel.arg("c").is_none() {
                    sel.args.push(("sort".into(), "nearest".into()));
                }
                let pool: Vec<&EntityRef> = snap
                    .players
                    .iter()
                    .chain(snap.entities.iter())
                    .collect();
                // No truncate(1) here: selector_filter already
                // truncates by the record limit (1 by default,
                // replaced by an explicit c=/limit=), so
                // @n[c=2] / @n[limit=2] keep both targets.
                selector_filter(snap, origin, pool, &sel, rng)
            }
            "@p" => {
                let mut sel = sel;
                if sel.arg("sort").is_none() {
                    sel.args.push(("sort".into(), "nearest".into()));
                }
                // As @n: the record limit is the only truncation
                // (bare @p = 1, @p[c=2]/@p[limit=2] = 2 nearest,
                // @p[c=-2] = 2 furthest via the c= branch).
                selector_filter(snap, origin, snap.players.iter().collect(), &sel, rng)
            }
            "@r" => {
                // Bedrock @r[type=zombie] picks a random entity of
                // that type; plain @r is a random player.
                let base: Vec<&EntityRef> =
                    if !positive_nonplayer_type(&sel) {
                        snap.players.iter().collect()
                    } else {
                        snap.players
                            .iter()
                            .chain(snap.entities.iter())
                            .collect()
                    };
                // selector_filter already applied sort+limit
                // (bare @r = 1 random; explicit c=/limit= widens
                // it), so re-picking a single random entry here
                // silently discarded @r[c=2]/@r[limit=2].
                selector_filter(snap, origin, base, &sel, rng)
            }
            // @a is players-only and @e here is the player form
            // (resolve_entities is the all-entities form); a
            // positive non-player type= therefore matches
            // nothing, everything else filters the player pool.
            "@a" | "@e" => {
                if positive_nonplayer_type(&sel) {
                    Vec::new()
                } else {
                    selector_filter(snap, origin, snap.players.iter().collect(), &sel, rng)
                }
            }
            _ => Vec::new(),
        };
    }
    let exact: Vec<EntityRef> = snap
        .players
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(token))
        .cloned()
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    snap.players
        .iter()
        .find(|p| p.name.to_lowercase().starts_with(&token.to_lowercase()))
        .cloned()
        .into_iter()
        .collect()
}

/// Resolve a target to players AND summoned entities
/// (Python resolve_entities).
pub fn resolve_entities(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    token: &str,
) -> Vec<EntityRef> {
    let mut rng = Rng(snap.random_seed ^ 0x7a9e);
    resolve_entities_rng(snap, sender, sender.position, token, &mut rng)
}

fn resolve_entities_rng(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    origin: Vec3,
    token: &str,
    rng: &mut Rng,
) -> Vec<EntityRef> {
    if token.starts_with('@') {
        let sel = parse_selector(token);
        if sel.kind == "@e" {
            // No first-type= pool pre-filter: it cannot express
            // repeated type= args or type=#tag (it searched for a
            // literal "minecraft:#undead" kind, emptying the pool
            // before selector_filter's family-table tag check ran).
            // selector_filter enforces every type= (positive,
            // negated and #tag) against the full @e pool.
            let pool: Vec<&EntityRef> = snap
                .players
                .iter()
                .chain(snap.entities.iter())
                .collect();
            return selector_filter(snap, origin, pool, &sel, rng);
        }
    }
    resolve_targets_rng(snap, sender, origin, Some(token), rng)
}

// ---------------------------------------------------------------------------
// Executor
// ---------------------------------------------------------------------------

/// Run one command line against a context. Mirrors Python
/// execute_command: namespace prefixes, aliases, permission check,
/// recursion depth cap; never panics on bad input.
pub fn execute_command(ctx: &mut dyn CommandContext, command_line: &str) -> CommandResult {
    let snap = ctx.snapshot();
    let mut exec = Exec {
        rng: Rng(snap.random_seed ^ (snap.command_count.wrapping_mul(0x2545F491))),
        snap,
        sel_pos: None,
    };
    let sender_id = exec.snap.sender_id;
    exec.run(ctx, command_line, sender_id, None, None, None, false, None, None, 0)
}

struct Exec {
    snap: ContextSnapshot,
    rng: Rng,
    /// Selector search origin for the command currently running
    /// (Bedrock r=/rm=/c= and nearest/furthest sorting), when an
    /// /execute context set it. This is NOT the execution
    /// position used for ~ coordinates: `execute as @a ...`
    /// forks the executor (and with it the selector origin, so
    /// a following `at @e[r=6]` is measured from each player)
    /// while the execution position stays where it was until
    /// at/positioned moves it. `None` = the sender's position.
    sel_pos: Option<Vec3>,
}

impl Exec {
    fn sender(&self, sender_id: u64, at_pos: Option<Vec3>) -> EntityRef {
        let mut sender = self
            .snap
            .players
            .iter()
            .chain(self.snap.entities.iter())
            .find(|e| e.id == sender_id)
            .cloned()
            // Unknown executor id keeps its own id (never the
            // first player; see ContextSnapshot::sender), so
            // player-only defaults such as `/xp <amount>`
            // see a non-player executor and fail honestly.
            .unwrap_or_else(|| EntityRef::new_player(sender_id, "Player", (0.0, 0.0, 0.0)));
        if let Some(pos) = at_pos {
            sender.position = pos;
        }
        sender
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        ctx: &mut dyn CommandContext,
        command_line: &str,
        sender_id: u64,
        at_pos: Option<Vec3>,
        dim_override: Option<i32>,
        rotation: Option<(f32, f32)>,
        anchor_eyes: bool,
        // Permission of the original command source. /execute
        // changes the executor (@s) but not the permission level,
        // so `execute as @e[type=zombie] run kill @s` is allowed
        // for an operator even though the zombie is not op.
        perm_op: Option<bool>,
        // Selector origin from the /execute context (see
        // Exec::sel_pos); `at_pos` remains the execution
        // position for ~ coordinates.
        sel_pos: Option<Vec3>,
        depth: u32,
    ) -> CommandResult {
        let line = command_line.trim().trim_start_matches('/').trim();
        if line.is_empty() {
            return CommandResult::err("Unknown command. Type /help");
        }
        let parts = tokenize_command(line);
        // Dispatch head owned by velors_gameplay::commands
        // (namespace whitelist, normalisation, alias resolution).
        let Some(dispatch_name) =
            velors_gameplay::commands::bedrock_dispatch_name(&parts[0])
        else {
            return CommandResult::err(format!("Unknown command: {}", parts[0]));
        };
        let raw_name = dispatch_name.typed;
        let name = dispatch_name.canonical;
        let def = match command_def(&name) {
            Some(d) => d,
            None => {
                // Did-you-mean through upstream suggest_resources
                // (bedrock_suggest_resources) over command ids.
                let ids: Vec<String> = COMMAND_DEFS
                    .iter()
                    .flat_map(|def| {
                        std::iter::once(def.0).chain(def.3.iter().copied())
                    })
                    .map(|name| format!("minecraft:{name}"))
                    .collect();
                let suggestions =
                    velors_command::args::bedrock_suggest_resources(
                        &ids, &raw_name,
                    );
                return CommandResult::err(match suggestions.first() {
                    Some(suggestion) => format!(
                        "Unknown command: {}. Did you mean /{}? Type /help",
                        parts[0],
                        suggestion
                            .strip_prefix("minecraft:")
                            .unwrap_or(suggestion)
                    ),
                    None => format!(
                        "Unknown command: {}. Type /help",
                        parts[0]
                    ),
                });
            }
        };
        let mut sender = self.sender(sender_id, at_pos);
        if let Some((yaw, pitch)) = rotation {
            sender.yaw = yaw;
            sender.pitch = pitch;
        }
        let perm_op = perm_op.unwrap_or(sender.op);
        if let Err(refusal) =
            velors_gameplay::commands::bedrock_dispatch_gate(def.2, perm_op, depth)
        {
            return CommandResult::err(refusal.message());
        }
        let args: Vec<String> = parts[1..].to_vec();
        let dim = dim_override.unwrap_or(sender.dimension);
        let prev_sel_pos = std::mem::replace(&mut self.sel_pos, sel_pos);
        let result = self.dispatch(ctx, &name, &args, line, &sender, dim, dim_override, anchor_eyes, perm_op, depth);
        self.sel_pos = prev_sel_pos;
        result
    }

    // -- helpers -----------------------------------------------------------

    /// Executor at its real position, for selector resolution:
    /// `sender.position` carries the execution position (for ~
    /// coordinates), which /execute at/positioned move away
    /// from the executor, so @s must not be tested/returned at
    /// that position. The search origin is passed separately
    /// (Exec::sel_pos, falling back to the execution position).
    fn real_sender(&self, sender: &EntityRef) -> EntityRef {
        let mut real = self
            .snap
            .players
            .iter()
            .chain(self.snap.entities.iter())
            .find(|e| e.id == sender.id)
            .cloned()
            .unwrap_or_else(|| sender.clone());
        // Context rotation/dimension still apply to @s.
        real.yaw = sender.yaw;
        real.pitch = sender.pitch;
        real.dimension = sender.dimension;
        real
    }
    fn targets(&mut self, sender: &EntityRef, token: Option<&str>) -> Vec<EntityRef> {
        let origin = self.sel_pos.unwrap_or(sender.position);
        let sender = self.real_sender(sender);
        resolve_targets_rng(&self.snap, &sender, origin, token, &mut self.rng)
    }
    fn entities(&mut self, sender: &EntityRef, token: &str) -> Vec<EntityRef> {
        let origin = self.sel_pos.unwrap_or(sender.position);
        let sender = self.real_sender(sender);
        resolve_entities_rng(&self.snap, &sender, origin, token, &mut self.rng)
    }
    /// Position arguments in an execution context: absolute,
    /// ~relative to the context position, or ^local (left/up/
    /// forward from the context rotation, measured from the
    /// feet or, when `anchor_eyes`, the eyes). Vanilla forbids
    /// mixing ^ with absolute/~ in one position.
    fn pos_args_anchor(
        &self,
        sender: &EntityRef,
        anchor_eyes: bool,
        args: &[String],
        index: usize,
        integer: bool,
    ) -> Option<Vec3> {
        if args.len() < index + 3 {
            return None;
        }
        let tokens = &args[index..index + 3];
        let local = tokens.iter().filter(|t| t.starts_with('^')).count();
        // f64 until the final cast, like upstream: the integer
        // (block) floor must see the unrounded position.
        let mut coords = if local == 3 {
            let mut offsets = [0f64; 3];
            for (i, token) in tokens.iter().enumerate() {
                let rest = &token[1..];
                offsets[i] = if rest.is_empty() {
                    0.0
                } else {
                    velors_command::args::java_parse_double(rest)?
                };
            }
            // Upstream LocalCoordinates.apply (Mth table trig,
            // f64 offset grouping), not hand-rolled f32 libm
            // trig: libm cos(-90deg) is -4.4e-8, so
            // `rotated -90 run tp @s ^ ^ ^2` from z=0.5 landed
            // at z=0.4999999 (and a ^ block position on an
            // integer boundary floored into the wrong block).
            // The table gives exact cardinal basis vectors.
            // `sender.position` is the execution position:
            // `as`/`rotated as` change executor/rotation only,
            // `at`/`positioned` move it (see ExecCtx::sel_pos
            // for the separate selector origin).
            let eye = if anchor_eyes {
                f64::from(eye_height(sender))
            } else {
                0.0
            };
            Coordinates::Local(offsets).position(
                [
                    f64::from(sender.position.0),
                    f64::from(sender.position.1) + eye,
                    f64::from(sender.position.2),
                ],
                [sender.yaw, sender.pitch],
            )
        } else if local == 0 {
            let base =
                [sender.position.0, sender.position.1, sender.position.2];
            let mut coords = [0f64; 3];
            for i in 0..3 {
                coords[i] = f64::from(velors_command::args::bedrock_coord(&tokens[i], base[i])?);
            }
            coords
        } else {
            return None;
        };
        if integer {
            for coord in &mut coords {
                *coord = coord.floor();
            }
        }
        // The ^local path bypasses parse_coord: reject
        // NaN/Infinity offsets (and f32 overflow) here too,
        // so no caller receives a non-finite position.
        let pos = (coords[0] as f32, coords[1] as f32, coords[2] as f32);
        if pos.0.is_finite() && pos.1.is_finite() && pos.2.is_finite() {
            Some(pos)
        } else {
            None
        }
    }
    fn online_by_name(&self, name: &str) -> Option<&EntityRef> {
        self.snap
            .players
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }
    /// Mutate the local snapshot copy of a player (so later
    /// execute-subcommands see it; the server applies the effect).
    fn update_player<F: FnOnce(&mut EntityRef)>(&mut self, id: u64, f: F) {
        if let Some(p) = self.snap.players.iter_mut().find(|p| p.id == id) {
            f(p);
        }
    }
}

/// Inclusive block count of the region between two corners
/// (either order). Spans are computed in i128 and the result
/// saturates at `i64::MAX`: extreme corners (e.g. relative
/// `~-2000000000` to `~2000000000` on every axis) used to
/// overflow the i32 span subtraction in clone/structure/
/// execute-blocks and the i64 product in fill/fillbiome/
/// testforblocks, panicking in debug builds and wrapping
/// past the 32768 cap into a near-endless region loop in
/// release builds.
fn region_volume(a: BlockPos, b: BlockPos) -> i64 {
    let span = |x: i32, y: i32| (i128::from(y) - i128::from(x)).abs() + 1;
    let volume = span(a.0, b.0) * span(a.1, b.1) * span(a.2, b.2);
    i64::try_from(volume).unwrap_or(i64::MAX)
}

/// Bounds of the region `lo..=hi` shifted so `origin` lands on
/// `dest`, or `None` when any shifted block would fall outside
/// the i32 block-position range. A destination at `i32::MAX`
/// with a multi-block region used to overflow the i32
/// destination arithmetic in clone/testforblocks/execute-blocks
/// (panic in debug, wrap to the opposite edge of the world --
/// and clone actually wrote there -- in release), even though
/// the source region itself passed the 32768 volume cap.
/// Callers reject `None` before reading or writing any block;
/// once this returns `Some`, every shifted position fits i32.
fn shifted_region_bounds(
    dest: BlockPos,
    origin: BlockPos,
    lo: BlockPos,
    hi: BlockPos,
) -> Option<(BlockPos, BlockPos)> {
    let axis = |d: i32, o: i32, l: i32, h: i32| -> Option<(i32, i32)> {
        let shifted_lo = i64::from(d) + i64::from(l) - i64::from(o);
        let shifted_hi = i64::from(d) + i64::from(h) - i64::from(o);
        if shifted_lo < i64::from(i32::MIN)
            || shifted_hi > i64::from(i32::MAX)
        {
            None
        } else {
            Some((shifted_lo as i32, shifted_hi as i32))
        }
    };
    let (x_lo, x_hi) = axis(dest.0, origin.0, lo.0, hi.0)?;
    let (y_lo, y_hi) = axis(dest.1, origin.1, lo.1, hi.1)?;
    let (z_lo, z_hi) = axis(dest.2, origin.2, lo.2, hi.2)?;
    Some(((x_lo, y_lo, z_lo), (x_hi, y_hi, z_hi)))
}

fn err(message: impl Into<String>) -> CommandResult {
    CommandResult::err(message)
}
fn ok(message: impl Into<String>) -> CommandResult {
    CommandResult::ok(message)
}
fn ok_fx(message: impl Into<String>, effects: Vec<Effect>) -> CommandResult {
    CommandResult::ok(message).with_effects(effects)
}
fn ids(targets: &[EntityRef]) -> Vec<u64> {
    targets.iter().map(|t| t.id).collect()
}
/// Eye height above the feet for `anchored eyes` / `facing
/// entity ... eyes`. Players are exact (1.62); the snapshot
/// carries no entity dimensions, so mobs use their vanilla
/// values for the common kinds and 1.62 otherwise.
fn eye_height(entity: &EntityRef) -> f32 {
    if entity.is_player {
        return 1.62;
    }
    match entity.kind.rsplit(':').next().unwrap_or("") {
        "zombie" | "husk" | "drowned" | "skeleton" | "stray"
        | "wither_skeleton" | "pillager" | "vindicator" | "evoker"
        | "witch" | "villager" | "wandering_trader" => 1.74,
        "creeper" => 1.7,
        "enderman" => 2.55,
        "spider" | "cave_spider" => 0.65,
        "pig" | "cow" | "sheep" | "wolf" | "cat" => 0.9,
        "chicken" => 0.7,
        _ => 1.62,
    }
}

fn entity_word(n: usize) -> &'static str {
    if n == 1 {
        "entity"
    } else {
        "entities"
    }
}


/// One /execute execution context: who runs the command, where,
/// in which dimension, facing which way, anchored at feet/eyes.
#[derive(Clone, Copy)]
struct ExecCtx {
    executor: u64,
    pos: Vec3,
    /// Selector search origin: follows the executor on `as`
    /// and the execution position on at/positioned/align/in
    /// (whichever moved last), unlike `pos`, which `as` does
    /// not move. See Exec::sel_pos.
    sel_pos: Vec3,
    dim: i32,
    yaw: f32,
    pitch: f32,
    anchor_eyes: bool,
}

// The /execute subcommand/condition word sets live in
// velors_command::tree_execute (derived from the registered
// Velors tree); no local duplicate list here.

/// Yaw/pitch looking from `origin` at `target` (Minecraft
/// convention: yaw 0 = south, pitch positive = down).
fn facing_rotation(origin: Vec3, target: Vec3) -> (f32, f32) {
    let (dx, dy, dz) = (
        target.0 - origin.0,
        target.1 - origin.1,
        target.2 - origin.2,
    );
    let yaw = (-dx).atan2(dz).to_degrees();
    let pitch = (-dy).atan2((dx * dx + dz * dz).sqrt()).to_degrees();
    (yaw, pitch)
}

/// Does the block at `pos` match `name` plus every specified
/// state? Unspecified states match anything (vanilla block
/// predicate), unlike an exact runtime-id comparison.
fn block_matches(
    ctx: &mut dyn CommandContext,
    pos: BlockPos,
    dim: i32,
    name: &str,
    states: &[(String, String)],
) -> bool {
    if ctx.block_name(pos, dim) != name {
        return false;
    }
    if states.is_empty() {
        return true;
    }
    let runtime = ctx.block_runtime(pos, dim);
    let reg = registry();
    let Some((block, idx)) = reg.by_hash.get(&runtime) else {
        return runtime == block_runtime_for(name, states);
    };
    let Some(def) = reg.blocks.get(block) else {
        return runtime == block_runtime_for(name, states);
    };
    let direction = |value: &str| -> Option<i64> {
        Some(match value {
            "down" => 0,
            "up" => 1,
            "north" => 2,
            "south" => 3,
            "west" => 4,
            "east" => 5,
            _ => return None,
        })
    };
    states.iter().all(|(key, want)| {
        let stripped = key.strip_prefix("minecraft:").unwrap_or(key);
        let prefixed = format!("minecraft:{}", stripped);
        let Some(i) = def
            .state_keys
            .iter()
            .position(|k| k == key || k == stripped || *k == prefixed)
        else {
            return false;
        };
        match &def.states[*idx][i] {
            StateValue::Int(actual) => {
                let want_int = velors_core::text::parse_java_long(want)
                    .or(match want.as_str() {
                        "true" => Some(1),
                        "false" => Some(0),
                        _ => direction(want),
                    });
                want_int == Some(*actual)
            }
            StateValue::Str(actual) => {
                want == actual
                    || velors_core::text::parse_java_long(want).is_some_and(|dir| {
                        direction(actual) == Some(dir)
                    })
            }
        }
    })
}

#[derive(Clone, Copy)]
struct Call<'a> {
    args: &'a [String],
    line: &'a str,
    sender: &'a EntityRef,
    dim: i32,
    dim_override: Option<i32>,
    /// /execute anchored eyes: ^ coordinates start at eye level.
    anchor_eyes: bool,
    /// Permission of the original command source (see Exec::run).
    perm_op: bool,
    depth: u32,
}

impl Exec {
    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &mut self,
        ctx: &mut dyn CommandContext,
        name: &str,
        args: &[String],
        line: &str,
        sender: &EntityRef,
        dim: i32,
        dim_override: Option<i32>,
        anchor_eyes: bool,
        perm_op: bool,
        depth: u32,
    ) -> CommandResult {
        let c = Call {
            args,
            line,
            sender,
            dim,
            dim_override,
            anchor_eyes,
            perm_op,
            depth,
        };
        // No-argument commands must not silently swallow
        // trailing junk and still claim success (e.g.
        // `/stop now` stopping, `/restart now` restarting):
        // /seed is gated by the vanilla tree below, the rest by
        // the tree_extra gate; /save-all keeps its one Java
        // `flush` token, handled in its arm below.
        // Syntax owner: velors-command tree_extra (single owner;
        // the handlers below keep only semantics). A line the tree
        // does not parse to this command's id never reaches them.
        if matches!(
            name,
            "kick"
                | "spectate"
                | "publish"
                | "debug"
                | "jfr"
                // Bedrock alias of /jfr, same tree_extra shape.
                | "perf"
                | "ban"
                | "ban-ip"
                | "banlist"
                | "op"
                | "deop"
                | "pardon"
                | "pardon-ip"
                | "save-all"
                | "save-off"
                | "save-on"
                | "stop"
                | "setidletimeout"
                | "transfer"
                | "whitelist"
                // Bedrock name for the same store/handler.
                | "allowlist"
                | "tps"
                | "mspt"
                // Velors supervised dedicated; syntax owned by
                // tree_extra like /stop (no arguments).
                | "restart"
        ) && velors_command::tree_extra::bedrock_command_id(
            if name == "allowlist" { "whitelist" } else { name },
            args,
        )
        .is_none()
        {
            return err(match name {
                "kick" => "Usage: /kick <player> [reason]".to_string(),
                "spectate" => "Usage: /spectate [target]".to_string(),
                "publish" => "Usage: /publish [allowCommands] [port]".to_string(),
                "debug" | "jfr" | "perf" => format!("Usage: /{} <start|stop|report>", name),
                "ban" => "Usage: /ban <player> [reason]".to_string(),
                "ban-ip" => "Usage: /ban-ip <address> [reason]".to_string(),
                "banlist" => "Usage: /banlist [players|ips]".to_string(),
                "op" => "Usage: /op <player>".to_string(),
                "deop" => "Usage: /deop <player>".to_string(),
                "pardon" => "Usage: /pardon <player>".to_string(),
                "pardon-ip" => "Usage: /pardon-ip <address>".to_string(),
                "save-all" => "Usage: /save-all [flush]".to_string(),
                "setidletimeout" => "Usage: /setidletimeout <minutes>".to_string(),
                "transfer" => "Usage: /transfer <address> [port] [player]".to_string(),
                "whitelist" | "allowlist" => format!(
                    "Usage: /{name} <on|off|list|reload> or /{name} <add|remove> <player>"
                ),
                _ => format!("Usage: /{} (no arguments)", name),
            });
        }
        // Syntax owner: velors-command vanilla (single owner;
        // the handlers below keep only semantics). A line the
        // harmonized vanilla tree does not parse to this command's
        // id never reaches them.
        if matches!(
            name,
            "gamemode"
                | "weather"
                | "kill"
                | "say"
                | "me"
                | "spawnpoint"
                | "setworldspawn"
                | "difficulty"
                | "list"
                | "defaultgamemode"
                | "seed"
                | "msg"
                | "help"
                | "give"
                | "tp"
                | "time"
                | "effect"
                | "enchant"
                | "summon"
                | "setblock"
                | "fill"
                | "clone"
                | "xp"
                | "gamerule"
                | "clear"
                | "locate"
                | "tellraw"
                | "title"
                | "titleraw"
                | "advancement"
                | "version"
        ) && velors_command::vanilla::bedrock_command_id(name, args).is_none()
        {
            // `strict` is a Java-only fill/setblock mode: the
            // Bedrock gate rejects it, and the reply must say
            // why instead of a bare usage line (never faked as
            // replace; see COMMAND_STATUS setblock/fill). Only
            // the mode position counts (after the optional
            // Bedrock [states] token): a block/filter token
            // spelled `strict` is an unknown block, not a mode.
            let strict_mode = match name {
                "setblock" => args.get(
                    if args.get(4).is_some_and(|a| a.starts_with('[')) {
                        5
                    } else {
                        4
                    },
                ),
                "fill" => args.get(
                    if args.get(7).is_some_and(|a| a.starts_with('[')) {
                        8
                    } else {
                        7
                    },
                ),
                _ => None,
            };
            if strict_mode
                .is_some_and(|a| a.eq_ignore_ascii_case("strict"))
            {
                return err(format!(
                    "The strict mode is Java-only and not a Bedrock /{name} mode"
                ));
            }
            return err(match name {
                "gamemode" => "Usage: /gamemode <mode> [player]".to_string(),
                "weather" => "Usage: /weather <clear|rain|thunder> [duration]".to_string(),
                "kill" => "Usage: /kill [target]".to_string(),
                "say" => "Usage: /say <message>".to_string(),
                "me" => "Usage: /me <action>".to_string(),
                "spawnpoint" => "Usage: /spawnpoint [player] [x y z]".to_string(),
                "setworldspawn" => "Usage: /setworldspawn [x y z]".to_string(),
                "difficulty" => {
                    "Usage: /difficulty [peaceful|easy|normal|hard]".to_string()
                }
                "list" => "Usage: /list".to_string(),
                "defaultgamemode" => "Usage: /defaultgamemode <gamemode>".to_string(),
                "msg" => "Usage: /msg <player> <message>".to_string(),
                "help" => "Usage: /help [page|command]".to_string(),
                "give" => {
                    "Usage: /give <player> <item> [amount] [data] [components]".to_string()
                }
                "tp" => "Usage: /tp <victim> <destination>".to_string(),
                "time" => "Usage: /time <set|add|query> ...".to_string(),
                "effect" => "Usage: /effect <player> <effect> [seconds] [amplifier] [hideParticles] or /effect <player> clear [effect]".to_string(),
                "enchant" => "Usage: /enchant <player> <enchantment> [level]".to_string(),
                "summon" => {
                    "Usage: /summon <entity> [spawnPos] [spawnEvent] [nameTag]".to_string()
                }
                "setblock" => {
                    "Usage: /setblock <x> <y> <z> <block> [states] [replace|destroy|keep]"
                        .to_string()
                }
                "fill" => "Usage: /fill <from> <to> <block> [states] [mode] [filter] [filterStates]".to_string(),
                "clone" => "Usage: /clone <begin> <end> <destination> [replace|masked|filtered <block>] [move|force|normal]".to_string(),
                "xp" => "Usage: /xp <amount>[L] [player]".to_string(),
                "gamerule" => "Usage: /gamerule <rule> [value]".to_string(),
                "clear" => "Usage: /clear [player] [item] [data] [maxCount]".to_string(),
                "locate" => "Usage: /locate <structure|biome|poi> <name>".to_string(),
                "tellraw" => "Usage: /tellraw <player> <json>".to_string(),
                "title" | "titleraw" => {
                    format!("Usage: /{name} <player> <clear|reset|title|subtitle|actionbar|times> [text]")
                }
                "advancement" => {
                    "Usage: /advancement <grant|revoke|test> <player> [advancement|everything]"
                        .to_string()
                }
                "version" => "Usage: /version [plugin]".to_string(),
                _ => format!("Usage: /{} (no arguments)", name),
            });
        }
        match name {
            "gamemode" => self.cmd_gamemode(ctx, &c),
            "give" => self.cmd_give(ctx, &c),
            "tp" => self.cmd_tp(ctx, &c),
            "dimension" => self.cmd_dimension(ctx, &c),
            "time" => self.cmd_time(ctx, &c),
            "weather" => self.cmd_weather(ctx, &c),
            "kill" => self.cmd_kill(ctx, &c),
            "clear" => self.cmd_clear(ctx, &c),
            "say" => self.cmd_say(ctx, &c),
            "me" => self.cmd_me(ctx, &c),
            "help" => self.cmd_help(ctx, &c),
            "spawnpoint" => self.cmd_spawnpoint(ctx, &c),
            "setworldspawn" => self.cmd_setworldspawn(ctx, &c),
            "difficulty" => self.cmd_difficulty(ctx, &c),
            "gamerule" => self.cmd_gamerule(ctx, &c),
            "list" => self.cmd_list(ctx, &c),
            "ban" => self.cmd_ban(ctx, &c),
            "ban-ip" => self.cmd_ban_ip(ctx, &c),
            "pardon" => self.cmd_pardon(ctx, &c),
            "pardon-ip" => self.cmd_pardon_ip(ctx, &c),
            "banlist" => self.cmd_banlist(ctx, &c),
            "kick" => self.cmd_kick(ctx, &c),
            "op" => self.cmd_op(ctx, &c, true),
            "deop" => self.cmd_op(ctx, &c, false),
            "whitelist" => self.cmd_whitelist(ctx, &c),
            "defaultgamemode" => self.cmd_defaultgamemode(ctx, &c),
            "seed" => ok(format!("Seed: [{}]", self.snap.seed)),
            "setidletimeout" => self.cmd_setidletimeout(ctx, &c),
            "setblock" => self.cmd_setblock(ctx, &c),
            "fill" => self.cmd_fill(ctx, &c),
            "clone" => self.cmd_clone(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_fillbiome keeps only semantics).
            "fillbiome" => {
                // Bedrock biome tokens may be typed in any case
                // (the shared resolver lower-cases), but the
                // gate's Id argument is lowercase-only, so
                // `MINECRAFT:HELL` died as a usage error before
                // the handler. Lower-case only the biome token
                // for the gate; the handler still resolves the
                // original. A foreign/repeated namespace is not
                // a gate Id at all: the resolver owns that
                // reply ("Unknown biome"), not a usage line.
                let gate_line = if args.len() == 7 {
                    format!(
                        "fillbiome {} {}",
                        args[..6].join(" "),
                        args[6].to_lowercase()
                    )
                } else {
                    line.to_string()
                };
                match velors_command::tree_world::command_id(&gate_line) {
                    Some("fillbiome") => self.cmd_fillbiome(ctx, &c),
                    _ if args.len() == 7
                        && resolve_biome_name(&args[6]).is_none() =>
                    {
                        err(format!("Unknown biome: {}", args[6]))
                    }
                    _ => err("Usage: /fillbiome <from> <to> <biome>"),
                }
            }
            "locate" => self.cmd_locate(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_place keeps only semantics).
            "place" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("place") => self.cmd_place(ctx, &c),
                _ => err("Usage: /place <structure|feature|template|jigsaw> <name> [pos]"),
            },
            "summon" => self.cmd_summon(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_damage keeps only semantics).
            "damage" => match velors_command::tree_world::command_id(line) {
                Some("damage") => self.cmd_damage(ctx, &c),
                _ => err("Usage: /damage <target> <amount> [cause] or /damage <target> <amount> <cause> entity <damager>"),
            },
            "effect" => self.cmd_effect(ctx, &c),
            "enchant" => self.cmd_enchant(ctx, &c),
            "xp" => self.cmd_xp(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_attribute keeps only semantics).
            "attribute" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("attribute.") => {
                    self.cmd_attribute(ctx, &c)
                }
                _ => err("Usage: /attribute <target> <attribute> [get|base|modifier] ..."),
            },
            // Syntax owner: velors-command tree_misc (single
            // owner; the cmd_* handlers below keep only semantics).
            "item" => match velors_command::tree_misc::command_id(line) {
                Some(id) if id.starts_with("item") => self.cmd_item(ctx, &c),
                _ => err("Usage: /item <replace|modify> <target> <slot> ..."),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_loot keeps only semantics).
            "loot" => {
                // As fillbiome above: `roll_loot` lower-cases
                // the table id (Bedrock tokens may be any
                // case), but the gate's Id argument is
                // lowercase-only, so `MINECRAFT:CHESTS/...`
                // died as a usage error. Lower-case only the
                // id-form table token for the gate (an inline
                // SNBT table keeps its case and the original
                // line); the handler still reads the original.
                // An unknown table that is not a gate Id at all
                // (repeated namespace) gets the handler's
                // "Unknown loot table" reply, never a usage
                // line -- and never an effect, since the
                // handler rolls before it gives/spawns.
                let table_at = args
                    .iter()
                    .position(|a| a.eq_ignore_ascii_case("loot"))
                    .map(|i| i + 1)
                    .filter(|&i| i < args.len());
                let gate_line = match table_at {
                    Some(i)
                        if !args[i].trim_start().starts_with('{')
                            && args.iter().all(|a| {
                                !a.chars().any(char::is_whitespace)
                            }) =>
                    {
                        let mut gate_args = args.to_vec();
                        gate_args[i] = gate_args[i].to_lowercase();
                        format!("loot {}", gate_args.join(" "))
                    }
                    _ => line.to_string(),
                };
                let unknown_table = table_at.is_some_and(|i| {
                    i + 1 == args.len()
                        && !args[i].trim_start().starts_with('{')
                        && {
                            let norm = args[i].trim().to_lowercase();
                            crate::structures::loot_definition_key(&norm)
                                .is_none()
                                && crate::structures::loot_table_def(
                                    norm.strip_prefix("minecraft:")
                                        .unwrap_or(&norm),
                                )
                                .is_none()
                        }
                });
                match velors_command::tree_world::command_id(&gate_line) {
                    Some(id) if id.starts_with("loot.") => {
                        self.cmd_loot(ctx, &c)
                    }
                    _ if unknown_table => self.cmd_loot(ctx, &c),
                    _ => err("Usage: /loot give <player> loot <table> or /loot spawn <x> <y> <z> loot <table>"),
                }
            }
            "msg" => self.cmd_msg(ctx, &c),
            "teammsg" => match velors_command::tree_misc::command_id(line) {
                Some("teammsg") => self.cmd_teammsg(ctx, &c),
                _ => err("Usage: /teammsg <message>"),
            },
            "tellraw" => self.cmd_tellraw(ctx, &c),
            "title" => self.cmd_title(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_playsound keeps only semantics).
            "playsound" => match velors_command::tree_world::command_id(line) {
                Some("playsound") => self.cmd_playsound(ctx, &c),
                _ => err("Usage: /playsound <sound> [player] [position] [volume] [pitch] [minimumVolume]"),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_stopsound keeps only semantics).
            "stopsound" => match velors_command::tree_world::command_id(line) {
                Some("stopsound") => self.cmd_stopsound(ctx, &c),
                _ => err("Usage: /stopsound <player> [sound]"),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_particle keeps only semantics).
            "particle" => match velors_command::tree_world::command_id(line) {
                Some("particle") => self.cmd_particle(ctx, &c),
                // A tail after <position> is the Bedrock Molang
                // variable form, which the gate tree does not
                // parse; the handler owns that reply ("Molang
                // variables are not implemented", no effect),
                // not a bare usage line. An SNBT-options name
                // (`dust{...}`) stays gate-refused: the handler
                // would qualify it into a bogus particle name.
                _ if args.len() >= 5 && !args[0].contains('{') => {
                    self.cmd_particle(ctx, &c)
                }
                _ => err("Usage: /particle <particle> <position> [variable...]"),
            },
            // Syntax owner: velors-command tree_data (single
            // owner; cmd_tag keeps only semantics).
            "tag" => match velors_command::tree_data::command_id(line) {
                Some(id) if id.starts_with("tag.") => self.cmd_tag(ctx, &c),
                _ => err("Usage: /tag <target> <add|remove|list> [name]"),
            },
            // Syntax + game-master nodes owned by tree_misc:
            // bare value/roll are public, the named sequence and
            // reset need op (the definition level cannot say so).
            "random" => match velors_command::tree_misc::random_command_id(
                line, c.perm_op,
            ) {
                Some(id) if id.starts_with("random.") => {
                    self.cmd_random(ctx, &c)
                }
                _ => err("Usage: /random <value|roll|reset> <range> [sequence]"),
            },
            "spectate" => self.cmd_spectate(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_spreadplayers keeps only semantics).
            "spreadplayers" => match velors_command::tree_world::command_id(line) {
                Some("spreadplayers") => self.cmd_spreadplayers(ctx, &c),
                _ => err("Usage: /spreadplayers <x> <z> <spreadDistance> <maxRange> <respectTeams> <targets>"),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_ride keeps only semantics).
            "ride" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("ride.") => self.cmd_ride(ctx, &c),
                _ => err("Usage: /ride <target> <mount|dismount> [vehicle]"),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_rotate keeps only semantics).
            "rotate" => match velors_command::tree_world::command_id(line) {
                Some("rotate") => self.cmd_rotate(ctx, &c),
                _ => err("Usage: /rotate <target> <yaw> <pitch> or /rotate <target> facing <entity <entity> [eyes|feet]|<x> <y> <z>>"),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_swing keeps only semantics).
            "swing" => match velors_command::tree_world::command_id(line) {
                Some("swing") => self.cmd_swing(ctx, &c),
                _ => err("Usage: /swing [targets] [mainhand|offhand]"),
            },
            "transfer" => self.cmd_transfer(ctx, &c),
            "clearspawnpoint" => self.cmd_clearspawnpoint(ctx, &c),
            "daylock" => self.cmd_daylock(ctx, &c),
            "titleraw" => self.cmd_title(ctx, &c),
            "testfor" => self.cmd_testfor(ctx, &c),
            "testforblock" => self.cmd_testforblock(ctx, &c),
            "replaceitem" => self.cmd_replaceitem(ctx, &c),
            "tickingarea" => self.cmd_tickingarea(ctx, &c),
            "structure" => self.cmd_structure(ctx, &c),
            "testforblocks" => self.cmd_testforblocks(ctx, &c),
            "allowlist" => self.cmd_allowlist(ctx, &c),
            "permission" => self.cmd_permission(ctx, &c),
            "mobevent" => self.cmd_mobevent(ctx, &c),
            "music" => self.cmd_music(ctx, &c),
            "toggledownfall" => self.cmd_toggledownfall(ctx, &c),
            "camera" => self.cmd_camera(ctx, &c),
            "camerashake" => self.cmd_camerashake(ctx, &c),
            "fog" => self.cmd_fog(ctx, &c),
            "hud" => self.cmd_hud(ctx, &c),
            "inputpermission" => self.cmd_inputpermission(ctx, &c),
            "dialogue" => self.cmd_dialogue(ctx, &c),
            "event" => self.cmd_event(ctx, &c),
            "playanimation" => self.cmd_playanimation(ctx, &c),
            "scriptevent" => self.cmd_scriptevent(ctx, &c),
            "ability" => self.cmd_ability(ctx, &c),
            "changesetting" => self.cmd_changesetting(ctx, &c),
            "setmaxplayers" => self.cmd_setmaxplayers(ctx, &c),
            // Syntax owner: velors-command tree_scoreboard
            // (single owner; handlers keep only semantics).
            "scoreboard" => match velors_command::tree_scoreboard::command_id(line) {
                Some(id) if id.starts_with("scoreboard.") => self.cmd_scoreboard(ctx, &c),
                _ => err("Usage: /scoreboard <objectives|players> ..."),
            },
            "trigger" => match velors_command::tree_scoreboard::command_id(line) {
                Some(id) if id.starts_with("trigger") => self.cmd_trigger(ctx, &c),
                _ => err("Usage: /trigger <objective> [add|set] [value]"),
            },
            "team" => match velors_command::tree_scoreboard::command_id(line) {
                Some(id) if id.starts_with("team.") => self.cmd_team(ctx, &c),
                _ => err("Usage: /team <add|remove|empty|join|leave|list|modify> ..."),
            },
            "bossbar" => match velors_command::tree_misc::command_id(line) {
                Some(id) if id.starts_with("bossbar.") => {
                    self.cmd_bossbar(ctx, &c)
                }
                _ => err("Usage: /bossbar <add|remove|list|get|set> ..."),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_worldborder keeps only semantics).
            "worldborder" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("worldborder.") => {
                    self.cmd_worldborder(ctx, &c)
                }
                _ => err("Usage: /worldborder <add|set|center|damage|get|warning> ..."),
            },
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_forceload keeps only semantics).
            "forceload" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("forceload.") => self.cmd_forceload(ctx, &c),
                _ => err("Usage: /forceload <add|remove|query> [x z] [x z]"),
            },
            "execute" => self.cmd_execute(ctx, &c),
            // Syntax owner: velors-command tree_data (single
            // owner; cmd_data keeps only semantics).
            "data" => match velors_command::tree_data::command_id(line) {
                Some(id) if id.starts_with("data.") => self.cmd_data(ctx, &c),
                _ => err(
                    "Usage: /data <get|merge|modify|remove> <entity|block|storage> ...",
                ),
            },
            "advancement" => self.cmd_advancement(ctx, &c),
            // Syntax owner: velors-command tree_world (single
            // owner; cmd_recipe keeps only semantics).
            "recipe" => match velors_command::tree_world::command_id(line) {
                Some(id) if id.starts_with("recipe.") => self.cmd_recipe(ctx, &c),
                _ => err("Usage: /recipe <give|take> <player> <recipe|*>"),
            },
            "datapack" => match velors_command::tree_misc::command_id(line)
            {
                Some(id) if id.starts_with("datapack.") => {
                    self.cmd_datapack(ctx, &c)
                }
                _ => err("Usage: /datapack <list|enable|disable> [name]"),
            },
            "function" => match velors_command::tree_misc::command_id(line)
            {
                Some("function") => err(
                    "Functions are not supported: no datapack functions exist on this server",
                ),
                _ => err("Usage: /function <name>"),
            },
            "schedule" => match velors_command::tree_misc::command_id(line)
            {
                Some(id) if id.starts_with("schedule.") => {
                    self.cmd_schedule(ctx, &c)
                }
                _ => err("Usage: /schedule <function|clear> ..."),
            },
            "return" => match velors_command::tree_misc::command_id(line) {
                Some(id) if id.starts_with("return.") => err(
                    "/return only works inside a datapack function; none exist on this server",
                ),
                _ => err("Usage: /return <value|fail|run <command>>"),
            },
            // Role decides, in execution_role alone: velors runs as
            // BEDROCK_SERVER_ROLE (dedicated), so publish_refusal
            // refuses with the join port. No role branch or refusal
            // wording is duplicated here. An extra tail beyond the
            // valid [allowCommands] [port] shape is a Usage error
            // in the handler itself, like /unpublish below, never
            // silently swallowed into the role refusal (the
            // tree_extra gate above already rejects it; this keeps
            // the arm correct on its own).
            "publish" => {
                if c.args.len() <= 2 {
                    err(
                        velors_gameplay::execution_role::BEDROCK_SERVER_ROLE
                            .publish_refusal(self.snap.port),
                    )
                } else {
                    err("Usage: /publish [allowCommands] [port]".to_string())
                }
            }
            // Same role owner as /publish: /unpublish previously
            // had no handler and fell through to "Unknown command"
            // while /publish refused by role.
            "unpublish" => {
                if c.args.is_empty() {
                    err(
                        velors_gameplay::execution_role::BEDROCK_SERVER_ROLE
                            .unpublish_refusal(self.snap.port),
                    )
                } else {
                    err("Usage: /unpublish".to_string())
                }
            }
            "debug" => self.cmd_debug(ctx, &c),
            // jfr/perf take <start|stop|report>: no profiling
            // session state exists, so start must not claim one
            // started (same rule as /debug start); stop/report
            // are truthful tick-stat queries that say no session
            // was running. Bare form keeps the report.
            "jfr" | "perf" => {
                // Shape (incl. the /perf alias) is gated by
                // tree_extra above; semantics only here.
                let action = c
                    .args
                    .first()
                    .map(|a| a.to_lowercase())
                    .unwrap_or_else(|| "report".into());
                match action.as_str() {
                    "start" => err(format!(
                        "/{} start is not implemented on this server (no profiling \
                         session state); use /{} report for tick times",
                        name, name
                    )),
                    "stop" | "report" => ok(format!(
                        "{} report: TPS {:.1}, MSPT {:.2}ms, {} player(s), {} summoned {}, \
                         {} item {} (tick-time profiling only; no profiling session was running)",
                        name,
                        self.snap.tps,
                        self.snap.mspt,
                        self.snap.players.len(),
                        self.snap.entities.len(),
                        entity_word(self.snap.entities.len()),
                        self.snap.item_entity_count,
                        entity_word(self.snap.item_entity_count)
                    )),
                    _ => err(format!("Usage: /{} <start|stop|report>", name)),
                }
            }
            // Syntax owner: velors-command tree_misc (single
            // owner; semantics are Velors's copied Stopwatches
            // state, the same owner velors-gameplay's Java
            // misc::stopwatch body reads).
            "stopwatch" => match velors_command::tree_misc::stopwatch_invocation(line) {
                Some((id, name, scale)) => {
                    static WATCHES: std::sync::OnceLock<
                        std::sync::Mutex<velors_client_lib::stopwatches::Stopwatches>,
                    > = std::sync::OnceLock::new();
                    let mut watches = WATCHES
                        .get_or_init(|| std::sync::Mutex::new(Default::default()))
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    match id {
                        "stopwatch.create" => {
                            if watches.create(&name) {
                                ok(format!("Created stopwatch {name}"))
                            } else {
                                err(format!("Stopwatch {name} already exists"))
                            }
                        }
                        "stopwatch.query" => match watches.elapsed_seconds(&name) {
                            Some(t) => ok(format!(
                                "Stopwatch {name} has been running for {t} seconds (scaled: {})",
                                t * scale.unwrap_or(1.0)
                            )),
                            None => err(format!("Stopwatch {name} does not exist")),
                        },
                        "stopwatch.restart" => {
                            if watches.restart(&name) {
                                ok(format!("Restarted stopwatch {name}"))
                            } else {
                                err(format!("Stopwatch {name} does not exist"))
                            }
                        }
                        _ => {
                            if watches.remove(&name) {
                                ok(format!("Removed stopwatch {name}"))
                            } else {
                                err(format!("Stopwatch {name} does not exist"))
                            }
                        }
                    }
                }
                _ => err("Usage: /stopwatch <create|query|restart|remove> <id> [scale]"),
            },
            "tick" => match velors_command::tree_misc::command_id(line) {
                Some(id) if id.starts_with("tick.") => self.cmd_tick(ctx, &c),
                _ => err(
                    "Usage: /tick <query|rate|step|sprint|freeze|unfreeze> ...",
                ),
            },
            "save-all" => ok_fx(
                "Saved the game (snapshot requested; not a vanilla world folder)",
                vec![Effect::SaveAll],
            ),
            "save-on" => ok_fx(
                "Automatic saving is now enabled",
                vec![Effect::SetSaveEnabled { enabled: true }],
            ),
            "save-off" => ok_fx(
                "Automatic saving is now disabled",
                vec![Effect::SetSaveEnabled { enabled: false }],
            ),
            "stop" => ok_fx(
                if self.snap.save_enabled {
                    "Stopping the server (saving first)"
                } else {
                    "Stopping the server"
                },
                vec![
                    Effect::Broadcast("Server is stopping".into()),
                    Effect::Stop { restart: false },
                ],
            ),
            "restart" => ok_fx(
                "Restarting the server process",
                vec![
                    Effect::Broadcast("Server is restarting".into()),
                    Effect::Stop { restart: true },
                ],
            ),
            "reload" => match velors_command::tree_misc::command_id(line) {
                Some("reload") => ok_fx(
                    "Reloading server.properties...",
                    vec![Effect::Reload],
                ),
                _ => err("Usage: /reload (no arguments)"),
            },
            // /plugins is server-intercepted (plugin manager);
            // reaching this fallback (e.g. via /execute run)
            // means the snapshot has no plugin list, so never
            // invent a count here.
            "plugins" => err(
                "/plugins is handled by the server plugin manager and its list \
                 is not in the command snapshot; run /plugins directly (not via \
                 /execute) to list/manage velors plugins",
            ),
            "version" => self.cmd_version(ctx, &c),
            "tps" => ok(format!(
                "TPS from last 1m: {:.1} (MSPT {:.2}ms)",
                self.snap.tps, self.snap.mspt
            )),
            "mspt" => {
                if self.snap.tick_samples == 0 {
                    ok("MSPT: no tick samples yet")
                } else {
                    ok(format!(
                        "MSPT: avg {:.2}ms, min {:.2}ms, max {:.2}ms ({} samples){}",
                        self.snap.mspt, self.snap.mspt_min, self.snap.mspt_max,
                        self.snap.tick_samples,
                        if self.snap.perf_report.is_empty() {
                            String::new()
                        } else {
                            format!("\n{}", self.snap.perf_report)
                        }
                    ))
                }
            }
            "timings" => self.cmd_timings(ctx, &c),
            "spark" => self.cmd_spark(ctx, &c),
            "paper" => self.cmd_paper(ctx, &c),
            _ => err(format!("/{} is not implemented yet", name)),
        }
    }

    // -- core commands ------------------------------------------------------

    fn cmd_gamemode(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let mode = match velors_command::args::bedrock_gamemode(&c.args[0]).map(|mode| mode.id()) {
            Some(m) => m,
            None => return err(format!("Invalid game mode: {}", c.args[0])),
        };
        let targets = self.targets(c.sender, c.args.get(1).map(|s| s.as_str()));
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            effects.push(Effect::SetGamemode {
                target: target.id,
                mode,
            });
            self.update_player(target.id, |p| p.gamemode = mode);
            let mut name = gamemode_name(mode).to_string();
            name[..1].make_ascii_uppercase();
            messages.push((
                true,
                format!("Set {}'s game mode to {} Mode", target.name, name),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_give(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let item_name = match inventory::resolve_item_name(&c.args[1]) {
            Some(n) => n,
            None => return err(format!("Unknown item: {}", c.args[1])),
        };
        let amount: i32 = c
            .args
            .get(2)
            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
            .unwrap_or(1);
        let data: u32 = match c.args.get(3) {
            Some(a) => match velors_command::args::bedrock_u32(a) {
                Some(v) => v,
                None => return err("Data must be a number"),
            },
            None => 0,
        };
        // Bedrock components JSON: validated and encoded into
        // item NBT by velors-command's item module, never
        // silently dropped.
        let components_nbt = match velors_command::item::bedrock_item_components_nbt(
            c.args.get(4).map(String::as_str),
        ) {
            Ok(nbt) => nbt,
            Err(e) => return err(e),
        };
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            let mut stack = ItemStack::new(&item_name, amount, data);
            stack.nbt = components_nbt.clone();
            // Simulate the add against the snapshot inventory so the
            // leftover drop matches Python.
            let mut inv = Inventory::new(target.gamemode);
            inv.inventory = target.inventory.clone();
            inv.inventory.resize(36, None);
            let leftover = inv.add_to_inventory(&stack);
            effects.push(Effect::Give {
                target: target.id,
                stack,
            });
            if leftover > 0 {
                let mut drop_stack = ItemStack::new(&item_name, leftover, data);
                drop_stack.nbt = components_nbt.clone();
                effects.push(Effect::DropItem {
                    stack: drop_stack,
                    position: (
                        target.position.0,
                        target.position.1 + 0.5,
                        target.position.2,
                    ),
                });
            }
            self.update_player(target.id, |p| p.inventory = inv.inventory.clone());
            messages.push((
                true,
                format!("Gave {} x {} to {}", amount, item_name, target.name),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_tp(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        // /tp x y z
        if c.args.len() == 3
            && c.args
                .iter()
                .all(|a| a.chars().next().map(|ch| "~^-0123456789.".contains(ch)).unwrap_or(false))
        {
            let pos = match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, false) {
                Some(p) => p,
                None => return err("Usage: /tp <victim> <destination>"),
            };
            return ok_fx(
                format!(
                    "Teleported {} to {:.1}, {:.1}, {:.1}",
                    c.sender.name, pos.0, pos.1, pos.2
                ),
                vec![self.teleport_effect(c.sender, pos, c.dim_override, None, None)],
            );
        }
        let victims = self.targets(c.sender, Some(&c.args[0]));
        if victims.is_empty() {
            return err("No targets matched selector");
        }
        if c.args.len() >= 4 {
            // Destination coordinates are relative to the
            // execution position/rotation (the /execute context),
            // not to the victim, like vanilla.
            let pos = match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 1, false) {
                Some(p) => p,
                None => return err("Usage: /tp <victim> <destination>"),
            };
            // Yaw/pitch through upstream
            // `velors_command::args::bedrock_angle` (ArgType::Angle):
            // absolute or ~relative to each victim's rotation; the
            // vanilla gate already rejected a bogus token.
            let effects = victims
                .iter()
                .map(|v| {
                    let yaw = c
                        .args
                        .get(4)
                        .and_then(|a| velors_command::args::bedrock_angle(a, v.yaw));
                    let pitch = c
                        .args
                        .get(5)
                        .and_then(|a| velors_command::args::bedrock_angle(a, v.pitch));
                    self.teleport_effect(v, pos, c.dim_override, yaw, pitch)
                })
                .collect();
            return ok_fx(
                format!(
                    "Teleported {} player(s) to {:.1}, {:.1}, {:.1}",
                    victims.len(),
                    pos.0,
                    pos.1,
                    pos.2
                ),
                effects,
            );
        }
        if c.args.len() == 2 {
            let dest = self.targets(c.sender, Some(&c.args[1]));
            if dest.is_empty() {
                return err("No targets matched selector");
            }
            let dest = &dest[0];
            let effects = victims
                .iter()
                .map(|v| {
                    if v.dimension != dest.dimension {
                        Effect::ChangeDimension {
                            target: v.id,
                            dimension: dest.dimension,
                            position: dest.position,
                        }
                    } else {
                        Effect::Teleport {
                            target: v.id,
                            position: dest.position,
                            yaw: Some(dest.yaw),
                            pitch: Some(dest.pitch),
                        }
                    }
                })
                .collect();
            return ok_fx(
                format!("Teleported {} to {}", victims[0].name, dest.name),
                effects,
            );
        }
        unreachable!("vanilla gate owns tp shape")
    }

    fn teleport_effect(
        &self,
        victim: &EntityRef,
        pos: Vec3,
        dim_override: Option<i32>,
        yaw: Option<f32>,
        pitch: Option<f32>,
    ) -> Effect {
        // execute in <dimension>: a tp inside actually moves there
        if let Some(dim) = dim_override {
            if victim.dimension != dim {
                return Effect::ChangeDimension {
                    target: victim.id,
                    dimension: dim,
                    position: pos,
                };
            }
        }
        Effect::Teleport {
            target: victim.id,
            position: pos,
            yaw,
            pitch,
        }
    }

    fn cmd_dimension(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() || c.args.len() > 2 {
            return err("Usage: /dimension <overworld|nether|the_end> [player]");
        }
        let dim = match parse_bedrock_dimension(&c.args[0]) {
            Some(d) => d,
            None => return err(format!("Unknown dimension: {}", c.args[0])),
        };
        let targets = self.targets(c.sender, c.args.get(1).map(|s| s.as_str()));
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            if dim == target.dimension {
                messages.push((
                    true,
                    format!(
                        "{} is already in {}",
                        target.name,
                        bedrock_dimension_name_or_overworld(dim)
                    ),
                ));
                continue;
            }
            let (x, y, z) = target.position;
            let pos = match dim {
                2 => (100.5, 50.0, 0.5), // END_SPAWN_PLATFORM feet
                1 => {
                    let (tx, tz) = (x / 8.0, z / 8.0);
                    (tx, ctx.surface_height(tx.floor() as i32, tz.floor() as i32, 1) as f32 + 1.0, tz)
                }
                _ if target.dimension == 1 => {
                    let (tx, tz) = (x * 8.0, z * 8.0);
                    (tx, ctx.surface_height(tx.floor() as i32, tz.floor() as i32, 0) as f32 + 1.0, tz)
                }
                _ => {
                    let _ = y;
                    self.snap.world_spawn
                }
            };
            effects.push(Effect::ChangeDimension {
                target: target.id,
                dimension: dim,
                position: pos,
            });
            messages.push((
                true,
                format!(
                    "Sent {} to {}",
                    target.name,
                    bedrock_dimension_name_or_overworld(dim)
                ),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_time(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let action = c.args[0].to_lowercase();
        // Specs/wrap/query kinds owned by velors_gameplay::commands.
        match action.as_str() {
            "set" if c.args.len() > 1 => {
                let value = match velors_gameplay::commands::bedrock_time_spec(&c.args[1]) {
                    Some(v) => v,
                    None => match velors_core::text::parse_java_long(&c.args[1]) {
                        Some(v) => v,
                        None => return err("Time must be a number"),
                    },
                };
                self.snap.time_of_day =
                    velors_gameplay::commands::bedrock_time_set(value);
            }
            "add" if c.args.len() > 1 => {
                let value: i64 = match velors_core::text::parse_java_long(&c.args[1]) {
                    Some(v) => v,
                    None => return err("Time must be a number"),
                };
                self.snap.time_of_day = velors_gameplay::commands::bedrock_time_add(
                    self.snap.time_of_day,
                    value,
                );
            }
            "query" => {
                let Some(query) = velors_gameplay::commands::BedrockTimeQuery::parse(
                    c.args.get(1).map(|s| s.as_str()),
                ) else {
                    unreachable!("vanilla gate owns time query kinds")
                };
                let value = query.value(self.snap.time_of_day, self.snap.total_ticks);
                return ok(format!("The time is {}", value));
            }
            _ => unreachable!("vanilla gate owns time actions"),
        }
        ok_fx(
            format!("Set the time to {}", self.snap.time_of_day),
            vec![Effect::SetTime {
                time_of_day: self.snap.time_of_day,
            }],
        )
    }

    fn cmd_weather(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch: kind is
        // clear|rain|thunder and duration, when present, a
        // non-negative int tick count.
        // Kind decision owned by
        // `velors_gameplay::commands::BedrockWeather` (single
        // owner; no local kind names here). The gate already
        // restricts the kind, so an unknown one is a usage error,
        // never stored as the world's weather.
        let Some(kind) =
            velors_gameplay::commands::BedrockWeather::parse(&c.args[0])
        else {
            return err("Usage: /weather <clear|rain|thunder> [duration]");
        };
        let weather = kind.as_str().to_string();
        let duration = c
            .args
            .get(1)
            .and_then(|a| velors_core::text::parse_java_long(a));
        self.snap.weather = weather.clone();
        // Production audit: the server's SetWeather arm drops
        // duration (`duration: ..`); disclose, never claim it.
        ok_fx(
            format!(
                "Changing to {} weather{}",
                weather,
                if duration.is_some() {
                    " (duration not applied yet: server weather has no duration timer)"
                } else {
                    ""
                }
            ),
            vec![Effect::SetWeather { weather, duration }],
        )
    }

    fn cmd_kill(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let entities = if c.args.is_empty() {
            vec![c.sender.clone()]
        } else {
            self.entities(c.sender, &c.args[0])
        };
        if entities.is_empty() {
            return err("No entity was found");
        }
        let effects = entities
            .iter()
            .map(|t| Effect::Kill { target: t.id })
            .collect::<Vec<_>>();
        ok_fx(
            format!("Killed {} {}", entities.len(), entity_word(entities.len())),
            effects,
        )
    }

    fn cmd_clear(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let targets = self.targets(c.sender, c.args.first().map(|s| s.as_str()));
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let item_name = if c.args.len() > 1 {
            match inventory::resolve_item_name(&c.args[1]) {
                Some(n) => Some(n),
                None => return err(format!("Unknown item: {}", c.args[1])),
            }
        } else {
            None
        };
        // The data value has no channel in Effect::ClearInventory
        // (the server clears by item name), so a specific data
        // value above 0 cannot be honoured: refuse instead of
        // clearing every variant of the item and calling it
        // success. Data 0 is the base variant the exact item
        // name already denotes, and -1 means any data
        // (vanilla); both stay live.
        let data: i64 = c
            .args
            .get(2)
            .and_then(|a| velors_core::text::parse_java_long(a))
            .unwrap_or(-1);
        let max_count: i32 = c
            .args
            .get(3)
            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
            .unwrap_or(-1);
        if data > 0 {
            return err(format!(
                "Clearing by data value {} is not implemented on this server; \
                 refusing to clear every variant of the item (use data 0 or -1)",
                data
            ));
        }
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            let mut inv = Inventory::new(target.gamemode);
            inv.inventory = target.inventory.clone();
            inv.inventory.resize(36, None);
            inv.armor = target.armor.clone();
            inv.armor.resize(4, None);
            inv.offhand = target.offhand.clone();
            inv.offhand.resize(1, None);
            let removed = inv.clear_items(item_name.as_deref(), max_count);
            effects.push(Effect::ClearInventory {
                target: target.id,
                item: item_name.clone(),
                max_count,
                removed,
            });
            self.update_player(target.id, |p| {
                p.inventory = inv.inventory.clone();
                p.armor = inv.armor.clone();
                p.offhand = inv.offhand.clone();
            });
            messages.push((
                true,
                format!("Cleared {} items from {}", removed, target.name),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_say(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let message = c.line.split_once(char::is_whitespace).map(|(_, m)| m).unwrap_or("");
        CommandResult {
            success: true,
            messages: Vec::new(),
            effects: vec![Effect::Broadcast(format!(
                "[{}] {}",
                c.sender.name, message
            ))],
        }
    }

    fn cmd_me(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let message = c.line.split_once(char::is_whitespace).map(|(_, m)| m).unwrap_or("");
        CommandResult {
            success: true,
            messages: Vec::new(),
            effects: vec![Effect::Broadcast(format!(
                "* {} {}",
                c.sender.name, message
            ))],
        }
    }

    fn cmd_help(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Lookup/visibility/label/pagination owned by
        // velors_gameplay::commands.
        if let Some(first) = c.args.first() {
            if let Some(name) =
                velors_gameplay::commands::bedrock_help_lookup_name(first)
            {
                return match command_def(&name) {
                    Some(def) => {
                        let mut messages =
                            vec![(true, format!("/{} - {}", name, def.1))];
                        if !def.3.is_empty() {
                            messages.push((
                                true,
                                format!(
                                    "Aliases: {}",
                                    def.3
                                        .iter()
                                        .map(|a| format!("/{}", a))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ),
                            ));
                        }
                        messages.push((
                            true,
                            format!(
                                "Permission: {}",
                                velors_gameplay::commands::bedrock_permission_label(def.2)
                            ),
                        ));
                        messages.push((
                            true,
                            format!(
                                "Status: {}",
                                command_status(&name).unwrap_or("full")
                            ),
                        ));
                        CommandResult {
                            success: true,
                            messages,
                            effects: Vec::new(),
                        }
                    }
                    None => err(format!("Unknown command: {}", first)),
                };
            }
        }
        // List only what this sender can actually see/use: the
        // Bedrock-advertised set (JAVA_ONLY_COMMANDS are never
        // offered to the client in AvailableCommands), further
        // narrowed to permission-0 commands for non-operators,
        // who cannot run the rest. Listing all 113 defs showed
        // phone players commands with no autocomplete that
        // then refused to run (plan-1100 P1-4). Single-command
        // lookup above stays unfiltered: it reports permission
        // and status honestly.
        let mut visible: Vec<_> = COMMAND_DEFS
            .iter()
            .filter(|def| {
                velors_gameplay::commands::bedrock_help_visible(def.0, def.2, c.perm_op)
            })
            .collect();
        // Same vanilla root order as AvailableCommands, so /help
        // pages match the client's command list.
        velors_command::vanilla_order::sort_by_vanilla_order(
            "",
            &mut visible,
            |def| def.0,
        );
        let help_page = match velors_gameplay::commands::bedrock_help_page(
            visible.len(),
            c.args.first().map(|s| s.as_str()),
        ) {
            Ok(page) => page,
            Err(message) => return err(message),
        };
        let (page, pages) = (help_page.page, help_page.pages);
        let mut messages = vec![(
            true,
            format!(
                "--- Help: page {} of {} ({} commands) ---",
                page,
                pages,
                visible.len()
            ),
        )];
        for def in &visible[help_page.start..help_page.end] {
            let marker = match implementation_status(def.0) {
                ImplementationStatus::Full => "",
                ImplementationStatus::Partial => " (partial)",
                ImplementationStatus::Unsupported => " (unsupported)",
            };
            messages.push((true, format!("/{}: {}{}", def.0, def.1, marker)));
        }
        messages.push((true, "Use /help <page> or /help <command>".into()));
        CommandResult {
            success: true,
            messages,
            effects: Vec::new(),
        }
    }

    fn cmd_spawnpoint(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let mut targets = vec![c.sender.clone()];
        let mut pos = c.sender.position;
        let mut rest: &[String] = c.args;
        if let Some(first) = c.args.first() {
            let coord_start = first
                .chars()
                .next()
                .map(|ch| "~^-0123456789.".contains(ch))
                .unwrap_or(false);
            if !coord_start {
                targets = self.targets(c.sender, Some(first));
                rest = &c.args[1..];
            }
        }
        // Shape owned by the vanilla gate in dispatch: rest is
        // empty, a position, or a position plus the Java angle.
        // Effect::SetSpawnpoint has no angle channel, so an angle
        // is disclosed as not applied, never silently dropped.
        let angle_not_applied = rest.len() == 4;
        if !rest.is_empty() {
            match self.pos_args_anchor(c.sender, c.anchor_eyes, rest, 0, false) {
                Some(p) => pos = p,
                None => return err("Coordinates must be numbers"),
            }
        }
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            effects.push(Effect::SetSpawnpoint {
                target: target.id,
                position: pos,
                dimension: target.dimension,
            });
            messages.push((
                true,
                format!(
                    "Set {}'s spawn point to {}, {}, {}{}",
                    target.name,
                    pos.0 as i32,
                    pos.1 as i32,
                    pos.2 as i32,
                    if angle_not_applied {
                        " (angle not applied yet: spawnpoint effect has no angle channel)"
                    } else {
                        ""
                    }
                ),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_setworldspawn(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch: no
        // arguments, a position, or a position plus the Java
        // angle. Effect::SetWorldSpawn has no angle channel, so
        // an angle is disclosed as not applied, never dropped.
        let pos = if c.args.is_empty() {
            c.sender.position
        } else {
            match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, false) {
                Some(p) => p,
                None => return err("Coordinates must be numbers"),
            }
        };
        self.snap.world_spawn = pos;
        ok_fx(
            format!(
                "Set the world spawn point to {}, {}, {}{}",
                pos.0 as i32,
                pos.1 as i32,
                pos.2 as i32,
                if c.args.len() == 4 {
                    " (angle not applied yet: world spawn effect has no angle channel)"
                } else {
                    ""
                }
            ),
            vec![Effect::SetWorldSpawn { position: pos }],
        )
    }

    fn cmd_difficulty(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Level table + display names owned by
        // `velors_gameplay::commands::bedrock_difficulty_level`
        // / `bedrock_difficulty_name` (single owner; no local
        // copy). The bare Java form queries the current
        // difficulty. An unrecognized argument is refused with
        // the usage reply and never stored: the local match
        // this replaced counted every junk argument as Hard
        // (its catch-all arm), so only the dispatch vanilla
        // gate kept a bogus value from being applied.
        if c.args.is_empty() {
            return ok(format!(
                "The difficulty is {}",
                velors_gameplay::commands::bedrock_difficulty_name(
                    self.snap.difficulty
                )
            ));
        }
        let Some(level) = (c.args.len() == 1)
            .then(|| {
                velors_gameplay::commands::bedrock_difficulty_level(
                    &c.args[0],
                )
            })
            .flatten()
        else {
            return err("Usage: /difficulty [peaceful|easy|normal|hard]");
        };
        self.snap.difficulty = level;
        ok_fx(
            format!(
                "Set game difficulty to {}",
                velors_gameplay::commands::bedrock_difficulty_name(level)
            ),
            vec![Effect::SetDifficulty { difficulty: level }],
        )
    }

    // -- Bedrock commands (BH-lane18) ------------------------------------

    fn cmd_clearspawnpoint(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() > 1 {
            return err("Usage: /clearspawnpoint [player]");
        }
        let targets = match c.args.first() {
            Some(t) => self.targets(c.sender, Some(t)),
            None => vec![c.sender.clone()],
        };
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        // Clearing = respawn at world spawn (no separate clear effect
        // in the server; SetSpawnpoint to world spawn is equivalent).
        let pos = self.snap.world_spawn;
        let effects = targets
            .iter()
            .map(|t| Effect::SetSpawnpoint {
                target: t.id,
                position: pos,
                dimension: 0,
            })
            .collect();
        ok_fx(
            format!("Cleared spawn point for {} player(s)", targets.len()),
            effects,
        )
    }

    fn cmd_daylock(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() > 1 {
            return err("Usage: /daylock [true|false]");
        }
        // Bedrock /daylock [true|false] (alias /alwaysday): the
        // gamerule name, the lock/cycle inversion and the
        // on/off reply word are owned by
        // `velors_gameplay::commands::BEDROCK_DAYLOCK_GAMERULE`
        // / `bedrock_daylock_locked` /
        // `bedrock_daylock_gamerule_value` /
        // `bedrock_daylock_word` (single owner; no local copy).
        // No argument queries.
        let rule = velors_gameplay::commands::BEDROCK_DAYLOCK_GAMERULE;
        let locked = velors_gameplay::commands::bedrock_daylock_locked(
            self.snap
                .gamerules
                .iter()
                .find(|(k, _)| k == rule)
                .map(|(_, v)| matches!(v, GameRuleValue::Bool(true))),
        );
        match c
            .args
            .first()
            .map(|a| velors_command::args::bedrock_bool(a))
        {
            None => ok(format!(
                "Day lock is {}",
                velors_gameplay::commands::bedrock_daylock_word(locked)
            )),
            Some(Some(lock)) => {
                let value = GameRuleValue::Bool(
                    velors_gameplay::commands::bedrock_daylock_gamerule_value(lock),
                );
                if let Some(entry) =
                    self.snap.gamerules.iter_mut().find(|(k, _)| k == rule)
                {
                    entry.1 = value.clone();
                } else {
                    self.snap.gamerules.push((rule.into(), value.clone()));
                }
                ok_fx(
                    format!(
                        "Day lock has been turned {}",
                        velors_gameplay::commands::bedrock_daylock_word(lock)
                    ),
                    vec![Effect::SetGameRule {
                        rule: rule.into(),
                        value,
                    }],
                )
            }
            Some(None) => err(format!(
                "Invalid value: {} (true|false)",
                c.args[0].to_lowercase()
            )),
        }
    }

    fn cmd_testfor(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() != 1 {
            return err("Usage: /testfor <target>");
        }
        let found = self.entities(c.sender, &c.args[0]);
        if found.is_empty() {
            err(format!("{} did not match any entities", c.args[0]))
        } else {
            ok(format!("Found {} {}", found.len(), entity_word(found.len())))
        }
    }

    fn cmd_testforblock(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 4 || c.args.len() > 5 {
            return err("Usage: /testforblock <x> <y> <z> <block> [states]");
        }
        let pos = match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, true) {
            Some(p) => (p.0 as i32, p.1 as i32, p.2 as i32),
            None => return err("Usage: /testforblock <x> <y> <z> <block> [states]"),
        };
        let (name, mut states) = match parse_block_arg(&c.args[3]) {
            Ok(v) => v,
            Err(e) => return err(e),
        };
        if let Some(extra) = c.args.get(4) {
            if extra.starts_with('[') {
                match parse_block_states_arg(extra, &name, &states) {
                    Ok(extra_states) => states.extend(extra_states),
                    Err(e) => return err(e),
                }
            } else {
                // A numeric data value is legacy Bedrock; states
                // are the modern form and data values are not
                // mapped to block states, so a value above 0
                // cannot be checked: refuse instead of reporting
                // a match (command blocks would chain on a pass
                // that was never tested). Data 0 is the base
                // variant the exact block name already denotes
                // and -1 means any data (vanilla); both stay live.
                match velors_core::text::parse_java_long(extra) {
                    Some(-1) | Some(0) => {}
                    Some(v) if v > 0 => {
                        return err(format!(
                            "Testing by data value {} is not implemented on this server; \
                             refusing to report a match that was not checked \
                             (use block states, or data 0/-1)",
                            v
                        ));
                    }
                    _ => {
                        return err(format!(
                            "Invalid block states/data value: {}",
                            extra
                        ))
                    }
                }
            }
        }
        let actual = ctx.block_name(pos, c.dim);
        if actual != name {
            return err(format!(
                "The block at {}, {}, {} is {} (expected {})",
                pos.0, pos.1, pos.2, actual, name
            ));
        }
        // Specified states are a partial predicate (vanilla
        // block-state argument, same as `execute if block`
        // and the fill/clone filter): unspecified states match
        // anything. Comparing against
        // `block_runtime_for(&name, &states)` instead filled
        // every unspecified state with its default, so e.g.
        // an open east-facing lever failed
        // `testforblock ... lever ["open_bit"=true]` because
        // the default lever_direction is down_east_west.
        if !states.is_empty() && !block_matches(ctx, pos, c.dim, &name, &states) {
            return err(format!(
                "The block at {}, {}, {} is {} but with different states",
                pos.0, pos.1, pos.2, actual
            ));
        }
        ok(format!(
            "Successfully found {} at {}, {}, {}",
            name, pos.0, pos.1, pos.2
        ))
    }

    fn cmd_replaceitem(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock: /replaceitem entity <target> <slotType> <slotId>
        // <item> [amount] [data] [components]
        //          /replaceitem block <x> <y> <z> <slotType> <slotId> ...
        if c.args.len() < 2 {
            return err(
                "Usage: /replaceitem entity <target> <slotType> <slotId> <item> [amount] [data]",
            );
        }
        match c.args[0].to_lowercase().as_str() {
            "block" => err(
                "Block containers (chests etc.) are not implemented on this server",
            ),
            "entity" => {
                if c.args.len() < 6 {
                    return err(
                        "Usage: /replaceitem entity <target> <slotType> <slotId> <item> [amount] [data]",
                    );
                }
                let targets = self.targets(c.sender, Some(&c.args[1]));
                if targets.is_empty() {
                    return err("No player was found");
                }
                let slot_type = c.args[2].to_lowercase();
                let slot_id: i64 = match velors_core::text::parse_java_long(&c.args[3]) {
                    Some(v) => v,
                    None => return err("Slot id must be a number"),
                };
                // Bedrock slot.* -> inventory slot name through
                // upstream `velors_command::args::bedrock_slot`
                // (ArgType::Slot over slot_ranges).
                let slot_name = match velors_command::args::bedrock_slot(
                    &slot_type, slot_id,
                ) {
                    velors_command::args::BedrockSlot::Name(name) => name,
                    velors_command::args::BedrockSlot::InvalidId => {
                        return err(format!(
                            "Invalid slot: {} {} (only slot id 0 exists)",
                            slot_type, slot_id
                        ));
                    }
                    velors_command::args::BedrockSlot::Unsupported => {
                        return err(format!(
                            "Unsupported slot type: {} (enderchest/saddle/chest need server support)",
                            slot_type
                        ));
                    }
                };
                let amount: i32 = match c.args.get(5) {
                    Some(a) => match velors_command::args::bedrock_int(a, i32::MIN, i32::MAX) {
                        Some(v) if v >= 0 => v,
                        _ => return err("Amount must be a non-negative number"),
                    },
                    None => 1,
                };
                if c.args.len() > 8 {
                    return err("Usage: /replaceitem entity <target> <slotType> <slotId> <item> [amount] [data] [components]");
                }
                let data: u32 = match c.args.get(6) {
                    Some(a) => match velors_command::args::bedrock_u32(a) {
                        Some(v) => v,
                        None => return err("Data must be a number"),
                    },
                    None => 0,
                };
                let components_nbt =
                    match velors_command::item::bedrock_item_components_nbt(
                        c.args.get(7).map(String::as_str),
                    ) {
                        Ok(nbt) => nbt,
                        Err(e) => return err(e),
                    };
                let stack = if amount <= 0 || c.args[4].eq_ignore_ascii_case("air")
                    || c.args[4].eq_ignore_ascii_case("minecraft:air")
                {
                    None
                } else {
                    match inventory::resolve_item_name(&c.args[4]) {
                        Some(n) => {
                            let mut stack = ItemStack::new(&n, amount, data);
                            stack.nbt = components_nbt;
                            Some(stack)
                        }
                        None => return err(format!("Unknown item: {}", c.args[4])),
                    }
                };
                let mut effects = Vec::new();
                for target in &targets {
                    let mut inv = Inventory::new(target.gamemode);
                    inv.selected_slot = target.selected_slot;
                    let slot = match inv.slot_index(&slot_name) {
                        Some(s) => s,
                        None => {
                            return err(format!(
                                "Invalid slot: {} {}",
                                slot_type, slot_id
                            ))
                        }
                    };
                    effects.push(Effect::SetItemSlot {
                        target: target.id,
                        slot,
                        stack: stack.clone(),
                    });
                }
                let result = ok_fx(
                    format!(
                        "Replaced {} {} with {} for {} player(s)",
                        slot_type,
                        slot_id,
                        stack
                            .as_ref()
                            .map(|s| format!("{} x{}", s.name, s.count))
                            .unwrap_or_else(|| "air".into()),
                        targets.len()
                    ),
                    effects,
                );
                result
            }
            other => err(format!("Unknown replaceitem mode: {}", other)),
        }
    }

    fn cmd_gamerule(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        fn shown(v: &GameRuleValue) -> String {
            match v {
                GameRuleValue::Bool(b) => b.to_string(),
                GameRuleValue::Int(i) => i.to_string(),
            }
        }
        if c.args.is_empty() {
            let mut rules = self.snap.gamerules.clone();
            for (name, _, _) in BEDROCK_EXTRA_GAMERULES {
                if !rules.iter().any(|(n, _)| n == name) {
                    if let Some(v) = gamerule_default(name) {
                        rules.push((name.to_string(), v));
                    }
                }
            }
            rules.sort_by(|a, b| a.0.cmp(&b.0));
            return CommandResult {
                success: true,
                messages: rules
                    .iter()
                    .map(|(k, v)| (true, format!("{} = {}", k, shown(v))))
                    .collect(),
                effects: Vec::new(),
            };
        }
        let rule = c.args[0]
            .to_lowercase()
            .strip_prefix("minecraft:")
            .map(|r| r.to_string())
            .unwrap_or_else(|| c.args[0].to_lowercase());
        let current = match self
            .snap
            .gamerules
            .iter()
            .find(|(k, _)| *k == rule)
            .map(|(_, v)| v.clone())
            .or_else(|| gamerule_default(&rule))
        {
            Some(v) => v,
            None => return err(format!("Unknown game rule: {}", c.args[0])),
        };
        if c.args.len() == 1 {
            return ok(format!("{} = {}", rule, shown(&current)));
        }
        // Arity owned by the vanilla gate in dispatch.
        let raw = c.args[1].to_lowercase();
        let value = match current {
            GameRuleValue::Bool(_) => match raw.as_str() {
                "true" => GameRuleValue::Bool(true),
                "false" => GameRuleValue::Bool(false),
                _ => return err(format!("Invalid value for {}: {}", rule, c.args[1])),
            },
            GameRuleValue::Int(_) => match velors_core::text::parse_java_long(&raw) {
                Some(v) => {
                    if let Some((lo, hi)) = gamerule_int_range(&rule) {
                        if v < lo || v > hi {
                            return err(format!(
                                "Invalid value for {}: {} (must be {}..={})",
                                rule, c.args[1], lo, hi
                            ));
                        }
                    }
                    GameRuleValue::Int(v)
                }
                None => return err(format!("Invalid value for {}: {}", rule, c.args[1])),
            },
        };
        if let Some(entry) = self.snap.gamerules.iter_mut().find(|(k, _)| *k == rule) {
            entry.1 = value.clone();
        } else {
            self.snap.gamerules.push((rule.clone(), value.clone()));
        }
        ok_fx(
            format!("Game rule {} has been updated to {}", rule, shown(&value)),
            vec![Effect::SetGameRule { rule, value }],
        )
    }

    fn cmd_list(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch. The Java
        // `uuids` form is disclosed: the snapshot carries player
        // names, not UUIDs, so names are listed instead.
        let names: Vec<&str> = self.snap.players.iter().map(|p| p.name.as_str()).collect();
        ok(format!(
            "There are {}/{} players online: {}{}",
            names.len(),
            self.snap.max_players,
            names.join(", "),
            if c.args.is_empty() {
                ""
            } else {
                " (uuids not available in the command snapshot; names listed)"
            }
        ))
    }
}

impl Exec {
    // -- admin: ban / kick / whitelist / op --------------------------------

    fn cmd_ban(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let target_name = c.args[0].clone();
        let reason = if c.args.len() > 1 {
            c.args[1..].join(" ")
        } else {
            "Banned by an operator".into()
        };
        self.snap
            .bans
            .retain(|(n, _)| n != &target_name.to_lowercase());
        self.snap
            .bans
            .push((target_name.to_lowercase(), reason.clone()));
        let mut effects = vec![Effect::Ban {
            name: target_name.clone(),
            reason: reason.clone(),
        }];
        if let Some(target) = self.online_by_name(&target_name).cloned() {
            effects.push(Effect::Kick {
                target: target.id,
                reason: format!("You are banned from this server: {}", reason),
            });
        }
        ok_fx(format!("Banned {}: {}", target_name, reason), effects)
    }

    fn cmd_ban_ip(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let mut address = c.args[0].clone();
        if let Some(target) = self.online_by_name(&address) {
            if let Some(ip) = &target.ip {
                address = ip.clone();
            }
        }
        // A name whose IP is not in the snapshot used to be
        // stored verbatim and reported as an IP ban, which
        // bans nothing. Only a real IP (or an online player
        // resolved to one above) may be IP-banned here.
        if address.parse::<std::net::IpAddr>().is_err() {
            return err(format!(
                "{} is not an IP address and no online player by that name has a known IP; not faking an IP ban",
                c.args[0]
            ));
        }
        let reason = if c.args.len() > 1 {
            c.args[1..].join(" ")
        } else {
            "Banned by an operator".into()
        };
        self.snap.ip_bans.retain(|(a, _)| a != &address);
        self.snap.ip_bans.push((address.clone(), reason.clone()));
        let mut effects = vec![Effect::BanIp {
            address: address.clone(),
            reason: reason.clone(),
        }];
        for other in self.snap.players.clone() {
            if other.ip.as_deref() == Some(address.as_str()) {
                effects.push(Effect::Kick {
                    target: other.id,
                    reason: format!("Your IP address is banned from this server: {}", reason),
                });
            }
        }
        ok_fx(format!("Banned IP address {}: {}", address, reason), effects)
    }

    fn cmd_pardon(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let key = c.args[0].to_lowercase();
        if !self.snap.bans.iter().any(|(n, _)| *n == key) {
            return err(format!("{} is not banned", c.args[0]));
        }
        self.snap.bans.retain(|(n, _)| *n != key);
        ok_fx(
            format!("Unbanned {}", c.args[0]),
            vec![Effect::Pardon {
                name: c.args[0].clone(),
            }],
        )
    }

    fn cmd_pardon_ip(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if !self.snap.ip_bans.iter().any(|(a, _)| *a == c.args[0]) {
            return err(format!("{} is not banned", c.args[0]));
        }
        self.snap.ip_bans.retain(|(a, _)| *a != c.args[0]);
        ok_fx(
            format!("Unbanned IP address {}", c.args[0]),
            vec![Effect::PardonIp {
                address: c.args[0].clone(),
            }],
        )
    }

    fn cmd_banlist(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let kind = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "players".into());
        let (mut entries, label) = if kind == "ips" {
            (self.snap.ip_bans.clone(), "IP ban list")
        } else {
            (self.snap.bans.clone(), "Ban list")
        };
        entries.sort();
        if entries.is_empty() {
            return ok(format!("{} is empty", label));
        }
        let mut messages = vec![(true, format!("{} ({}):", label, entries.len()))];
        for (name, reason) in entries {
            messages.push((true, format!("- {}: {}", name, reason)));
        }
        CommandResult {
            success: true,
            messages,
            effects: Vec::new(),
        }
    }

    fn cmd_kick(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let reason = if c.args.len() > 1 {
            c.args[1..].join(" ")
        } else {
            "Kicked by an operator".into()
        };
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        let effects = targets
            .iter()
            .map(|t| Effect::Kick {
                target: t.id,
                reason: reason.clone(),
            })
            .collect();
        ok_fx(format!("Kicked {}: {}", names.join(", "), reason), effects)
    }

    fn cmd_op(&mut self, _ctx: &mut dyn CommandContext, c: &Call, grant: bool) -> CommandResult {
        let key = c.args[0].to_lowercase();
        let currently_op = self.snap.ops.contains(&key)
            || self
                .online_by_name(&c.args[0])
                .map(|p| p.op)
                .unwrap_or(false);
        if grant == currently_op {
            return err(if grant {
                format!("{} is already a server operator", c.args[0])
            } else {
                format!("{} is not a server operator", c.args[0])
            });
        }
        if grant {
            self.snap.ops.push(key);
        } else {
            self.snap.ops.retain(|n| *n != key);
        }
        if let Some(target) = self.online_by_name(&c.args[0]).cloned() {
            self.update_player(target.id, |p| p.op = grant);
        }
        ok_fx(
            if grant {
                format!("Made {} a server operator", c.args[0])
            } else {
                format!("Made {} no longer a server operator", c.args[0])
            },
            vec![Effect::SetOp {
                name: c.args[0].clone(),
                op: grant,
            }],
        )
    }

    fn cmd_whitelist(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "on" => {
                self.snap.whitelist_enabled = true;
                ok_fx(
                    "Whitelist is now turned on",
                    vec![Effect::Whitelist {
                        action,
                        name: None,
                    }],
                )
            }
            "off" => {
                self.snap.whitelist_enabled = false;
                ok_fx(
                    "Whitelist is now turned off",
                    vec![Effect::Whitelist {
                        action,
                        name: None,
                    }],
                )
            }
            "add" => {
                let key = c.args[1].to_lowercase();
                if self.snap.whitelist.contains(&key) {
                    return err(format!("{} is already whitelisted", c.args[1]));
                }
                self.snap.whitelist.push(key);
                ok_fx(
                    format!("Added {} to the whitelist", c.args[1]),
                    vec![Effect::Whitelist {
                        action,
                        name: Some(c.args[1].clone()),
                    }],
                )
            }
            "remove" => {
                let key = c.args[1].to_lowercase();
                if !self.snap.whitelist.contains(&key) {
                    return err(format!("{} is not whitelisted", c.args[1]));
                }
                self.snap.whitelist.retain(|n| *n != key);
                ok_fx(
                    format!("Removed {} from the whitelist", c.args[1]),
                    vec![Effect::Whitelist {
                        action,
                        name: Some(c.args[1].clone()),
                    }],
                )
            }
            "list" => {
                if self.snap.whitelist.is_empty() {
                    ok("Whitelist is empty")
                } else {
                    let mut names = self.snap.whitelist.clone();
                    names.sort();
                    ok(format!(
                        "Whitelisted players ({}): {}",
                        names.len(),
                        names.join(", ")
                    ))
                }
            }
            // The server's Whitelist arm has no "reload" case
            // (it would silently no-op), but Effect::Reload
            // re-reads whitelist/ops/bans from disk, so wire
            // reload through it instead of claiming a reload
            // from memory. Counts are pre-reload snapshot
            // values, so do not report them as the result.
            "reload" => ok_fx(
                "Reloading whitelist from disk (full server reload)",
                vec![Effect::Reload],
            ),
            _ => unreachable!("tree_extra gate owns whitelist actions"),
        }
    }

    fn cmd_defaultgamemode(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        // Shares the advertised Bedrock GameMode enum with
        // /gamemode, s/c/a short forms included; the vanilla gate
        // in dispatch owns the shape.
        let mode = match velors_command::args::bedrock_gamemode(&c.args[0]).map(|mode| mode.id()) {
            Some(m) => m,
            _ => return err(format!("Unknown game mode: {}", c.args[0])),
        };
        self.snap.default_gamemode = mode;
        ok_fx(
            format!("The default game mode is now {}", gamemode_name(mode)),
            vec![Effect::SetDefaultGamemode { mode }],
        )
    }

    fn cmd_setidletimeout(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        let minutes: i64 = match velors_core::text::parse_java_long(&c.args[0]) {
            Some(v) => v,
            None => return err("Minutes must be a number"),
        };
        self.snap.idle_timeout_minutes = minutes.max(0);
        ok_fx(
            if minutes <= 0 {
                "Idle timeout disabled".to_string()
            } else {
                format!("Idle timeout set to {} minute(s)", minutes)
            },
            vec![Effect::SetIdleTimeout {
                minutes: minutes.max(0),
            }],
        )
    }

    // -- world editing -------------------------------------------------------

    fn drop_block_loot_effect(&self, pos: BlockPos, block_name: &str) -> Option<Effect> {
        if registry().item_by_name.contains_key(block_name) {
            Some(Effect::DropItem {
                stack: ItemStack::new(block_name, 1, 0),
                position: (pos.0 as f32 + 0.5, pos.1 as f32 + 0.5, pos.2 as f32 + 0.5),
            })
        } else {
            None
        }
    }

    fn cmd_setblock(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let pos = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, true);
        if pos.is_none() {
            return err("Usage: /setblock <x> <y> <z> <block> [replace|destroy|keep]");
        }
        let pos = pos.unwrap();
        let block_pos = (pos.0 as i32, pos.1 as i32, pos.2 as i32);
        let (name, mut states) = match parse_block_arg(&c.args[3]) {
            Ok(v) => v,
            Err(e) => return err(e),
        };
        // Bedrock: /setblock <pos> <block> [states] [mode]
        let mut mode_idx = 4;
        if let Some(tok) = c.args.get(4) {
            if tok.starts_with('[') {
                match parse_block_states_arg(tok, &name, &states) {
                    Ok(extra_states) => states.extend(extra_states),
                    Err(e) => return err(e),
                }
                mode_idx = 5;
            }
        }
        let mode = c
            .args
            .get(mode_idx)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "replace".into());
        // The vanilla gate owns the mode set (Java-only
        // `strict` is rejected there, never faked as replace);
        // a mode that still reaches here is an honest error,
        // never a panic.
        match mode.as_str() {
            "replace" | "destroy" | "keep" => {}
            "strict" => {
                return err(
                    "The strict mode is Java-only and not a Bedrock /setblock mode",
                )
            }
            other => {
                return err(format!("Unknown setblock mode: {}", other))
            }
        }
        let current = ctx.block_name(block_pos, c.dim);
        if mode == "keep" && current != "minecraft:air" {
            return err("That position is not empty (keep mode)");
        }
        let mut effects = Vec::new();
        if mode == "destroy" && current != "minecraft:air" {
            if let Some(drop) = self.drop_block_loot_effect(block_pos, &current) {
                effects.push(drop);
            }
        }
        ctx.set_block(block_pos, c.dim, &name, &states);
        effects.push(Effect::BlocksChanged {
            dimension: c.dim,
            positions: vec![block_pos],
        });
        ok_fx(
            format!(
                "Changed the block at {}, {}, {} to {}",
                block_pos.0, block_pos.1, block_pos.2, name
            ),
            effects,
        )
    }

    fn cmd_fill(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let start = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, true);
        let end = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 3, true);
        // Shape owned by the vanilla gate in dispatch.
        if start.is_none() || end.is_none() {
            return err(
                "Usage: /fill <from> <to> <block> [replace|destroy|keep|hollow|outline]",
            );
        }
        let (start, end) = (start.unwrap(), end.unwrap());
        let (name, mut states) = match parse_block_arg(&c.args[6]) {
            Ok(v) => v,
            Err(e) => return err(e),
        };
        // Bedrock: /fill <from> <to> <block> [states] [mode] [filter]
        let mut mode_idx = 7;
        if let Some(tok) = c.args.get(7) {
            if tok.starts_with('[') {
                match parse_block_states_arg(tok, &name, &states) {
                    Ok(extra_states) => states.extend(extra_states),
                    Err(e) => return err(e),
                }
                mode_idx = 8;
            }
        }
        let mode = c
            .args
            .get(mode_idx)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "replace".into());
        // The vanilla gate owns the mode set (Java-only
        // `strict` is rejected there, never faked as replace);
        // a mode that still reaches here is an honest error,
        // never a panic.
        match mode.as_str() {
            "replace" | "destroy" | "keep" | "hollow" | "outline" => {}
            "strict" => {
                return err(
                    "The strict mode is Java-only and not a Bedrock /fill mode",
                )
            }
            other => return err(format!("Unknown fill mode: {}", other)),
        }
        let mut filter_name = None;
        let mut filter_states: Vec<(String, String)> = Vec::new();
        if mode == "replace" && c.args.len() > mode_idx + 1 {
            // Filter states used to be parsed and dropped, so
            // `replace oak_log[axis=x]` replaced every axis.
            // Bedrock also writes them as a separate token
            // after the filter block (Microsoft Learn:
            // `replace [replaceTileName] [replaceBlockStates]`);
            // that form used to be a usage error.
            match parse_block_arg(&c.args[mode_idx + 1]) {
                Ok((f, states)) => {
                    filter_name = Some(f);
                    filter_states = states;
                }
                Err(e) => return err(e),
            }
            if let Some(tok) = c.args.get(mode_idx + 2) {
                if tok.starts_with('[') {
                    match parse_block_states_arg(
                        tok,
                        filter_name.as_deref().unwrap_or_default(),
                        &filter_states,
                    ) {
                        Ok(extra_states) => filter_states.extend(extra_states),
                        Err(e) => return err(e),
                    }
                }
            }
        }
        let lo = (
            (start.0 as i32).min(end.0 as i32),
            (start.1 as i32).min(end.1 as i32),
            (start.2 as i32).min(end.2 as i32),
        );
        let hi = (
            (start.0 as i32).max(end.0 as i32),
            (start.1 as i32).max(end.1 as i32),
            (start.2 as i32).max(end.2 as i32),
        );
        let volume = region_volume(lo, hi);
        if volume > 32768 {
            return err(format!(
                "Too many blocks in the specified area ({} > 32768)",
                volume
            ));
        }
        let mut changed: Vec<BlockPos> = Vec::new();
        let mut effects = Vec::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for z in lo.2..=hi.2 {
                    let on_shell =
                        x == lo.0 || x == hi.0 || y == lo.1 || y == hi.1 || z == lo.2 || z == hi.2;
                    if mode == "outline" && !on_shell {
                        continue;
                    }
                    let (target_name, target_states): (&str, &[(String, String)]) =
                        if mode == "hollow" && !on_shell {
                            ("minecraft:air", &[])
                        } else {
                            (&name, &states)
                        };
                    let current = ctx.block_name((x, y, z), c.dim);
                    if mode == "keep" && current != "minecraft:air" {
                        continue;
                    }
                    if let Some(f) = &filter_name {
                        if &current != f {
                            continue;
                        }
                        if !filter_states.is_empty()
                            && !block_matches(ctx, (x, y, z), c.dim, f, &filter_states)
                        {
                            continue;
                        }
                    }
                    if current == target_name && mode != "destroy" {
                        continue;
                    }
                    if mode == "destroy" && current != "minecraft:air" {
                        if let Some(drop) = self.drop_block_loot_effect((x, y, z), &current) {
                            effects.push(drop);
                        }
                    }
                    ctx.set_block((x, y, z), c.dim, target_name, target_states);
                    changed.push((x, y, z));
                }
            }
        }
        if changed.is_empty() {
            return err("No blocks were filled");
        }
        let count = changed.len();
        effects.push(Effect::BlocksChanged {
            dimension: c.dim,
            positions: changed,
        });
        ok_fx(format!("Successfully filled {} block(s)", count), effects)
    }

    fn cmd_clone(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let begin = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, true);
        let end = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 3, true);
        let dest = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 6, true);
        if begin.is_none() || end.is_none() || dest.is_none() {
            return err(
                "Usage: /clone <begin> <end> <destination> \
                 [replace|masked|filtered] [move|force|normal]",
            );
        }
        let (begin, end, dest) = (begin.unwrap(), end.unwrap(), dest.unwrap());
        let lo = (
            (begin.0 as i32).min(end.0 as i32),
            (begin.1 as i32).min(end.1 as i32),
            (begin.2 as i32).min(end.2 as i32),
        );
        let hi = (
            (begin.0 as i32).max(end.0 as i32),
            (begin.1 as i32).max(end.1 as i32),
            (begin.2 as i32).max(end.2 as i32),
        );
        let volume = region_volume(lo, hi);
        if volume > 32768 {
            return err(format!(
                "Too many blocks in the specified area ({} > 32768)",
                volume
            ));
        }
        // Suffix grammar owned by the vanilla gate in dispatch;
        // this loop only extracts mask/clone mode and the filter.
        let rest: Vec<String> = c.args[9.min(c.args.len())..]
            .iter()
            .map(|a| a.to_lowercase())
            .collect();
        // Unknown/conflicting mode tokens used to be ignored
        // (any junk cloned like replace/normal), and
        // `filtered` without a filter block cloned everything.
        let mut mask_mode: Option<&str> = None;
        let mut clone_mode: Option<&str> = None;
        let mut filter_name = None;
        let mut filter_states: Vec<(String, String)> = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            match rest[i].as_str() {
                "replace" | "masked" | "filtered" => {
                    if mask_mode.is_some() {
                        return err("Usage: /clone <begin> <end> <destination> [replace|masked|filtered <block>] [move|force|normal]");
                    }
                    mask_mode = Some(match rest[i].as_str() {
                        "replace" => "replace",
                        "masked" => "masked",
                        _ => "filtered",
                    });
                    if rest[i] == "filtered" {
                        // Bedrock order is `filtered <cloneMode>
                        // <tileName> [blockStates]` (Microsoft
                        // Learn clone reference); Java order is
                        // `filtered <filter> [cloneMode]`. Only
                        // the Java order used to parse, so a
                        // vanilla Bedrock `filtered normal
                        // oak_log` tried to read `normal` as a
                        // block and failed. Accept both; a
                        // clone mode in both places is an error.
                        let mut at = i + 1;
                        if matches!(
                            rest.get(at).map(|t| t.as_str()),
                            Some("move" | "force" | "normal")
                        ) {
                            if clone_mode.is_some() {
                                return err("Usage: /clone <begin> <end> <destination> [replace|masked|filtered <block>] [move|force|normal]");
                            }
                            clone_mode = Some(match rest[at].as_str() {
                                "move" => "move",
                                "force" => "force",
                                _ => "normal",
                            });
                            at += 1;
                        }
                        match c.args.get(9 + at) {
                            Some(token) => match parse_block_arg(token) {
                                Ok((f, states)) => {
                                    filter_name = Some(f);
                                    filter_states = states;
                                }
                                Err(e) => return err(e),
                            },
                            None => {
                                return err(
                                    "Usage: /clone ... filtered [move|force|normal] <block> (filter block missing)",
                                )
                            }
                        }
                        // Bedrock separate [blockStates] token
                        // after the filter block, as in fill.
                        if let Some(tok) = c.args.get(9 + at + 1) {
                            if tok.starts_with('[') {
                                match parse_block_states_arg(
                                    tok,
                                    filter_name.as_deref().unwrap_or_default(),
                                    &filter_states,
                                ) {
                                    Ok(extra_states) => {
                                        filter_states.extend(extra_states)
                                    }
                                    Err(e) => return err(e),
                                }
                                at += 1;
                            }
                        }
                        i = at;
                    }
                }
                "move" | "force" | "normal" => {
                    if clone_mode.is_some() {
                        return err("Usage: /clone <begin> <end> <destination> [replace|masked|filtered <block>] [move|force|normal]");
                    }
                    clone_mode = Some(match rest[i].as_str() {
                        "move" => "move",
                        "force" => "force",
                        _ => "normal",
                    });
                }
                other => return err(format!("Unknown clone mode: {}", other)),
            }
            i += 1;
        }
        let masked = mask_mode == Some("masked");
        let move_mode = clone_mode == Some("move");
        let dest = (dest.0 as i32, dest.1 as i32, dest.2 as i32);
        // The whole shifted region must fit i32 before any
        // block is read or written (see shifted_region_bounds):
        // a multi-block clone onto i32::MAX wrapped its tail
        // to i32::MIN and wrote there in release builds.
        let Some((dest_lo, dest_hi)) =
            shifted_region_bounds(dest, lo, lo, hi)
        else {
            return err(
                "Clone destination region is out of range (shifted blocks would overflow the world coordinate range)",
            );
        };
        // `force` vs `normal` was parsed and ignored: normal
        // mode must refuse an overlapping destination instead
        // of cloning over the source like force.
        if clone_mode != Some("force") {
            let overlaps = dest_lo.0 <= hi.0
                && lo.0 <= dest_hi.0
                && dest_lo.1 <= hi.1
                && lo.1 <= dest_hi.1
                && dest_lo.2 <= hi.2
                && lo.2 <= dest_hi.2;
            if overlaps {
                return err(
                    "Clone destination overlaps the source (use force mode to clone anyway)",
                );
            }
        }
        let mut source: Vec<((i32, i32, i32), String, i32)> = Vec::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for z in lo.2..=hi.2 {
                    let name = ctx.block_name((x, y, z), c.dim);
                    if masked && name == "minecraft:air" {
                        continue;
                    }
                    if let Some(f) = &filter_name {
                        if &name != f {
                            continue;
                        }
                        if !filter_states.is_empty()
                            && !block_matches(ctx, (x, y, z), c.dim, f, &filter_states)
                        {
                            continue;
                        }
                    }
                    let runtime = ctx.block_runtime((x, y, z), c.dim);
                    source.push(((x - lo.0, y - lo.1, z - lo.2), name, runtime));
                }
            }
        }
        if source.is_empty() {
            return err("No blocks were cloned (nothing matched)");
        }
        let mut changed: Vec<BlockPos> = Vec::new();
        for ((dx, dy, dz), name, runtime) in &source {
            let pos = (dest.0 + dx, dest.1 + dy, dest.2 + dz);
            ctx.set_block_runtime(pos, c.dim, name, *runtime);
            changed.push(pos);
        }
        let count = source.len();
        if move_mode {
            for ((dx, dy, dz), _, _) in &source {
                let pos = (lo.0 + dx, lo.1 + dy, lo.2 + dz);
                if dest_lo.0 <= pos.0
                    && pos.0 <= dest_hi.0
                    && dest_lo.1 <= pos.1
                    && pos.1 <= dest_hi.1
                    && dest_lo.2 <= pos.2
                    && pos.2 <= dest_hi.2
                {
                    continue;
                }
                ctx.set_block(pos, c.dim, "minecraft:air", &[]);
                changed.push(pos);
            }
        }
        ok_fx(
            format!("Successfully cloned {} block(s)", count),
            vec![Effect::BlocksChanged {
                dimension: c.dim,
                positions: changed,
            }],
        )
    }

    fn cmd_fillbiome(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Name resolution is the shared `resolve_biome_name`
        // (biome_params definition table + Java aliases), so
        // the emitted `biome_id`/`biome_name` pair is always
        // a shipped Bedrock definition pair -- e.g.
        // `extreme_hills_mutated` fills 131, not 20.
        let start = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 0, true);
        let end = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 3, true);
        if start.is_none() || end.is_none() || c.args.len() != 7 {
            return err("Usage: /fillbiome <from> <to> <biome>");
        }
        let (start, end) = (start.unwrap(), end.unwrap());
        let (biome_id, biome_name) = match resolve_biome_name(&c.args[6]) {
            Some(pair) => pair,
            None => return err(format!("Unknown biome: {}", c.args[6])),
        };
        let lo = (
            (start.0 as i32).min(end.0 as i32),
            (start.1 as i32).min(end.1 as i32),
            (start.2 as i32).min(end.2 as i32),
        );
        let hi = (
            (start.0 as i32).max(end.0 as i32),
            (start.1 as i32).max(end.1 as i32),
            (start.2 as i32).max(end.2 as i32),
        );
        let volume = region_volume(lo, hi);
        if volume > 32768 {
            return err(format!(
                "Too many blocks in the specified area ({} > 32768)",
                volume
            ));
        }
        ok_fx(
            format!(
                "Successfully filled {} biome position(s) with minecraft:{}",
                volume, biome_name
            ),
            vec![Effect::FillBiome {
                dimension: c.dim,
                from: lo,
                to: hi,
                biome_id,
                // Kept for the server's operator audit log,
                // which is its only consumer; canonical
                // Bedrock definition name for `biome_id`.
                biome_name: biome_name.to_string(),
            }],
        )
    }

    // -- locate / place --------------------------------------------------------

    fn cmd_locate(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        // Bedrock syntax: /locate <feature> [useNewChunksOnly] with no
        // "structure" keyword (e.g. /locate village, /locate temple,
        // /locate buriedtreasure). Java form keeps working. A trailing
        // true/false (useNewChunksOnly) is accepted; the generator
        // search does not distinguish generated chunks, so it is
        // noted, not faked.
        let first = c.args[0].to_lowercase();
        let (kind, name_raw, rest_start) =
            if matches!(first.as_str(), "structure" | "biome" | "poi") {
                (first, c.args[1].clone(), 2usize)
            } else {
                ("structure".to_string(), c.args[0].clone(), 1usize)
            };
        // Bedrock's trailing useNewChunksOnly: the generator
        // search cannot honour it, so it is validated and
        // disclosed in the reply (the old comment claimed it
        // was "noted" but no reply ever mentioned it); any
        // other trailing junk is an error, not ignored.
        let mut locate_note = String::new();
        if let Some(v) = c
            .args
            .get(rest_start)
            .and_then(|a| velors_command::args::bedrock_bool(a))
        {
            locate_note = format!(
                " (useNewChunksOnly={} not applied yet: search does not distinguish generated chunks)",
                v
            );
        }
        let name = name_raw
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let (px, pz) = (c.sender.position.0, c.sender.position.2);
        match kind.as_str() {
            "poi" => err(
                "Points of interest are not tracked by this server (no villager POI system)",
            ),
            "structure" => {
                // Bedrock "temple" = nearest desert/jungle temple or
                // witch hut; search all three, report the nearest.
                if name == "temple" {
                    let mut best: Option<(i32, i32, i32, f32)> = None;
                    for cand in ["desert_temple", "jungle_temple", "witch_hut"] {
                        if let Some((ox, oy, oz)) =
                            ctx.locate_structure(cand, c.sender.position, c.dim)
                        {
                            let dist = ((ox as f32 - px).powi(2)
                                + (oz as f32 - pz).powi(2))
                            .sqrt();
                            if best.map(|(_, _, _, d)| dist < d).unwrap_or(true) {
                                best = Some((ox, oy, oz, dist));
                            }
                        }
                    }
                    return match best {
                        Some((ox, oy, oz, dist)) => ok(format!(
                            "The nearest minecraft:temple is at [{}, {}, {}] ({} blocks away){}",
                            ox, oy, oz, dist as i32, locate_note
                        )),
                        None => err("Could not find structure temple nearby"),
                    };
                }
                let structure = STRUCTURE_ALIASES
                    .iter()
                    .find(|(alias, _)| *alias == name)
                    .map(|(_, s)| *s);
                let structure = match structure {
                    Some(s) => s,
                    None => {
                        let mut known: Vec<&str> =
                            STRUCTURE_ALIASES.iter().map(|(_, s)| *s).collect();
                        known.sort();
                        known.dedup();
                        return err(format!(
                            "Unknown structure: {}. Try: {}",
                            name_raw,
                            known.join(", ")
                        ));
                    }
                };
                if matches!(structure, "nether_fortress" | "bastion_remnant" | "end_city") {
                    let want_dim = if structure == "end_city" { 2 } else { 1 };
                    if c.dim != want_dim {
                        return err(format!(
                            "minecraft:{} only generates in {}",
                            name,
                            bedrock_dimension_name_or_overworld(want_dim)
                        ));
                    }
                }
                match ctx.locate_structure(structure, c.sender.position, c.dim) {
                    Some((ox, oy, oz)) => {
                        let dist = ((ox as f32 - px).powi(2) + (oz as f32 - pz).powi(2)).sqrt();
                        ok(format!(
                            "The nearest minecraft:{} is at [{}, {}, {}] ({} blocks away){}",
                            name, ox, oy, oz, dist as i32, locate_note
                        ))
                    }
                    None => err(format!("Could not find structure {} nearby", name)),
                }
            }
            "biome" => {
                // Same shared resolver as /fillbiome
                // (biome_params definitions + Java aliases):
                // `hell`/`nether_wastes` -> 8,
                // `soulsand_valley`/`soul_sand_valley` -> 178,
                // `extreme_hills_mutated`/
                // `windswept_gravelly_hills` -> 131, never 20
                // (`extreme_hills_edge`). Resolving the raw
                // argument also rejects foreign/repeated
                // namespaces the old `rsplit(':')` stripped.
                let (wanted_id, wanted_name) =
                    match resolve_biome_name(&name_raw) {
                        Some(pair) => pair,
                        None => {
                            return err(format!(
                                "Unknown biome: {}",
                                name_raw
                            ))
                        }
                    };
                // Ring scan over chunk centres, like Python.
                // Match by resolved id, not string: the
                // typed name may be a Java alias (e.g.
                // `nether_wastes`) while `ctx.biome_at`
                // reports the Bedrock definition name
                // (`hell` for 8, via `worldgen::biome_name`
                // over `BEDROCK_DEFINITION_BIOMES`), so a
                // string compare against the typed spelling
                // would never match those. Id 20 is
                // `extreme_hills_edge` there and 131 is
                // `extreme_hills_mutated`, matching
                // resolve_biome_name above.
                let (pcx, pcz) = ((px / 16.0).floor() as i32, (pz / 16.0).floor() as i32);
                for ring in 0..200i32 {
                    let step = (ring / 8).max(1);
                    let mut dcx = -ring;
                    while dcx <= ring {
                        for dcz in [-ring, ring] {
                            for (cx, cz) in [(pcx + dcx, pcz + dcz), (pcx + dcz, pcz + dcx)] {
                                let (x, z) = (cx * 16 + 8, cz * 16 + 8);
                                if let Some(found) = ctx.biome_at(x, z, c.dim) {
                                    if resolve_biome_name(&found)
                                        .map(|(id, _)| id)
                                        == Some(wanted_id)
                                    {
                                        let y = ctx.surface_height(x, z, c.dim);
                                        let dist = ((x as f32 - px).powi(2)
                                            + (z as f32 - pz).powi(2))
                                        .sqrt() as i32;
                                        return ok(format!(
                                            "The nearest minecraft:{} is at [{}, {}, {}] \
                                             ({} blocks away)",
                                            wanted_name, x, y, z, dist
                                        ));
                                    }
                                }
                            }
                        }
                        dcx += step;
                    }
                }
                err(format!(
                    "Could not find biome {} nearby",
                    wanted_name
                ))
            }
            _ => unreachable!("vanilla gate owns locate kinds"),
        }
    }

    fn cmd_place(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax (kind/name/pos shape) is owned by
        // velors_command::tree_world::command_id at dispatch.
        let kind = c.args[0].to_lowercase();
        // Inline (SNBT) feature: decoded by the velors-command
        // codec owner (`codec::inline_value`, registry
        // `minecraft:worldgen/feature`) before anything is placed.
        // An invalid value is rejected with the codec error; a valid
        // one is not materialised by the Bedrock feature placer, so
        // it gets that honest error instead of an unknown-name one.
        if kind == "feature" && c.args[1].trim_start().starts_with('{') {
            let text = if c.args.len() == 5 && c.args[1].ends_with('}') {
                c.args[1].clone()
            } else {
                c.args[1..].join(" ")
            };
            return match velors_command::codec::inline_value(
                &text,
                "minecraft:worldgen/feature",
                &velors_command::Registries::default(),
            ) {
                Ok(_) => err(
                    "Inline feature decoded, but inline feature placement \
                     is not materialised on this Bedrock server; use \
                     /place feature <name>",
                ),
                Err(m) => err(format!("Invalid feature: {m}")),
            };
        }
        let name = c.args[1]
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        // Partial/invalid coordinates used to fall back to the
        // sender position and place there while claiming the
        // requested position.
        let pos = match c.args.len() {
            2 => (
                c.sender.position.0.floor(),
                c.sender.position.1.floor(),
                c.sender.position.2.floor(),
            ),
            5 => match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 2, true) {
                Some(p) => p,
                None => return err("Coordinates must be numbers"),
            },
            _ => {
                return err(
                    "Usage: /place <structure|feature|template|jigsaw> <name> [x y z]",
                )
            }
        };
        let block_pos = (pos.0 as i32, pos.1 as i32, pos.2 as i32);
        match kind.as_str() {
            "template" | "jigsaw" => err(format!(
                "/place {} needs datapack templates; this server has no datapack \
                 loader. Use /place structure or /place feature",
                kind
            )),
            "feature" => match ctx.place_feature(&name, block_pos, c.dim) {
                Ok(blocks) => ok(format!(
                    "Placed feature {} at {}, {}, {} ({} blocks)",
                    name, block_pos.0, block_pos.1, block_pos.2, blocks
                )),
                Err(e) => err(e),
            },
            "structure" => {
                let structure = STRUCTURE_ALIASES
                    .iter()
                    .find(|(alias, _)| *alias == name)
                    .map(|(_, s)| *s);
                let structure = match structure {
                    Some(s) => s,
                    None => return err(format!("Unknown structure: {}", c.args[1])),
                };
                match ctx.place_structure(structure, block_pos, c.dim) {
                    Ok(blocks) => ok(format!(
                        "Placed minecraft:{} at {}, {}, {} ({} blocks)",
                        name, block_pos.0, block_pos.1, block_pos.2, blocks
                    )),
                    Err(e) => err(format!("Placement failed: {}", e)),
                }
            }
            _ => err("Usage: /place <structure|feature|template|jigsaw> <name> [pos]"),
        }
    }

    // -- summon / damage / effect / enchant / xp -------------------------------

    fn cmd_summon(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let mut kind = c.args[0].to_lowercase();
        if !kind.contains(':') {
            kind = velors_items::recipe_sources::qualified(&kind);
        } else if !kind.starts_with("minecraft:") {
            // `foo:zombie` used to pass on its short name and
            // claim a summon the server cannot spawn.
            return err(format!("Unknown entity type: {}", c.args[0]));
        }
        let short = kind.rsplit(':').next().unwrap_or("").to_string();
        if !SUMMONABLE_ENTITIES.contains(&short.as_str()) {
            return err(format!("Unknown entity type: {}", c.args[0]));
        }
        // Bedrock forms:
        //   /summon <entity> [spawnPos] [spawnEvent] [nameTag]
        //   /summon <entity> <nameTag> [spawnPos]
        // spawnEvent/nameTag are parsed and validated; the
        // Summon effect cannot carry them yet, so the result
        // warns instead of silently dropping them.
        let is_coord = |token: &str| {
            token.starts_with('~')
                || token.starts_with('^')
                || velors_command::args::java_parse_double(token).is_some()
        };
        let (pos, spawn_event, name_tag) =
            if c.args.len() >= 2 && !is_coord(&c.args[1]) {
                // nameTag-first form.
                let pos = if c.args.len() >= 5 {
                    match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 2, false) {
                        Some(p) => p,
                        None => return err("Coordinates must be numbers"),
                    }
                } else {
                    c.sender.position
                };
                (pos, None, Some(c.args[1].trim_matches('"').to_string()))
            } else {
                let pos = if c.args.len() >= 4 {
                    match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 1, false) {
                        Some(p) => p,
                        None => return err("Coordinates must be numbers"),
                    }
                } else {
                    c.sender.position
                };
                let spawn_event = match c.args.get(4) {
                    Some(token) => match velors_command::args::bedrock_id(token) {
                        Some(id) => Some(id),
                        None => {
                            return err(format!("Invalid spawn event: {}", token))
                        }
                    },
                    None => None,
                };
                let name_tag = c
                    .args
                    .get(5)
                    .map(|t| t.trim_matches('"').to_string());
                (pos, spawn_event, name_tag)
            };
        let message = match short.as_str() {
            "item" => format!(
                "Summoned new Item at {:.1}, {:.1}, {:.1}",
                pos.0, pos.1, pos.2
            ),
            "experience_orb" => "Summoned experience orb (7 XP)".into(),
            "lightning_bolt" => format!(
                "Summoned lightning at {:.1}, {:.1}, {:.1}",
                pos.0, pos.1, pos.2
            ),
            _ => format!(
                "Summoned new {} at {:.1}, {:.1}, {:.1}",
                short, pos.0, pos.1, pos.2
            ),
        };
        let mut result = ok_fx(
            message,
            vec![Effect::Summon {
                kind,
                position: pos,
                dimension: c.dim,
            }],
        );
        if spawn_event.is_some() || name_tag.is_some() {
            result.messages.push((
                true,
                format!(
                    "Warning: spawnEvent {} / nameTag {} are not applied to the spawned entity yet",
                    spawn_event.as_deref().unwrap_or("-"),
                    name_tag.as_deref().unwrap_or("-")
                ),
            ));
        }
        result
    }

    fn cmd_damage(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock (Microsoft Learn "damage Command"):
        // /damage <target> <amount:int> [cause:DamageCause] and
        // /damage <target> <amount:int> <cause> entity <damager>.
        // Amount is an int (a float like 2.5 used to apply), the
        // cause is validated against the DamageCause enum (junk
        // used to reach the server verbatim), and the default
        // cause is `none`, not `generic`.
        // Syntax (arity, DamageCause enum, `entity` literal) is
        // owned by velors_command::tree_world::command_id at
        // dispatch; the int amount below is the Bedrock semantic
        // the Java float argument does not enforce.
        let entities = self.entities(c.sender, &c.args[0]);
        if entities.is_empty() {
            return err("No entity was found");
        }
        let amount: i32 = match velors_command::args::bedrock_int(&c.args[1], i32::MIN, i32::MAX) {
            Some(v) if v >= 0 => v,
            _ => return err("Amount must be a non-negative integer"),
        };
        let cause = match c.args.get(2) {
            Some(a) => a.to_lowercase(),
            None => "none".to_string(),
        };
        // entity <damager>: validated to exactly one entity,
        // but Effect::Damage carries no damager channel, so
        // attribution is disclosed as not applied yet in the
        // reply, never silently dropped (see COMMAND_STATUS).
        let mut note = String::new();
        if c.args.len() == 5 {
            let damagers = self.entities(c.sender, &c.args[4]);
            if damagers.len() != 1 {
                return err("Damager must match exactly one entity");
            }
            note = format!(
                "; damager {} validated but not attributed yet",
                damagers[0].name
            );
        }
        let effects = entities
            .iter()
            .map(|t| Effect::Damage {
                target: t.id,
                amount: amount as f32,
                cause: cause.clone(),
            })
            .collect();
        ok_fx(
            format!(
                "Applied {} damage to {} {}{}",
                amount,
                entities.len(),
                entity_word(entities.len()),
                note
            ),
            effects,
        )
    }

    fn cmd_effect(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        // Bedrock syntax: /effect <player> <effect> [seconds]
        // [amplifier] [hideParticles] and /effect <player> clear
        // [effect]. Java form /effect <give|clear> <player> ...
        // also accepted (072-wave2-D: "@s speed" parsed the
        // selector as the action and "speed" as the player).
        let first = c.args[0].to_lowercase();
        let (action, target_arg, base) =
            if first == "give" || first == "clear" {
                (first, c.args[1].clone(), 2usize)
            } else if c.args[1].eq_ignore_ascii_case("clear") {
                ("clear".to_string(), c.args[0].clone(), 2usize)
            } else {
                ("give".to_string(), c.args[0].clone(), 1usize)
            };
        let targets = self.targets(c.sender, Some(&target_arg));
        if targets.is_empty() {
            return err("No player was found");
        }
        let resolve_effect = |raw: &str| -> Option<String> {
            let short = raw.rsplit(':').next().unwrap_or(raw).to_lowercase();
            let name = EFFECT_ALIASES
                .iter()
                .find(|(a, _)| *a == short)
                .map(|(_, n)| n.to_string())
                .unwrap_or(short);
            if packets::effect_id(&name).is_some() {
                Some(name)
            } else {
                None
            }
        };
        if action == "clear" {
            let name = if c.args.len() > base {
                match resolve_effect(&c.args[base]) {
                    Some(n) => Some(n),
                    None => return err(format!("Unknown effect: {}", c.args[base])),
                }
            } else {
                None
            };
            let mut removed = 0;
            let mut effects = Vec::new();
            for target in &targets {
                removed += target
                    .effects
                    .iter()
                    .filter(|(n, _, _)| name.as_deref().map(|w| w == n).unwrap_or(true))
                    .count();
                effects.push(Effect::ClearEffects {
                    target: target.id,
                    effect: name.clone(),
                });
            }
            return ok_fx(
                format!(
                    "Removed {} effect(s) from {} player(s)",
                    removed,
                    targets.len()
                ),
                effects,
            );
        }
        let name = match resolve_effect(&c.args[base]) {
            Some(n) => n,
            None => return err(format!("Unknown effect: {}", c.args[base])),
        };
        let seconds: i64 = c
            .args
            .get(base + 1)
            .and_then(|a| velors_core::text::parse_java_long(a))
            .unwrap_or(30);
        let amplifier: i32 = c
            .args
            .get(base + 2)
            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
            .unwrap_or(0);
        let hide = c
            .args
            .get(base + 3)
            .and_then(|a| velors_command::args::bedrock_bool(a))
            .unwrap_or(false);
        // Bedrock treats seconds above 1000000 as 1000000;
        // clamping here also keeps the server arm's
        // seconds * 20 tick conversion from overflowing on
        // a huge typed value. Disclosed in the reply below.
        let capped = seconds > 1_000_000;
        let seconds = seconds.min(1_000_000);
        let effects = targets
            .iter()
            .map(|t| Effect::ApplyEffect {
                target: t.id,
                effect: name.clone(),
                amplifier,
                seconds,
                hide_particles: hide,
            })
            .collect();
        ok_fx(
            format!(
                "Applied effect {} to {} player(s) for {} second(s){}",
                name,
                targets.len(),
                seconds,
                if capped {
                    " (seconds capped at 1000000, as in Bedrock)"
                } else {
                    ""
                }
            ),
            effects,
        )
    }

    fn cmd_enchant(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let name = c.args[1]
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let max_level = match ENCHANTMENTS.iter().find(|(n, _)| *n == name) {
            Some((_, max)) => *max,
            None => return err(format!("Unknown enchantment: {}", c.args[1])),
        };
        let level: i32 = c
            .args
            .get(2)
            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
            .unwrap_or(1);
        if level > max_level {
            return err(format!(
                "Level must be between 1 and {} for {}",
                max_level, name
            ));
        }
        let mut effects = Vec::new();
        for target in &targets {
            if target.held_item().is_some() {
                effects.push(Effect::EnchantHeld {
                    target: target.id,
                    enchantment: name.clone(),
                    level,
                });
            }
        }
        if effects.is_empty() {
            return err("Target is not holding an item");
        }
        let enchanted = effects.len();
        let skipped = targets.len() - enchanted;
        ok_fx(
            format!(
                "Enchanted held item with {} {} for {} player(s){} \
                 (stored on item; tooltip NBT not encoded)",
                name,
                level,
                enchanted,
                if skipped > 0 {
                    format!(
                        " ({} target(s) skipped: not holding an item)",
                        skipped
                    )
                } else {
                    String::new()
                }
            ),
            effects,
        )
    }

    fn cmd_xp(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock syntax (Microsoft Learn, "xp Command";
        // docs/audit-freeze/plan-xp.md step 5):
        //   /xp <amount: int> [player: target]
        //   /xp <amount: int>L [player: target]
        // The player defaults to the executor. Negative
        // points fail in Bedrock ("Cannot give player
        // negative experience points"); negative levels
        // subtract. The Java add|set|query form stays as a
        // validated extension (unknown action/type still
        // errors, never falls through to add/points). Both
        // Bedrock forms are advertised: points as the int
        // amount overload, levels as Suffixed("L") through
        // the packets suffix table, so the <amount>L token
        // parsed below is what the client sends (see
        // COMMAND_STATUS "xp").
        // Shape owned by the vanilla gate in dispatch.
        let bedrock_amount = {
            let raw = c.args[0].as_str();
            let (digits, levels) = match raw.strip_suffix(['L', 'l']) {
                Some(d) => (d, true),
                None => (raw, false),
            };
            velors_command::args::bedrock_int(digits, i32::MIN, i32::MAX).map(|v| (v as i64, levels))
        };
        let (action, targets, amount, kind) =
            if let Some((amount, levels)) = bedrock_amount {
                if !levels && amount < 0 {
                    return err(
                        "Cannot give player negative experience points",
                    );
                }
                // No player argument defaults to the
                // executor, which must be a player (a
                // console/command-block executor fails in
                // vanilla instead of granting a phantom).
                if c.args.len() == 1
                    && !self.snap.players.iter().any(|pl| pl.id == c.sender.id)
                {
                    return err(
                        "Usage: /xp <amount>[L] <player> (executor is not a player)",
                    );
                }
                let targets =
                    self.targets(c.sender, c.args.get(1).map(|s| s.as_str()));
                if targets.is_empty() {
                    return err("No player was found");
                }
                (
                    "add".to_string(),
                    targets,
                    amount,
                    if levels { "levels" } else { "points" }.to_string(),
                )
            } else {
                let action = c.args[0].to_lowercase();
                let targets = self.targets(c.sender, Some(&c.args[1]));
                if targets.is_empty() {
                    return err("No player was found");
                }
                if action == "query" {
                    let messages = targets
                        .iter()
                        .map(|t| {
                            let (level, progress) =
                                packets::xp_level_and_progress(t.xp_total);
                            (
                                true,
                                format!(
                                    "{} has {} experience point(s) (level {}, {}% to next)",
                                    t.name,
                                    t.xp_total,
                                    level,
                                    (progress * 100.0) as i32
                                ),
                            )
                        })
                        .collect();
                    return CommandResult {
                        success: true,
                        messages,
                        effects: Vec::new(),
                    };
                }
                let amount: i64 =
                    velors_core::text::parse_java_long(&c.args[2]).unwrap_or(0);
                let kind = c
                    .args
                    .get(3)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| "points".into());
                (action, targets, amount, kind)
            };
        // The level attribute declares max 24791 (plan-xp
        // P0): cap totals there so an unbounded amount
        // cannot hang/overflow the O(level) curve on the
        // next attributes send. Clamps are disclosed in
        // the reply, not silent.
        let max_total = packets::xp_total_for_level(24791);
        let mut effects = Vec::new();
        let mut floored = false;
        let mut capped = false;
        for target in &targets {
            let raw_total = if kind == "levels" {
                let (level, progress) =
                    packets::xp_level_and_progress(target.xp_total);
                let new_level = if action == "set" {
                    amount
                } else {
                    level.saturating_add(amount)
                };
                if new_level < 0 {
                    floored = true;
                    0
                } else if new_level > 24791 {
                    capped = true;
                    max_total
                } else {
                    // Vanilla scales the experience-bar
                    // progress proportionally when the
                    // level changes instead of discarding
                    // it into the level start.
                    let base = packets::xp_total_for_level(new_level);
                    let span =
                        packets::xp_total_for_level(new_level + 1) - base;
                    base + (progress as f64 * span as f64) as i64
                }
            } else if action == "set" {
                amount
            } else {
                target.xp_total.saturating_add(amount)
            };
            floored |= raw_total < 0;
            capped |= raw_total > max_total;
            let total = raw_total.clamp(0, max_total);
            effects.push(Effect::SetXp {
                target: target.id,
                total,
            });
            self.update_player(target.id, |p| p.xp_total = total);
        }
        ok_fx(
            format!(
                "{} {} experience {} for {} player(s)",
                if action == "set" { "Set" } else { "Gave" },
                amount,
                kind,
                targets.len()
            ) + if floored {
                " (floored at 0 total XP)"
            } else {
                ""
            } + if capped {
                " (capped at the level-24791 maximum total XP)"
            } else {
                ""
            },
            effects,
        )
    }
}

impl Exec {
    // -- attribute / item / loot --------------------------------------------

    fn cmd_attribute(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /attribute <target> <attribute> [get|base|modifier] ...");
        }
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        // Canonicalize the argument as written through the supplier
        // row, so a Bedrock wire spelling (minecraft:health) acts on
        // max_health downstream while a foreign namespace
        // (custom:max_health) stays unknown instead of being
        // stripped into this supplier's attribute.
        let name = match velors_world::attributes::entity::bedrock_player_attribute(&c.args[1]) {
            Some(row) => row.name.to_string(),
            None => {
                let mut known: Vec<&str> =
                    velors_world::attributes::entity::BEDROCK_PLAYER_ATTRIBUTES
                        .iter()
                        .map(|row| row.name)
                        .collect();
                known.sort();
                return err(format!(
                    "Unknown attribute: {}. Try: {}",
                    c.args[1],
                    known.join(", ")
                ));
            }
        };
        let action = c
            .args
            .get(2)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "get".into());
        match action.as_str() {
            "get" => {
                if c.args.len() > 4 {
                    return err("Usage: /attribute <target> <attribute> get [scale]");
                }
                let scale: f32 = match c.args.get(3) {
                    Some(a) => match velors_command::args::bedrock_float(a, f32::MIN, f32::MAX) {
                        Some(v) => v,
                        _ => return err("Scale must be a finite number"),
                    },
                    None => 1.0,
                };
                CommandResult {
                    success: true,
                    messages: targets
                        .iter()
                        .map(|t| {
                            (
                                true,
                                format!(
                                    "{} {} = {}",
                                    t.name,
                                    name,
                                    velors_core::java_number::float_to_string(t.attribute(&name) * scale)
                                ),
                            )
                        })
                        .collect(),
                    effects: Vec::new(),
                }
            }
            "base" => {
                let sub = c
                    .args
                    .get(3)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| "get".into());
                if sub == "get" && c.args.len() <= 5 {
                    let scale: f32 = match c.args.get(4) {
                        Some(a) => match velors_command::args::bedrock_float(a, f32::MIN, f32::MAX) {
                            Some(v) => v,
                            _ => return err("Scale must be a finite number"),
                        },
                        None => 1.0,
                    };
                    return CommandResult {
                        success: true,
                        messages: targets
                            .iter()
                            .map(|t| {
                                (
                                    true,
                                    format!(
                                        "{} base {} = {}",
                                        t.name,
                                        name,
                                        velors_core::java_number::float_to_string(t.attribute(&name) * scale)
                                    ),
                                )
                            })
                            .collect(),
                        effects: Vec::new(),
                    };
                }
                if sub == "set" && c.args.len() == 5 {
                    let value: f32 = match velors_command::args::bedrock_float(&c.args[4], f32::MIN, f32::MAX) {
                        Some(v) => v,
                        _ => return err("Value must be a finite number"),
                    };
                    let effects = targets
                        .iter()
                        .map(|t| Effect::SetAttribute {
                            target: t.id,
                            name: name.clone(),
                            value,
                        })
                        .collect();
                    return ok_fx(
                        format!(
                            "Set base {} to {} for {} player(s)",
                            name,
                            velors_core::java_number::float_to_string(value),
                            targets.len()
                        ),
                        effects,
                    );
                }
                err("Usage: /attribute <target> <attribute> base <get|set> [value]")
            }
            "modifier" => {
                let sub = c
                    .args
                    .get(3)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_default();
                if sub == "add" && c.args.len() == 7 {
                    let amount: f32 = match velors_command::args::bedrock_float(&c.args[5], f32::MIN, f32::MAX) {
                        Some(v) => v,
                        _ => return err("Amount must be a finite number"),
                    };
                    let operation = c.args[6].clone();
                    if !matches!(
                        operation.as_str(),
                        "add_value"
                            | "add_multiplied_base"
                            | "add_multiplied_total"
                    ) {
                        return err(format!(
                            "Unknown modifier operation: {} (add_value|add_multiplied_base|add_multiplied_total)",
                            operation
                        ));
                    }
                    let mut effects = Vec::new();
                    for target in &targets {
                        let base = target.attribute(&name);
                        // Operation validated above; the
                        // SetAttribute companion is what makes
                        // the value live (the server's
                        // AttributeModifier arm only records
                        // the modifier name).
                        let value = match operation.as_str() {
                            "add_value" => base + amount,
                            _ => base * (1.0 + amount),
                        };
                        effects.push(Effect::AttributeModifier {
                            target: target.id,
                            name: name.clone(),
                            modifier: c.args[4].clone(),
                            amount,
                            operation: operation.clone(),
                        });
                        effects.push(Effect::SetAttribute {
                            target: target.id,
                            name: name.clone(),
                            value,
                        });
                    }
                    return ok_fx(
                        format!("Added modifier {} to {}", c.args[4], name),
                        effects,
                    );
                }
                if sub == "remove" && c.args.len() == 5 {
                    let mut effects = Vec::new();
                    for target in &targets {
                        if target.attr_modifiers.contains(&c.args[4]) {
                            effects.push(Effect::RemoveAttributeModifier {
                                target: target.id,
                                modifier: c.args[4].clone(),
                            });
                        }
                    }
                    if effects.is_empty() {
                        return err("No such modifier");
                    }
                    return ok_fx(
                        format!(
                            "Removed modifier {} (base value kept; re-set base to undo)",
                            c.args[4]
                        ),
                        effects,
                    );
                }
                if sub == "value" && c.args.len() == 6 && c.args[4] == "get" {
                    // The snapshot carries modifier names only,
                    // not amounts: reporting the attribute value
                    // here (the old behaviour) invented a
                    // modifier value. Fail honestly instead.
                    let modifier = &c.args[5];
                    if !targets
                        .iter()
                        .any(|t| t.attr_modifiers.contains(modifier))
                    {
                        return err("No such modifier");
                    }
                    return err(format!(
                        "Modifier {} amount is not in the command snapshot \
                         (names only); use /attribute <target> {} get for the \
                         resulting value",
                        modifier, name
                    ));
                }
                err("Usage: /attribute <target> <attribute> modifier <add|remove|value get> ...")
            }
            _ => err(format!("Unknown attribute action: {}", action)),
        }
    }

    fn cmd_item(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax (arity/action/slot/count bounds) is owned by
        // velors_command::tree_misc::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        if c.args[1].to_lowercase() == "block" {
            return err("Block containers (chests etc.) are not implemented on this server");
        }
        let mut rest: &[String] = &c.args[1..];
        if rest.first().map(|s| s.to_lowercase()) == Some("entity".into()) {
            rest = &rest[1..];
        }
        let targets = self.targets(c.sender, Some(&rest[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let slot_name = rest[1].clone();
        // Slot syntax: upstream ArgType::Slots via bedrock_slots;
        // the inventory lookup below still decides which of these
        // slots this server can apply.
        if velors_command::args::bedrock_slots(&slot_name).is_none() {
            return err(format!("Unknown slot: {}", slot_name));
        }
        match action.as_str() {
            "replace" => {
                let mut tail: &[String] = &rest[2..];
                if tail.first().map(|s| s.to_lowercase()) == Some("with".into()) {
                    tail = &tail[1..];
                }
                let item_name = match inventory::resolve_item_name(&tail[0]) {
                    Some(n) => n,
                    None => return err(format!("Unknown item: {}", tail[0])),
                };
                // A bogus count used to default to 1 and a
                // non-positive one clamped to 1, while the
                // reply claimed the typed count.
                let count: i32 = match tail.get(1) {
                    Some(a) => match velors_command::args::bedrock_int(a, i32::MIN, i32::MAX) {
                        Some(v) if v >= 1 => v,
                        _ => return err("Count must be a positive number"),
                    },
                    None => 1,
                };
                let mut effects = Vec::new();
                for target in &targets {
                    let mut inv = Inventory::new(target.gamemode);
                    inv.selected_slot = target.selected_slot;
                    let slot = match inv.slot_index(&slot_name) {
                        Some(s) => s,
                        None => return err(format!("Unknown slot: {}", slot_name)),
                    };
                    effects.push(Effect::SetItemSlot {
                        target: target.id,
                        slot,
                        stack: Some(ItemStack::new(&item_name, count, 0)),
                    });
                }
                ok_fx(
                    format!(
                        "Replaced slot {} with {} x{} for {} player(s)",
                        slot_name,
                        item_name,
                        count,
                        targets.len()
                    ),
                    effects,
                )
            }
            "modify" => {
                let modifier = rest[2..].join(" ");
                // Inline (SNBT) modifiers are decoded by the
                // velors-command codec owner
                // (`codec::inline_item_modifier`, registry
                // `minecraft:item_modifier`) before any effect:
                // an invalid inline modifier is rejected with
                // the codec error, and a decoded set_count is
                // the count applied below. The old local
                // brace-stripping token scan no longer parses
                // SNBT (it accepted any integer anywhere in the
                // braces); it remains only for the Bedrock
                // `count <n>` word form.
                let inline = if modifier
                    .trim_start()
                    .starts_with(['{', '['])
                {
                    match velors_command::codec::inline_item_modifier(
                        &modifier,
                        &velors_command::Registries::default(),
                    ) {
                        Ok(m) => Some(m),
                        Err(m) => {
                            return err(format!(
                                "Invalid item modifier: {m}"
                            ))
                        }
                    }
                } else {
                    None
                };
                // Production audit: the server's ModifyItem arm
                // applies count only and drops custom_name
                // (`custom_name: ..`), so custom_name must
                // never count as changed or claim success.
                let wants_custom_name = match &inline {
                    Some(m) => m.custom_name,
                    None => {
                        modifier.contains("custom_name")
                            || modifier.contains("CustomName")
                    }
                };
                let mut changed = 0;
                let mut effects = Vec::new();
                for target in &targets {
                    let mut inv = Inventory::new(target.gamemode);
                    inv.selected_slot = target.selected_slot;
                    inv.inventory = target.inventory.clone();
                    inv.inventory.resize(36, None);
                    let slot = match inv.slot_index(&slot_name) {
                        Some(s @ SlotRef::Inventory(_)) => s,
                        _ => continue,
                    };
                    let Some(current) = inv.get_ref(slot) else {
                        continue;
                    };
                    let mut count = None;
                    let mut custom_name = None;
                    if let Some(m) = &inline {
                        // set/add/limit operations fold against this
                        // target stack's current count.
                        count = m.count_from(current.count);
                    } else if modifier.contains("count") {
                        for token in modifier.split_whitespace() {
                            if let Some(v) = velors_command::args::bedrock_int(token, i32::MIN, i32::MAX) {
                                count = Some(v);
                                break;
                            }
                        }
                    }
                    if count.is_some() {
                        changed += 1;
                    }
                    if wants_custom_name {
                        // Carried for the integrator, not
                        // counted: nothing applies it yet.
                        custom_name = Some(modifier.clone());
                    }
                    if count.is_some() || custom_name.is_some() {
                        effects.push(Effect::ModifyItem {
                            target: target.id,
                            slot,
                            count,
                            custom_name,
                        });
                    }
                }
                if changed == 0 {
                    return err(if wants_custom_name {
                        "custom_name modify is not applied yet: the server item-modify path applies count only"
                    } else {
                        "Nothing to modify (supported: count in the modifier)"
                    });
                }
                if wants_custom_name {
                    return CommandResult {
                        success: true,
                        messages: vec![
                            (true, format!("Modified {} item(s)", changed)),
                            (
                                false,
                                "Warning: custom_name was not applied (server item-modify path applies count only)"
                                    .to_string(),
                            ),
                        ],
                        effects,
                    };
                }
                ok_fx(format!("Modified {} item(s)", changed), effects)
            }
            _ => err(format!("Unknown item action: {}", action)),
        }
    }

    /// Roll `/loot` by delegating to the single owner of loot
    /// definitions and roll-time aliasing, `crate::structures`
    /// (`REAL_LOOT_TABLES` + `roll_real_loot_table`, delegation
    /// contract Telegram 2036). Owner count (BH wave5
    /// reconciliation): 49 definitions = 38 identity tables
    /// (incl. `spawn_bonus_chest`, the 38th) + 11 generic
    /// dagger stopgaps (`simple_dungeon`, `desert_pyramid`,
    /// `jungle_temple`, `shipwreck`, `village`, `stronghold`,
    /// `end_city`, `ancient_city`, `mineshaft`,
    /// `nether_fortress`, `bastion`) -- not "49 real tables";
    /// the dagger 11 are not BDS transcriptions. This file
    /// must not keep a
    /// duplicated or generic table copy: the old local 9-table
    /// approximation (incl. a local `fishing` table structures
    /// does not define) is deleted, and an id structures does
    /// not know is `None` here -- the caller reports it as an
    /// honest error, never a generic substitute (no
    /// `village_whatever` -> `village` collapse).
    ///
    /// Call-site adaptation only: trim/lowercase the typed id,
    /// consult the owner's alias map first
    /// (`loot_definition_key`), and accept an exact bare
    /// definition name from the owner's table (the names the
    /// error message lists, e.g. `village_weaponsmith`, whose
    /// emitted id is `village/village_weaponsmith`). The seed
    /// is one draw from the command RNG, so the roll still
    /// varies per command while staying reproducible from the
    /// snapshot seed. `RolledLoot` adapts to `ItemStack` as
    /// name/count/meta; enchant, exploration-map and
    /// set-damage intent (`flags`/`ench_levels`) has no field
    /// on the command stack and is not materialised -- flagged
    /// in the `loot` status row, not silent.
    fn roll_loot(&mut self, table_name: &str) -> Option<Vec<ItemStack>> {
        let norm = table_name.trim().to_lowercase();
        // The owner's `loot_definition_key` also folds generic
        // split ids (`stronghold_*`, `stronghold/<x>`,
        // `bastion/<x>`) onto the dagger stopgaps -- that fold
        // exists for old saves/stored ids, not for a typed
        // `/loot` table: `stronghold_whatever` is an unknown
        // table here, never a generic substitute. Refuse the
        // generic shapes before delegating; the exact split
        // ids the owner actually emits
        // (`stronghold_library`/`_crossing`/`_corridor`, from
        // its own ALL_EMITTED_LOOT_IDS) keep their alias.
        {
            let mut key =
                norm.strip_prefix("minecraft:").unwrap_or(&norm);
            for prefix in [
                "chests/",
                "dispensers/",
                "entities/",
                "archaeology/",
                "gameplay/",
            ] {
                if let Some(rest) = key.strip_prefix(prefix) {
                    key = rest;
                    break;
                }
            }
            let last = key.rsplit('/').next().unwrap_or(key);
            let exact_split =
                crate::structures::ALL_EMITTED_LOOT_IDS
                    .iter()
                    .any(|id| {
                        id.rsplit('/').next() == Some(last)
                    });
            if key.starts_with("stronghold/")
                || key.starts_with("bastion/")
                || (last.starts_with("stronghold_")
                    && !exact_split)
            {
                return None;
            }
        }
        let roll_id =
            if crate::structures::loot_definition_key(&norm).is_some() {
                norm
            } else {
                let candidate =
                    norm.strip_prefix("minecraft:").unwrap_or(&norm);
                let def = crate::structures::loot_table_def(candidate)?;
                if def.name.starts_with("village_") {
                    format!("village/{}", def.name)
                } else {
                    def.name.to_string()
                }
            };
        let seed = self.rng.next_u64() as i64;
        let rolled =
            crate::structures::roll_real_loot_table(&roll_id, seed)?;
        Some(
            rolled
                .into_iter()
                .map(|r| {
                    ItemStack::new(
                        r.item,
                        r.count.max(1),
                        r.meta.max(0) as u32,
                    )
                })
                .collect(),
        )
    }

    /// Known-table list for `/loot` errors, derived from the
    /// owner's definitions so it can never drift from what
    /// `roll_loot` actually accepts.
    fn known_loot_tables() -> String {
        crate::structures::REAL_LOOT_TABLES
            .iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn cmd_loot(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax is owned by velors_command::tree_world::command_id
        // at dispatch; only the supported-source limit is local.
        let action = c.args[0].to_lowercase();
        if action == "insert" {
            return err("Block containers (chests etc.) are not implemented on this server");
        }
        let loot_idx = c
            .args
            .iter()
            .position(|a| a.to_lowercase() == "loot");
        let Some(loot_idx) = loot_idx.filter(|idx| idx + 1 < c.args.len()) else {
            return err(format!(
                "Only 'loot <table>' sources are supported. Known tables \
                 (structures REAL_LOOT_TABLES): {}",
                Self::known_loot_tables()
            ));
        };
        // An inline (SNBT) table may contain spaces, so it is the
        // whole tail after the `loot` source keyword (syntax shape
        // is tree_world's, at dispatch); an id-form table is the
        // single token there.
        let table_text = c.args[loot_idx + 1..].join(" ");
        // Inline tables are decoded by the velors-command codec
        // owner (`codec::inline_value`, registry
        // `minecraft:loot_table`) before any effect: an invalid
        // inline table is rejected with the codec error. The
        // validated table is then rolled for real by the Velors
        // loot owner (`velors_world::loot::bedrock_roll_inline`:
        // weighted choice, conditions and functions run; entries
        // needing a loaded catalog are an honest error), seeded
        // from the command RNG like `roll_loot`. Id-form tables
        // keep rolling through structures `roll_loot`.
        let (table, items) = if table_text.trim_start().starts_with('{') {
            let tag = match velors_command::codec::inline_value(
                &table_text,
                "minecraft:loot_table",
                &velors_command::Registries::default(),
            ) {
                Ok(Some(tag)) => tag,
                Ok(None) => return err("Invalid loot table: not an inline table"),
                Err(m) => return err(format!("Invalid loot table: {m}")),
            };
            let table_json = match velors_core::json_nbt::tag_to_json(&tag) {
                Ok(value) => value,
                Err(e) => return err(format!("Invalid loot table: {e}")),
            };
            let seed = self.rng.next_u64() as i64;
            let rolled = match velors_world::loot::bedrock_roll_inline(&table_json, seed) {
                Ok(rolled) => rolled,
                Err(m) => return err(format!("Invalid loot table: {m}")),
            };
            let mut stacks = Vec::new();
            for stack in rolled {
                let Some(item_name) = inventory::resolve_item_name(&stack.item) else {
                    return err(format!(
                        "Unknown item in inline loot table: {}",
                        stack.item
                    ));
                };
                stacks.push(ItemStack::new(
                    &item_name,
                    stack.count,
                    stack.damage.max(0) as u32,
                ));
            }
            ("inline loot table".to_string(), stacks)
        } else {
            let table = c.args[loot_idx + 1].clone();
            let items = match self.roll_loot(&table) {
                Some(items) => items,
                None => {
                    return err(format!(
                        "Unknown loot table: {}. No generic fallback is \
                         substituted. Known tables (structures \
                         REAL_LOOT_TABLES): {}",
                        table,
                        Self::known_loot_tables()
                    ))
                }
            };
            (table, items)
        };
        match action.as_str() {
            "give" => {
                let targets = self.targets(c.sender, Some(&c.args[1]));
                if targets.is_empty() {
                    return err("No player was found");
                }
                let mut given = 0;
                let mut effects = Vec::new();
                for target in &targets {
                    for stack in &items {
                        given += stack.count;
                        effects.push(Effect::Give {
                            target: target.id,
                            stack: stack.clone(),
                        });
                    }
                }
                ok_fx(
                    format!(
                        "Gave {} item(s) from {} to {} player(s)",
                        given,
                        table,
                        targets.len()
                    ),
                    effects,
                )
            }
            "spawn" => {
                let pos = match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 1, false) {
                    Some(p) => p,
                    None => return err("Usage: /loot spawn <x> <y> <z> loot <table>"),
                };
                let count = items.len();
                let effects = items
                    .into_iter()
                    .map(|stack| Effect::DropItem {
                        stack,
                        position: pos,
                    })
                    .collect();
                ok_fx(
                    format!(
                        "Dropped {} stack(s) from {} at {:.0}, {:.0}, {:.0}",
                        count, table, pos.0, pos.1, pos.2
                    ),
                    effects,
                )
            }
            "replace" => err(
                "Use /loot give or /loot spawn; slot replacement from loot is not supported",
            ),
            _ => err(format!("Unknown loot action: {}", action)),
        }
    }

    // -- messages / title / sound / particle ----------------------------------

    fn cmd_msg(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let message = c.args[1..].join(" ");
        let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
        ok_fx(
            format!("You whisper to {}: {}", names.join(", "), message),
            vec![Effect::Message {
                targets: ids(&targets),
                text: format!("{} whispers to you: {}", c.sender.name, message),
            }],
        )
    }

    fn cmd_teammsg(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_misc::command_id at dispatch.
        let team = match &c.sender.team {
            Some(t) => t.clone(),
            None => return err("You are not on a team"),
        };
        let message = c.args.join(" ");
        let members: Vec<&EntityRef> = self
            .snap
            .players
            .iter()
            .filter(|p| p.team.as_deref() == Some(team.as_str()))
            .collect();
        let sent = members.len();
        ok_fx(
            format!("Sent team message to {} member(s)", sent),
            vec![Effect::Message {
                targets: members.iter().map(|p| p.id).collect(),
                text: format!("[{}] <{}> {}", team, c.sender.name, message),
            }],
        )
    }

    fn cmd_tellraw(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let text = velors_command::component::bedrock_plain_text(&c.args[1..].join(" "));
        ok_fx(
            format!("Sent message to {} player(s)", targets.len()),
            vec![Effect::Message {
                targets: ids(&targets),
                text,
            }],
        )
    }

    fn cmd_title(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch (title and
        // titleraw alike).
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let action = c.args[1].to_lowercase();
        let (text, times) = match action.as_str() {
            "clear" | "reset" => (String::new(), None),
            "times" => {
                let parsed = (|| {
                    Some((
                        velors_core::text::parse_java_long(c.args.get(2)?)?,
                        velors_core::text::parse_java_long(c.args.get(3)?)?,
                        velors_core::text::parse_java_long(c.args.get(4)?)?,
                    ))
                })();
                (String::new(), parsed)
            }
            "title" | "subtitle" | "actionbar" => {
                (velors_command::component::bedrock_plain_text(&c.args[2..].join(" ")), None)
            }
            _ => unreachable!("vanilla gate owns title actions"),
        };
        ok_fx(
            format!("Title {} sent to {} player(s)", action, targets.len()),
            vec![Effect::Title {
                targets: ids(&targets),
                action,
                text,
                times,
            }],
        )
    }

    fn cmd_playsound(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /playsound <sound> [player] [position] [volume] [pitch] [minimumVolume]");
        }
        let sound = c.args[0].clone();
        let mut rest: &[String] = &c.args[1..];
        const SOURCES: &[&str] = &[
            "master", "music", "record", "weather", "block", "hostile", "neutral",
            "player", "ambient", "voice",
        ];
        // Effect::PlaySound has no source channel: a Java
        // source token is accepted but disclosed as not
        // applied, never silently dropped.
        let mut source: Option<String> = None;
        if rest
            .first()
            .map(|s| SOURCES.contains(&s.to_lowercase().as_str()))
            .unwrap_or(false)
        {
            source = Some(rest[0].to_lowercase());
            rest = &rest[1..];
        }
        let mut targets = vec![c.sender.clone()];
        if let Some(first) = rest.first() {
            if velors_command::args::bedrock_coord(first, 0.0).is_none() {
                let found = self.targets(c.sender, Some(first));
                if found.is_empty() {
                    return err("No player was found");
                }
                targets = found;
                rest = &rest[1..];
            }
        }
        let pos = self.pos_args_anchor(c.sender, c.anchor_eyes, rest, 0, false);
        if pos.is_none()
            && rest
                .first()
                .is_some_and(|a| a.starts_with('~') || a.starts_with('^'))
        {
            // Relative-coordinate junk used to be read as the
            // volume and the sound played at the target.
            return err("Coordinates must be numbers");
        }
        let tail: &[String] = if pos.is_some() {
            &rest[3.min(rest.len())..]
        } else {
            rest
        };
        let volume: f32 = match tail.first() {
            Some(a) => match velors_command::args::bedrock_float(a, f32::MIN, f32::MAX) {
                Some(v) if v >= 0.0 => v,
                _ => return err("Volume must be a non-negative number"),
            },
            None => 1.0,
        };
        let pitch: f32 = match tail.get(1) {
            Some(a) => match velors_command::args::bedrock_float(a, f32::MIN, f32::MAX) {
                Some(v) if v >= 0.0 => v,
                _ => return err("Pitch must be a non-negative number"),
            },
            None => 1.0,
        };
        if tail.len() > 3 {
            return err(
                "Usage: /playsound <sound> [player] [position] [volume] [pitch] [minimumVolume]",
            );
        }
        if let Some(a) = tail.get(2) {
            // minimumVolume is disclosed as not applied below, but
            // a bogus value must still fail, not pass silently.
            match velors_command::args::bedrock_float(a, f32::MIN, f32::MAX) {
                Some(v) if v >= 0.0 => {}
                _ => return err("minimumVolume must be a non-negative number"),
            }
        }
        let effects = targets
            .iter()
            .map(|t| Effect::PlaySound {
                targets: vec![t.id],
                sound: sound.clone(),
                position: Some(pos.unwrap_or(t.position)),
                volume,
                pitch,
            })
            .collect();
        let mut notes = String::new();
        if let Some(source) = &source {
            notes.push_str(&format!(
                " (source {} not applied yet: sound effect has no source channel)",
                source
            ));
        }
        if tail.len() > 2 {
            notes.push_str(
                " (minimumVolume not applied yet: sound effect has no min-volume channel)",
            );
        }
        ok_fx(
            format!(
                "Played sound {} to {} player(s){}",
                sound,
                targets.len(),
                notes
            ),
            effects,
        )
    }

    fn cmd_stopsound(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /stopsound <player> [sound]");
        }
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let mut rest: &[String] = &c.args[1..];
        const SOURCES: &[&str] = &[
            "master", "music", "record", "weather", "block", "hostile", "neutral",
            "player", "ambient", "voice",
        ];
        let mut source: Option<String> = None;
        if rest
            .first()
            .map(|s| SOURCES.contains(&s.to_lowercase().as_str()))
            .unwrap_or(false)
        {
            source = Some(rest[0].to_lowercase());
            rest = &rest[1..];
        }
        // Arity is owned by tree_world at dispatch (player, then
        // at most source+sound); the empty-args check above stays
        // because bare Java `/stopsound` parses in the tree but
        // Bedrock requires a player.
        let sound = rest.first().cloned().unwrap_or_default();
        // The stop-sound effect has no source channel, so a
        // source argument cannot be honoured: refuse instead
        // of stopping that sound (or, with no sound named,
        // every sound) in sources the caller did not name.
        if let Some(source) = &source {
            return err(format!(
                "Stopping by source {} is not implemented on this server; \
                 refusing to stop sounds outside that source",
                source
            ));
        }
        ok_fx(
            format!(
                "Stopped {} for {} player(s)",
                if sound.is_empty() {
                    "all sounds"
                } else {
                    &sound
                },
                targets.len()
            ),
            vec![Effect::StopSound {
                targets: ids(&targets),
                sound,
            }],
        )
    }

    fn cmd_particle(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock syntax (docs/audit-freeze/plan-particles2.md):
        // /particle <particle> <position> [variable...], where
        // the tail is Molang variables, not Java's count. The
        // advertised overload is that Bedrock shape; the
        // no-position and single-count forms below stay as
        // handler-only validated extensions (count disclosed
        // as not applied). A Molang/trailing tail after the
        // position is an honest error with no effects, never
        // silently dropped or misparsed as a count.
        if c.args.is_empty() {
            return err("Usage: /particle <particle> <position> [variable...]");
        }
        let mut name = c.args[0].clone();
        if !name.contains(':') {
            name = velors_items::recipe_sources::qualified(&name);
        } else if !name.to_lowercase().starts_with("minecraft:") {
            return err(format!("Unknown particle: {}", c.args[0]));
        }
        let (pos, count_index) = match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 1, false) {
            Some(p) => (p, 4),
            None => (
                (
                    c.sender.position.0,
                    c.sender.position.1 + 1.0,
                    c.sender.position.2,
                ),
                1,
            ),
        };
        if c.args.len() > count_index + 1 {
            // Trailing junk / a multi-token Molang tail must
            // not spawn a particle and claim success.
            return err(if count_index == 4 {
                "Molang variables are not implemented yet for /particle; \
                 trailing arguments after <position> are not applied \
                 (the legacy count form is a single positive number)"
            } else {
                "Usage: /particle <particle> <position> [variable...]"
            });
        }
        if count_index == 1
            && c.args
                .get(1)
                .is_some_and(|a| a.starts_with('~') || a.starts_with('^'))
        {
            return err("Coordinates must be numbers");
        }
        let count: i32 = match c.args.get(count_index) {
            Some(a) => match velors_command::args::bedrock_int(a, i32::MIN, i32::MAX) {
                // A non-positive count used to clamp to 1 and
                // claim a particle was spawned as asked.
                Some(v) if v >= 1 => v.min(200),
                // After a position, a non-count token is the
                // Bedrock Molang variable tail (or junk):
                // name the real gap instead of calling it a
                // bad count. No effect is emitted either way.
                _ if count_index == 4 => {
                    return err(
                        "Molang variables are not implemented yet for /particle; \
                         trailing arguments after <position> are not applied \
                         (the legacy count form is a single positive number)",
                    )
                }
                _ => return err("Particle count must be a positive number"),
            },
            None => 1,
        };
        // Production audit: the server's Particle arm sends a
        // single SpawnParticleEffect packet and drops count,
        // so the reply must not claim `count` particles.
        ok_fx(
            format!(
                "Spawned particle {}{}",
                name,
                if count > 1 {
                    " (count not applied yet: one particle packet is sent)"
                } else {
                    ""
                }
            ),
            vec![Effect::Particle {
                name,
                position: pos,
                count,
            }],
        )
    }

    // -- tag / random / spectate / spread / ride / transfer --------------------

    fn cmd_tag(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Arity/action shape guaranteed by the tree_data gate.
        let entities = self.entities(c.sender, &c.args[0]);
        if entities.is_empty() {
            return err("No entity was found");
        }
        let action = c.args[1].to_lowercase();
        if action == "list" {
            let messages = entities
                .iter()
                .map(|t| {
                    let mut tags = t.tags.clone();
                    tags.sort();
                    (
                        true,
                        format!(
                            "{} has {} tag(s){}",
                            t.label(),
                            tags.len(),
                            if tags.is_empty() {
                                String::new()
                            } else {
                                format!(": {}", tags.join(", "))
                            }
                        ),
                    )
                })
                .collect();
            return CommandResult {
                success: true,
                messages,
                effects: Vec::new(),
            };
        }
        let name = c.args[2].clone();
        let changed = entities
            .iter()
            .filter(|t| {
                let has = t.tags.contains(&name);
                (action == "add") != has
            })
            .count();
        if changed == 0 {
            return err(format!(
                "Tag {} {} present on the target(s); nothing changed",
                name,
                if action == "add" {
                    "already"
                } else {
                    "not"
                }
            ));
        }
        ok_fx(
            format!(
                "{} tag {} {} {} {}",
                if action == "add" { "Added" } else { "Removed" },
                name,
                if action == "add" { "to" } else { "from" },
                changed,
                entity_word(changed)
            ),
            vec![Effect::Tag {
                targets: ids(&entities),
                action,
                name,
            }],
        )
    }

    fn cmd_random(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_misc::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        if action == "reset" {
            // velors-items RandomSequences is the single owner:
            // reset (*|seq) [salt [include_world [include_id]]].
            let salt = match c.args.get(2) {
                Some(v) => match velors_command::args::bedrock_int(v, i32::MIN, i32::MAX) {
                    Some(v) => Some(v),
                    None => return err(format!("Invalid seed: {}", v)),
                },
                None => None,
            };
            let flag = |i: usize| match c.args.get(i).map(|v| v.as_str()) {
                None => Some(true),
                Some("true") => Some(true),
                Some("false") => Some(false),
                Some(_) => None,
            };
            let (Some(world), Some(with_id)) = (flag(3), flag(4)) else {
                return err("includeWorldSeed/includeSequenceId must be true or false");
            };
            let target = c.args[1].clone();
            if target == "*" {
                self.snap
                    .random_sequences
                    .reset_all(salt.map(|salt| (salt, world, with_id)));
            } else if let Some(salt) = salt {
                self.snap.random_sequences.reset_with(
                    &target,
                    self.snap.seed,
                    salt,
                    world,
                    with_id,
                );
            } else {
                self.snap.random_sequences.reset(&target, self.snap.seed);
            }
            return ok_fx(
                format!("Reset random sequence {}", target),
                vec![Effect::RandomSequences(
                    self.snap.random_sequences.clone(),
                )],
            );
        }
        let spec = &c.args[1];
        // Range form goes through upstream read_int_bounds
        // (bedrock_int_range): ..hi / lo.. / lo..hi, swapped
        // and trailing junk rejected. A bare number keeps the
        // legacy 0..v-1 reading.
        let (lo, hi) = if spec.contains("..") {
            match velors_command::args::bedrock_int_range(spec) {
                Some((lo, hi)) => (
                    i64::from(lo.unwrap_or(i32::MIN)),
                    i64::from(hi.unwrap_or(i32::MAX)),
                ),
                None => return err(format!("Invalid range: {}", spec)),
            }
        } else {
            match velors_core::text::parse_java_long(spec) {
                // v = i64::MIN: plain `v - 1` overflowed
                // (panic in debug; in release it wrapped to
                // i64::MAX and rolled 0..=i64::MAX as if the
                // range were valid instead of erroring).
                Some(v) => match v.checked_sub(1) {
                    Some(hi) => (0, hi),
                    None => return err("Range end must be >= start"),
                },
                None => return err(format!("Invalid range: {}", spec)),
            }
        };
        if hi < lo {
            return err("Range end must be >= start");
        }
        let mut effects = Vec::new();
        let value = if let Some(sequence) = c.args.get(2).cloned() {
            // Named sequence: velors-items RandomSequences stream,
            // advanced in the snapshot and written back to the server.
            let (Ok(lo32), Ok(hi32)) = (i32::try_from(lo), i32::try_from(hi))
            else {
                return err("Range is too wide for a random sequence");
            };
            match self.snap.random_sequences.next_inclusive(
                &sequence,
                self.snap.seed,
                lo32,
                hi32,
            ) {
                Ok(v) => {
                    effects.push(Effect::RandomSequences(
                        self.snap.random_sequences.clone(),
                    ));
                    i64::from(v)
                }
                Err(_) => return err("Range is too wide for a random sequence"),
            }
        } else {
            self.rng.range_i64(lo, hi)
        };
        if action == "roll" {
            effects.push(Effect::Broadcast(format!(
                "{} rolls {}",
                c.sender.name, value
            )));
        }
        ok_fx(format!("Random value: {}", value), effects)
    }

    fn cmd_spectate(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return ok_fx(
                "Stopped spectating (survival mode)",
                vec![
                    Effect::Spectate {
                        target: c.sender.id,
                        spectating: None,
                    },
                    Effect::SetGamemode {
                        target: c.sender.id,
                        mode: 0,
                    },
                ],
            );
        }
        let targets = self.entities(c.sender, &c.args[0]);
        if targets.is_empty() {
            return err("No entity was found");
        }
        if targets.len() > 1 {
            return err(format!(
                "Spectate target must be a single entity ({} matched)",
                targets.len()
            ));
        }
        let target = &targets[0];
        let label = target.label().to_string();
        ok_fx(
            format!(
                "Spectating {} (spectator mode + teleport; no first-person spectating)",
                label
            ),
            vec![
                Effect::SetGamemode {
                    target: c.sender.id,
                    mode: 3,
                },
                Effect::Spectate {
                    target: c.sender.id,
                    spectating: Some(label),
                },
                Effect::Teleport {
                    target: c.sender.id,
                    position: target.position,
                    yaw: None,
                    pitch: None,
                },
            ],
        )
    }

    fn cmd_spreadplayers(
        &mut self,
        ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Syntax is owned by velors_command::tree_world::command_id
        // at dispatch. The tree's `under <maxHeight>` branch is a
        // semantic limit here, not a shape check: refuse it honestly
        // instead of misreading its tokens as respectTeams/targets.
        if c.args.get(4).is_some_and(|a| a.eq_ignore_ascii_case("under")) {
            return err("/spreadplayers under <maxHeight> is not implemented on this server");
        }
        let center_x = velors_command::args::bedrock_coord(&c.args[0], c.sender.position.0);
        let center_z = velors_command::args::bedrock_coord(&c.args[1], c.sender.position.2);
        let spread: Option<f64> =
            velors_command::args::bedrock_double(&c.args[2], f64::MIN, f64::MAX);
        let max_range: Option<f64> =
            velors_command::args::bedrock_double(&c.args[3], f64::MIN, f64::MAX);
        let (center_x, center_z, spread, max_range) =
            match (center_x, center_z, spread, max_range) {
                (Some(a), Some(b), Some(s), Some(m)) => (a as f64, b as f64, s, m),
                _ => return err("Coordinates/distances must be numbers"),
            };
        if !spread.is_finite() || !max_range.is_finite() || spread < 0.0 || max_range < 0.0 {
            return err("Spread distance and max range must be non-negative numbers");
        }
        let respect_teams = match velors_command::args::bedrock_bool(&c.args[4]) {
            Some(b) => b,
            None => return err("respectTeams must be true or false"),
        };
        let targets = self.targets(c.sender, Some(&c.args[5]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let mut placed: Vec<(f64, f64)> = Vec::new();
        let mut separation_met = true;
        let mut effects = Vec::new();
        for target in &targets {
            let (mut x, mut z) = (center_x, center_z);
            for _ in 0..64 {
                x = center_x + self.rng.range_f64(-max_range, max_range);
                z = center_z + self.rng.range_f64(-max_range, max_range);
                if placed
                    .iter()
                    .all(|(px, pz)| ((x - px).powi(2) + (z - pz).powi(2)).sqrt() >= spread)
                {
                    break;
                }
            }
            if placed
                .iter()
                .any(|(px, pz)| ((x - px).powi(2) + (z - pz).powi(2)).sqrt() < spread)
            {
                separation_met = false;
            }
            placed.push((x, z));
            let y = ctx.surface_height(x.floor() as i32, z.floor() as i32, c.dim) + 1;
            effects.push(Effect::Teleport {
                target: target.id,
                position: (x as f32, y as f32, z as f32),
                yaw: None,
                pitch: None,
            });
        }
        ok_fx(
            format!(
                "Spread {} player(s) around {:.0}, {:.0}{}{}",
                targets.len(),
                center_x,
                center_z,
                if respect_teams {
                    " (respectTeams not applied yet: teammates are spread individually)"
                } else {
                    ""
                },
                if separation_met {
                    ""
                } else {
                    " (spread distance could not be met for every player)"
                }
            ),
            effects,
        )
    }

    fn cmd_ride(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax (mount|dismount, arity) is owned by
        // velors_command::tree_world::command_id at dispatch.
        let riders = self.entities(c.sender, &c.args[0]);
        if riders.is_empty() {
            return err("No entity was found");
        }
        let action = c.args[1].to_lowercase();
        match action.as_str() {
            "dismount" => {
                // Only riders the snapshot shows as riding
                // actually change; claiming the rest dismounted
                // was a no-change success.
                let riding: Vec<_> =
                    riders.iter().filter(|r| r.riding.is_some()).collect();
                if riding.is_empty() {
                    return err("Target is not riding anything");
                }
                let effects = riding
                    .iter()
                    .map(|r| Effect::Ride {
                        rider: r.id,
                        vehicle: None,
                    })
                    .collect();
                ok_fx(
                    format!(
                        "Dismounted {} {}",
                        riding.len(),
                        entity_word(riding.len())
                    ),
                    effects,
                )
            }
            "mount" => {
                let vehicles = self.entities(c.sender, &c.args[2]);
                if vehicles.is_empty() {
                    return err("No vehicle entity was found");
                }
                let vehicle = &vehicles[0];
                let mut effects = Vec::new();
                let mut mounted = 0usize;
                for rider in &riders {
                    if rider.id == vehicle.id || rider.riding == Some(vehicle.id) {
                        continue;
                    }
                    mounted += 1;
                    effects.push(Effect::Ride {
                        rider: rider.id,
                        vehicle: Some(vehicle.id),
                    });
                    if rider.is_player {
                        effects.push(Effect::Teleport {
                            target: rider.id,
                            position: vehicle.position,
                            yaw: None,
                            pitch: None,
                        });
                    }
                }
                if mounted == 0 {
                    return err(
                        "Nothing mounted (target is the vehicle or already riding it)",
                    );
                }
                ok_fx(
                    format!(
                        "Mounted {} {} (link packet only; no vehicle physics)",
                        mounted,
                        entity_word(mounted)
                    ),
                    effects,
                )
            }
            _ => err(format!("Unknown ride action: {}", action)),
        }
    }

    fn cmd_rotate(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_world::command_id at dispatch;
        // here only semantics: exactly one target (Java ENTITY),
        // rotation/facing resolution, the Rotate effect.
        let targets = self.entities(c.sender, &c.args[0]);
        let target = match targets.as_slice() {
            [t] => t.clone(),
            [] => return err("No entity was found"),
            _ => return err("Only one entity can be rotated at a time"),
        };
        let (yaw, pitch) = if c.args[1].eq_ignore_ascii_case("facing") {
            let mut origin = target.position;
            origin.1 += eye_height(&target);
            let dest = if c.args[2].eq_ignore_ascii_case("entity") {
                let faced = self.entities(c.sender, &c.args[3]);
                let faced = match faced.as_slice() {
                    [f] => f,
                    [] => return err("No entity was found"),
                    _ => return err("Only one entity can be faced at a time"),
                };
                if faced.dimension != target.dimension {
                    return err("Cannot face an entity in another dimension");
                }
                let mut p = faced.position;
                if c.args.get(4).is_some_and(|a| a.eq_ignore_ascii_case("eyes")) {
                    p.1 += eye_height(faced);
                }
                p
            } else {
                match self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 2, false) {
                    Some(p) => p,
                    None => return err("Usage: /rotate <target> facing <x> <y> <z>"),
                }
            };
            facing_rotation(origin, dest)
        } else {
            let yaw = velors_command::args::bedrock_angle(&c.args[1], target.yaw);
            let pitch = velors_command::args::bedrock_angle(&c.args[2], target.pitch);
            match (yaw, pitch) {
                (Some(y), Some(p)) => (y, p),
                _ => return err("Rotation must be numbers (absolute or ~relative)"),
            }
        };
        let yaw = yaw.rem_euclid(360.0);
        let pitch = pitch.clamp(-90.0, 90.0);
        ok_fx(
            format!("Rotated {} to yaw {:.1}, pitch {:.1}", target.name, yaw, pitch),
            vec![Effect::Rotate { target: target.id, yaw, pitch }],
        )
    }

    fn cmd_swing(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_world::command_id at dispatch.
        // Bedrock has one arm-swing channel (Animate 1 / mob
        // ActorEvent 4): the Java offhand/animation/duration
        // tail cannot be shown, so it is an honest error rather
        // than a mainhand swing claiming the requested form.
        if c.args.get(1).is_some_and(|a| a.eq_ignore_ascii_case("offhand")) {
            return err("/swing offhand is not supported: Bedrock has no offhand swing channel");
        }
        if c.args.len() > 2 {
            return err("/swing animation/duration are not supported: Bedrock has no swing animation channel");
        }
        let targets = match c.args.first() {
            Some(token) => self.entities(c.sender, token),
            None => vec![self.real_sender(c.sender)],
        };
        if targets.is_empty() {
            return err("No entity was found");
        }
        let effects = targets.iter().map(|t| Effect::Swing { target: t.id }).collect();
        ok_fx(
            format!("Swung {} {}", targets.len(), entity_word(targets.len())),
            effects,
        )
    }

    fn cmd_transfer(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Shape (arity, one non-zero port, numeric player token)
        // is owned by the tree_extra gate; here only which token
        // is the port and which is the player remains.
        let address = c.args[0].clone();
        let (port, target_token) = match c.args.get(1) {
            Some(extra) => match velors_command::args::bedrock_u16(extra) {
                Some(port) => (port, c.args.get(2).cloned()),
                None => (19132, Some(extra.clone())),
            },
            None => (19132, None),
        };
        let targets = match &target_token {
            Some(t) => self.targets(c.sender, Some(t)),
            None => vec![c.sender.clone()],
        };
        if targets.is_empty() {
            return err("No player was found");
        }
        ok_fx(
            format!(
                "Transferring {} player(s) to {}:{}",
                targets.len(),
                address,
                port
            ),
            vec![Effect::Transfer {
                targets: ids(&targets),
                address,
                port,
            }],
        )
    }
}

impl Exec {
    // -- scoreboard / trigger --------------------------------------------------

    fn cmd_scoreboard(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax (shape/arity/literals) is owned by
        // velors_command::tree_scoreboard::command_id at dispatch;
        // this handler keeps only semantics.
        let section = c.args[0].to_lowercase();
        let action = c.args[1].to_lowercase();
        if section == "objectives" {
            match action.as_str() {
                "list" => {
                    if self.snap.objectives.is_empty() {
                        return ok("There are no objectives");
                    }
                    let mut objectives = self.snap.objectives.clone();
                    objectives.sort_by(|a, b| a.name.cmp(&b.name));
                    let mut messages =
                        vec![(true, format!("Objectives ({}):", objectives.len()))];
                    for obj in objectives {
                        messages.push((
                            true,
                            format!("- {}: {} ({})", obj.name, obj.display, obj.criteria),
                        ));
                    }
                    return CommandResult {
                        success: true,
                        messages,
                        effects: Vec::new(),
                    };
                }
                "add" => {
                    let name = c.args[2].clone();
                    if self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Objective {} already exists", name));
                    }
                    // Syntax/canonical form: upstream ArgType::Criteria
                    // via bedrock_criteria; tracked-ness stays below.
                    let criteria = match velors_command::args::bedrock_criteria(
                        &c.args[3],
                    ) {
                        Some(criteria) => criteria,
                        None => {
                            return err(format!(
                                "Unknown criteria: {}",
                                c.args[3]
                            ))
                        }
                    };
                    // Bedrock has dummy only; Java trigger is
                    // wired via players enable + /trigger. Every
                    // other criteria (deathcount, health, xp...)
                    // was accepted here but nothing in the server
                    // ever updates such an objective, so creating
                    // it was a success lie: fail honestly instead.
                    if !matches!(criteria.as_str(), "dummy" | "trigger") {
                        return err(format!(
                            "Unsupported criteria: {} (only dummy and trigger \
                             are tracked on this server; {} would never update)",
                            criteria, criteria
                        ));
                    }
                    let display = if c.args.len() > 4 {
                        velors_command::component::bedrock_plain_text(&c.args[4..].join(" "))
                    } else {
                        name.clone()
                    };
                    self.snap.objectives.push(Objective {
                        name: name.clone(),
                        criteria: criteria.clone(),
                        display: display.clone(),
                    });
                    return ok_fx(
                        format!("Created new objective [{}]", display),
                        vec![Effect::Scoreboard(ScoreboardEffect::AddObjective {
                            name,
                            criteria,
                            display,
                        })],
                    );
                }
                "remove" => {
                    let name = c.args[2].clone();
                    if !self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Unknown objective: {}", name));
                    }
                    self.snap.objectives.retain(|o| o.name != name);
                    self.snap.scores.retain(|(o, _, _)| *o != name);
                    self.snap.score_display.retain(|(_, o)| *o != name);
                    return ok_fx(
                        format!("Removed objective [{}]", name),
                        vec![Effect::Scoreboard(ScoreboardEffect::RemoveObjective {
                            name,
                        })],
                    );
                }
                "setdisplay" => {
                    // Syntax: upstream ArgType::ScoreboardSlot via
                    // bedrock_scoreboard_slot; Bedrock displays only
                    // list/sidebar/belowname (sidebar.team.* is a
                    // valid Java slot this server cannot display).
                    let slot = match velors_command::args::bedrock_scoreboard_slot(
                        &c.args[2],
                    ) {
                        Some(slot) => slot,
                        None => {
                            return err(
                                "Slot must be list, sidebar or belowname",
                            )
                        }
                    };
                    if !matches!(slot.as_str(), "list" | "sidebar" | "belowname") {
                        return err("Slot must be list, sidebar or belowname");
                    }
                    if c.args.len() < 4 {
                        self.snap.score_display.retain(|(s, _)| *s != slot);
                        return ok_fx(
                            format!("Cleared {} display", slot),
                            vec![Effect::Scoreboard(ScoreboardEffect::SetDisplay {
                                slot,
                                objective: None,
                            })],
                        );
                    }
                    let name = c.args[3].clone();
                    if !self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Unknown objective: {}", name));
                    }
                    // Bedrock: setdisplay <slot> [objective]
                    // [ascending|descending]. The sort token was
                    // silently ignored while the server always
                    // sends sort_order 0 (ascending): accept
                    // ascending truthfully, fail descending
                    // honestly until the effect carries a sort.
                    // Sort token shape is tree-owned; descending
                    // stays an honest semantic error (see above).
                    if c.args.get(4).is_some_and(|sort| sort.eq_ignore_ascii_case("descending")) {
                        return err(
                            "setdisplay descending is not wired yet \
                             (display sort is ascending only); not faked",
                        );
                    }
                    self.snap.score_display.retain(|(s, _)| *s != slot);
                    self.snap
                        .score_display
                        .push((slot.clone(), name.clone()));
                    return ok_fx(
                        format!("Set {} display to [{}]", slot, name),
                        vec![Effect::Scoreboard(ScoreboardEffect::SetDisplay {
                            slot,
                            objective: Some(name),
                        })],
                    );
                }
                "modify" => {
                    // Java modify options other than displayname
                    // parse in the tree but are not implemented on
                    // Bedrock here: honest semantic error.
                    if c.args[3].to_lowercase() != "displayname" {
                        return err(format!(
                            "Unsupported objectives modify option: {} (only displayname is wired)",
                            c.args[3]
                        ));
                    }
                    let name = c.args[2].clone();
                    if !self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Unknown objective: {}", name));
                    }
                    let display = velors_command::component::bedrock_plain_text(&c.args[4..].join(" "));
                    if let Some(obj) =
                        self.snap.objectives.iter_mut().find(|o| o.name == name)
                    {
                        obj.display = display.clone();
                    }
                    return ok_fx(
                        format!("Display name of [{}] changed", name),
                        vec![Effect::Scoreboard(
                            ScoreboardEffect::ModifyDisplayName { name, display },
                        )],
                    );
                }
                _ => return err(format!("Unknown objectives action: {}", action)),
            }
        }
        if section == "players" {
            if action == "list" {
                if c.args.len() > 2 {
                    let holder = &c.args[2];
                    let mut entries: Vec<(&String, i32)> = self
                        .snap
                        .scores
                        .iter()
                        .filter(|(_, h, _)| h == holder)
                        .map(|(o, _, s)| (o, *s))
                        .collect();
                    entries.sort();
                    if entries.is_empty() {
                        return ok(format!("{} has no scores", holder));
                    }
                    let mut messages = vec![(true, format!("{} scores:", holder))];
                    for (obj, score) in entries {
                        messages.push((true, format!("- {}: {}", obj, score)));
                    }
                    return CommandResult {
                        success: true,
                        messages,
                        effects: Vec::new(),
                    };
                }
                let mut holders: Vec<String> =
                    self.snap.scores.iter().map(|(_, h, _)| h.clone()).collect();
                holders.sort();
                holders.dedup();
                return ok(format!(
                    "Tracked players ({}): {}",
                    holders.len(),
                    holders.join(", ")
                ));
            }
            // Java-only forms the tree admits: Bedrock reset
            // requires an objective, and players display is not
            // implemented here. Both fail honestly, not as syntax.
            if action == "reset" && c.args.len() < 4 {
                return err(
                    "Bedrock /scoreboard players reset requires an objective: \
                     /scoreboard players reset <player> <objective>",
                );
            }
            if action == "display" {
                return err(
                    "Unsupported players action: display (not wired on this server)",
                );
            }
            let holder_token = c.args[2].clone();
            let objective = c.args[3].clone();
            if !self.snap.objectives.iter().any(|o| o.name == objective) {
                return err(format!("Unknown objective: {}", objective));
            }
            // Bedrock wildcard holder: * is every holder
            // tracked in this objective, not a fake player
            // literally named "*".
            let mut holders: Vec<String> = if holder_token == "*" {
                let mut tracked: Vec<String> = self
                    .snap
                    .scores
                    .iter()
                    .filter(|(o, _, _)| *o == objective)
                    .map(|(_, h, _)| h.clone())
                    .collect();
                tracked.sort();
                tracked.dedup();
                tracked
            } else {
                self.targets(c.sender, Some(&holder_token))
                    .iter()
                    .map(|t| t.name.clone())
                    .collect()
            };
            if holders.is_empty() {
                if holder_token == "*" {
                    return err(format!(
                        "No tracked holders in objective {}",
                        objective
                    ));
                }
                holders = vec![holder_token]; // fake player entry
            }
            match action.as_str() {
                "get" => {
                    return CommandResult {
                        success: true,
                        messages: holders
                            .iter()
                            .map(|h| {
                                (
                                    true,
                                    format!(
                                        "{} has {} [{}]",
                                        h,
                                        self.snap.score(&objective, h),
                                        objective
                                    ),
                                )
                            })
                            .collect(),
                        effects: Vec::new(),
                    }
                }
                "reset" => {
                    let mut effects = Vec::new();
                    for holder in &holders {
                        self.snap
                            .scores
                            .retain(|(o, h, _)| !(o == &objective && h == holder));
                        effects.push(Effect::Scoreboard(ScoreboardEffect::ResetScore {
                            objective: objective.clone(),
                            holder: holder.clone(),
                        }));
                    }
                    return ok_fx(
                        format!("Reset [{}] for {} player(s)", objective, holders.len()),
                        effects,
                    );
                }
                "enable" => {
                    let effects = holders
                        .iter()
                        .map(|holder| {
                            Effect::Scoreboard(ScoreboardEffect::EnableTrigger {
                                objective: objective.clone(),
                                holder: holder.clone(),
                            })
                        })
                        .collect();
                    return ok_fx(
                        format!(
                            "Enabled trigger [{}] for {} player(s)",
                            objective,
                            holders.len()
                        ),
                        effects,
                    );
                }
                "set" | "add" | "remove" => {
                    let value: i32 = match velors_command::args::bedrock_int(&c.args[4], i32::MIN, i32::MAX) {
                        Some(v) => v,
                        None => return err("Value must be a number"),
                    };
                    let mut effects = Vec::new();
                    for holder in &holders {
                        let current = self.snap.score(&objective, holder);
                        let new_value = match action.as_str() {
                            "set" => value,
                            "add" => current.wrapping_add(value),
                            _ => current.wrapping_sub(value),
                        };
                        self.snap.set_score(&objective, holder, new_value);
                        effects.push(Effect::Scoreboard(ScoreboardEffect::SetScore {
                            objective: objective.clone(),
                            holder: holder.clone(),
                            value: new_value,
                        }));
                    }
                    let mut verb = action.clone();
                    verb[..1].make_ascii_uppercase();
                    return ok_fx(
                        format!("{} [{}] for {} player(s)", verb, objective, holders.len()),
                        effects,
                    );
                }
                // Bedrock-only (Microsoft Learn scoreboard):
                // players random <player> <objective> <min> <max>
                // sets each holder to a random score in the
                // inclusive range; players test <player>
                // <objective> <min: wildcard int> [max] succeeds
                // only when every holder's score is in range
                // (* = i32::MIN for min, i32::MAX for max, and
                // an omitted max defaults to i32::MAX).
                "random" => {
                    let (Some(min), Some(max)) = (
                        velors_command::args::bedrock_int(&c.args[4], i32::MIN, i32::MAX),
                        velors_command::args::bedrock_int(&c.args[5], i32::MIN, i32::MAX),
                    ) else {
                        return err("Min and max must be numbers");
                    };
                    if max < min {
                        return err("Max must be >= min");
                    }
                    let mut effects = Vec::new();
                    for holder in &holders {
                        let value = self.rng.range_i64(
                            i64::from(min),
                            i64::from(max),
                        ) as i32;
                        self.snap.set_score(&objective, holder, value);
                        effects.push(Effect::Scoreboard(
                            ScoreboardEffect::SetScore {
                                objective: objective.clone(),
                                holder: holder.clone(),
                                value,
                            },
                        ));
                    }
                    return ok_fx(
                        format!(
                            "Set random [{}] score for {} player(s)",
                            objective,
                            holders.len()
                        ),
                        effects,
                    );
                }
                "test" => {
                    let parse_bound = |token: &str, wildcard: i32| {
                        if token == "*" {
                            Some(wildcard)
                        } else {
                            velors_command::args::bedrock_int(token, i32::MIN, i32::MAX)
                        }
                    };
                    let Some(min) = parse_bound(&c.args[4], i32::MIN)
                    else {
                        return err("Min must be a number or *");
                    };
                    let max = match c.args.get(5) {
                        None => i32::MAX,
                        Some(token) => {
                            match parse_bound(token, i32::MAX) {
                                Some(v) => v,
                                None => {
                                    return err(
                                        "Max must be a number or *",
                                    )
                                }
                            }
                        }
                    };
                    let failing: Vec<String> = holders
                        .iter()
                        .filter(|h| {
                            let score =
                                self.snap.score(&objective, h);
                            score < min || score > max
                        })
                        .cloned()
                        .collect();
                    if failing.is_empty() {
                        return ok(format!(
                            "Score test passed for {} player(s) in [{}]",
                            holders.len(),
                            objective
                        ));
                    }
                    return err(format!(
                        "Score test failed for {} in [{}] (range {}..={})",
                        failing.join(", "),
                        objective,
                        min,
                        max
                    ));
                }
                "operation" => {
                    let operator = c.args[4].clone();
                    let source_token = c.args[5].clone();
                    let source_obj = c.args[6].clone();
                    if !self.snap.objectives.iter().any(|o| o.name == source_obj) {
                        return err(format!("Unknown objective: {}", source_obj));
                    }
                    let sources: Vec<String> = {
                        let found: Vec<String> = self
                            .targets(c.sender, Some(&source_token))
                            .iter()
                            .map(|t| t.name.clone())
                            .collect();
                        if found.is_empty() {
                            vec![source_token]
                        } else {
                            found
                        }
                    };
                    let source_value = self.snap.score(&source_obj, &sources[0]);
                    // Division/modulo by zero used to keep the
                    // current score and claim "Operation applied".
                    if matches!(operator.as_str(), "/=" | "%=")
                        && source_value == 0
                    {
                        return err("Cannot divide by zero in scoreboard operation");
                    }
                    if velors_command::args::bedrock_operation(&operator)
                        .is_none()
                    {
                        return err(format!("Unknown operator: {}", operator));
                    }
                    let mut effects = Vec::new();
                    for holder in &holders {
                        let current = self.snap.score(&objective, holder);
                        let result = match operator.as_str() {
                            "=" => source_value,
                            "+=" => current.wrapping_add(source_value),
                            "-=" => current.wrapping_sub(source_value),
                            "*=" => current.wrapping_mul(source_value),
                            "/=" => current.wrapping_div(source_value),
                            "%=" => current.wrapping_rem(source_value),
                            "<" => current.min(source_value),
                            ">" => current.max(source_value),
                            "><" => {
                                self.snap.set_score(&source_obj, &sources[0], current);
                                effects.push(Effect::Scoreboard(
                                    ScoreboardEffect::SetScore {
                                        objective: source_obj.clone(),
                                        holder: sources[0].clone(),
                                        value: current,
                                    },
                                ));
                                source_value
                            }
                            _ => return err(format!("Unknown operator: {}", operator)),
                        };
                        self.snap.set_score(&objective, holder, result);
                        effects.push(Effect::Scoreboard(ScoreboardEffect::SetScore {
                            objective: objective.clone(),
                            holder: holder.clone(),
                            value: result,
                        }));
                    }
                    return ok_fx("Operation applied", effects);
                }
                _ => return err(format!("Unknown players action: {}", action)),
            }
        }
        err("Usage: /scoreboard <objectives|players> ...")
    }

    fn cmd_trigger(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_scoreboard::command_id at dispatch.
        let objective = c.args[0].clone();
        let is_trigger = self
            .snap
            .objectives
            .iter()
            .any(|o| o.name == objective && o.criteria == "trigger");
        if !is_trigger {
            return err(format!("{} is not a trigger objective", objective));
        }
        if !c.sender.trigger_enabled.contains(&objective) {
            return err(format!("Trigger {} is not enabled for you", objective));
        }
        let action = c
            .args
            .get(1)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "add".into());
        let value: i32 = match c.args.get(2) {
            Some(a) => match velors_command::args::bedrock_int(a, i32::MIN, i32::MAX) {
                Some(v) => v,
                None => return err("Value must be a number"),
            },
            None => 1,
        };
        let new_value = if action == "set" {
            value
        } else {
            self.snap
                .score(&objective, &c.sender.name)
                .wrapping_add(value)
        };
        self.snap.set_score(&objective, &c.sender.name, new_value);
        ok_fx(
            format!("Trigger [{}] is now {}", objective, new_value),
            vec![Effect::Scoreboard(ScoreboardEffect::SetScore {
                objective,
                holder: c.sender.name.clone(),
                value: new_value,
            })],
        )
    }

    // -- team --------------------------------------------------------------------

    fn cmd_team(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_scoreboard::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "list" => {
                if c.args.len() > 1 {
                    return match self.snap.teams.iter().find(|t| t.name == c.args[1]) {
                        Some(team) => {
                            let mut members = team.members.clone();
                            members.sort();
                            ok(format!(
                                "Team {} has {} member(s): {}",
                                c.args[1],
                                members.len(),
                                members.join(", ")
                            ))
                        }
                        None => err(format!("Unknown team: {}", c.args[1])),
                    };
                }
                if self.snap.teams.is_empty() {
                    return ok("There are no teams");
                }
                let mut teams = self.snap.teams.clone();
                teams.sort_by(|a, b| a.name.cmp(&b.name));
                let mut messages = vec![(true, format!("Teams ({}):", teams.len()))];
                for team in teams {
                    messages.push((
                        true,
                        format!("- {}: {} member(s)", team.name, team.members.len()),
                    ));
                }
                CommandResult {
                    success: true,
                    messages,
                    effects: Vec::new(),
                }
            }
            "add" => {
                let name = c.args[1].clone();
                if self.snap.teams.iter().any(|t| t.name == name) {
                    return err(format!("Team {} already exists", name));
                }
                let display = if c.args.len() > 2 {
                    velors_command::component::bedrock_plain_text(&c.args[2..].join(" "))
                } else {
                    name.clone()
                };
                self.snap.teams.push(Team {
                    name: name.clone(),
                    display: display.clone(),
                    members: Vec::new(),
                    prefix: String::new(),
                    suffix: String::new(),
                    color: "white".into(),
                    friendly_fire: true,
                });
                ok_fx(
                    format!("Created new team [{}]", display),
                    vec![Effect::Team(TeamEffect::Add { name, display })],
                )
            }
            "leave" => {
                let targets = if c.args.len() > 1 {
                    self.entities(c.sender, &c.args[1])
                } else {
                    vec![c.sender.clone()]
                };
                if targets.is_empty() {
                    return err("No entity was found");
                }
                // Production audit: TeamEffect Join/Leave arms
                // resolve players only (members are usernames),
                // so a mob target silently no-ops there.
                let players: Vec<EntityRef> = targets
                    .iter()
                    .filter(|t| t.is_player)
                    .cloned()
                    .collect();
                if players.is_empty() {
                    return err(
                        "Team membership is stored per player on this server; non-player entities cannot leave a team yet",
                    );
                }
                let skipped = targets.len() - players.len();
                // Mirror the server's Leave arm in the snapshot
                // copy (like add/remove/empty above) so a later
                // subcommand in this Exec (execute chaining,
                // team list) sees the membership change instead
                // of the stale pre-command state.
                for player in &players {
                    for team in &mut self.snap.teams {
                        team.members.retain(|m| m != &player.name);
                    }
                    self.update_player(player.id, |p| p.team = None);
                }
                ok_fx(
                    format!(
                        "Removed {} {} from their team{}",
                        players.len(),
                        entity_word(players.len()),
                        if skipped > 0 {
                            format!(
                                " ({} non-player entit{} skipped: team membership is per player yet)",
                                skipped,
                                if skipped == 1 { "y" } else { "ies" }
                            )
                        } else {
                            String::new()
                        }
                    ),
                    vec![Effect::Team(TeamEffect::Leave {
                        targets: ids(&players),
                    })],
                )
            }
            "remove" | "empty" | "join" | "modify" => {
                let name = c.args[1].clone();
                if !self.snap.teams.iter().any(|t| t.name == name) {
                    return err(format!("Unknown team: {}", name));
                }
                match action.as_str() {
                    "remove" => {
                        self.snap.teams.retain(|t| t.name != name);
                        ok_fx(
                            format!("Removed team [{}]", name),
                            vec![Effect::Team(TeamEffect::Remove { name })],
                        )
                    }
                    "empty" => {
                        if let Some(team) =
                            self.snap.teams.iter_mut().find(|t| t.name == name)
                        {
                            team.members.clear();
                        }
                        ok_fx(
                            format!("Removed all members from team [{}]", name),
                            vec![Effect::Team(TeamEffect::Empty { name })],
                        )
                    }
                    "join" => {
                        let targets = if c.args.len() > 2 {
                            self.entities(c.sender, &c.args[2])
                        } else {
                            vec![c.sender.clone()]
                        };
                        if targets.is_empty() {
                            return err("No entity was found");
                        }
                        // See leave: Join arm is player-only.
                        let players: Vec<EntityRef> = targets
                            .iter()
                            .filter(|t| t.is_player)
                            .cloned()
                            .collect();
                        if players.is_empty() {
                            return err(
                                "Team membership is stored per player on this server; non-player entities cannot join a team yet",
                            );
                        }
                        let skipped = targets.len() - players.len();
                        // Snapshot mirror of the server Join arm
                        // (see leave): members + player.team, so
                        // chained subcommands see the join.
                        for player in &players {
                            for team in &mut self.snap.teams {
                                if team.name == name {
                                    if !team.members.contains(&player.name) {
                                        team.members.push(player.name.clone());
                                    }
                                } else {
                                    team.members
                                        .retain(|m| m != &player.name);
                                }
                            }
                            let team_name = name.clone();
                            self.update_player(player.id, |p| {
                                p.team = Some(team_name)
                            });
                        }
                        ok_fx(
                            format!(
                                "Added {} {} to team [{}]{}",
                                players.len(),
                                entity_word(players.len()),
                                name,
                                if skipped > 0 {
                                    format!(
                                        " ({} non-player entit{} skipped: team membership is per player yet)",
                                        skipped,
                                        if skipped == 1 { "y" } else { "ies" }
                                    )
                                } else {
                                    String::new()
                                }
                            ),
                            vec![Effect::Team(TeamEffect::Join {
                                name,
                                targets: ids(&players),
                            })],
                        )
                    }
                    _ => {
                        // modify
                        let option = c.args[2].to_lowercase();
                        let value = c.args[3..].join(" ");
                        // Canonical option names are the ones
                        // the server's TeamEffect::Modify match
                        // actually applies ("displayName" /
                        // "friendlyFire"); emitting the
                        // lowercased user token silently
                        // no-opped those two options while
                        // this command claimed success.
                        let option = match option.as_str() {
                            "displayname" | "display_name" => "displayName",
                            "prefix" => "prefix",
                            "suffix" => "suffix",
                            "color" => "color",
                            "friendlyfire" | "friendly_fire" => "friendlyFire",
                            _ => {
                                return err(format!(
                                    "Unsupported team option: {} (supported: displayname, \
                                     prefix, suffix, color, friendlyfire)",
                                    option
                                ));
                            }
                        }
                        .to_string();
                        // The tree admits quoted booleans and the
                        // gate admits colour case-insensitively;
                        // canonicalise before storing/emitting.
                        let value = match option.as_str() {
                            "friendlyFire" => {
                                value.trim_matches('"').to_lowercase()
                            }
                            "color" => {
                                match velors_command::args::bedrock_team_color(
                                    &value,
                                ) {
                                    Some(color) => color,
                                    None => {
                                        return err(format!(
                                            "Unknown team color: {}",
                                            value
                                        ))
                                    }
                                }
                            }
                            // displayName/prefix/suffix are
                            // component-valued: flatten through
                            // velors-command's component owner
                            // like team add, instead of storing
                            // the raw JSON/SNBT text.
                            "displayName" | "prefix" | "suffix" => {
                                velors_command::component::bedrock_plain_text(&value)
                            }
                            _ => value,
                        };
                        // Snapshot mirror of the server Modify
                        // arm, keyed by the same canonical option
                        // names the effect carries: without it a
                        // chained subcommand (execute ... run
                        // team list/modify) read the stale
                        // pre-modify team while this command
                        // claimed the value was set.
                        if let Some(team) =
                            self.snap.teams.iter_mut().find(|t| t.name == name)
                        {
                            match option.as_str() {
                                "displayName" => {
                                    team.display = value.clone()
                                }
                                "prefix" => team.prefix = value.clone(),
                                "suffix" => team.suffix = value.clone(),
                                "color" => team.color = value.clone(),
                                "friendlyFire" => {
                                    team.friendly_fire = value == "true"
                                }
                                _ => {}
                            }
                        }
                        ok_fx(
                            format!(
                                "Team [{}] {} set to {} (stored; no friendly-fire/collision \
                                 rules)",
                                name, option, value
                            ),
                            vec![Effect::Team(TeamEffect::Modify {
                                name,
                                option,
                                value,
                            })],
                        )
                    }
                }
            }
            _ => err(format!("Unknown team action: {}", action)),
        }
    }

    // -- bossbar -----------------------------------------------------------------

    fn cmd_bossbar(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock BossEvent colour bytes (server
        // bossbar_color_byte): pink and red share 2, there is
        // no distinct pink. The server's BossbarEffect::Set
        // arm parses color/style values as u8, so sending the
        // colour *name* silently kept the old colour while
        // this command claimed success -- send the byte.
        const COLORS: &[(&str, u8)] = &[
            ("pink", 2),
            ("blue", 1),
            ("red", 2),
            ("green", 3),
            ("yellow", 4),
            ("purple", 5),
            ("white", 6),
        ];
        const STYLES: &[(&str, u8)] = &[
            ("progress", 0),
            ("notched_6", 1),
            ("notched_10", 2),
            ("notched_12", 3),
            ("notched_20", 4),
        ];
        // Syntax owned by tree_misc::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        if action == "list" {
            if self.snap.bossbars.is_empty() {
                return ok("There are no boss bars");
            }
            let mut bars = self.snap.bossbars.clone();
            bars.sort_by(|a, b| a.id.cmp(&b.id));
            let mut messages = vec![(true, format!("Boss bars ({}):", bars.len()))];
            for bar in bars {
                messages.push((
                    true,
                    format!("- {}: {} ({}/{})", bar.id, bar.name, bar.value, bar.max),
                ));
            }
            return CommandResult {
                success: true,
                messages,
                effects: Vec::new(),
            };
        }
        if action == "add" {
            let bar_id = c.args[1].clone();
            if self.snap.bossbars.iter().any(|b| b.id == bar_id) {
                return err(format!("Boss bar {} already exists", bar_id));
            }
            let name = velors_command::component::bedrock_plain_text(&c.args[2..].join(" "));
            self.snap.bossbars.push(Bossbar {
                id: bar_id.clone(),
                name: name.clone(),
                // Match the server's BossbarEffect::Add arm
                // (value 0), not a local 100 the next
                // snapshot would contradict.
                value: 0,
                max: 100,
                color: 5,
                overlay: 0,
                visible: true,
                players: vec![c.sender.name.clone()],
            });
            return ok_fx(
                format!(
                    "Created boss bar [{}] (BossEvent packet; not tied to a boss)",
                    bar_id
                ),
                vec![Effect::Bossbar(BossbarEffect::Add {
                    id: bar_id,
                    name,
                    players: vec![c.sender.name.clone()],
                })],
            );
        }
        let bar_id = c.args[1].clone();
        let bar = match self.snap.bossbars.iter().find(|b| b.id == bar_id).cloned() {
            Some(b) => b,
            None => return err(format!("Unknown boss bar: {}", bar_id)),
        };
        match action.as_str() {
            "remove" => {
                self.snap.bossbars.retain(|b| b.id != bar_id);
                ok_fx(
                    format!("Removed boss bar [{}]", bar_id),
                    vec![Effect::Bossbar(BossbarEffect::Remove { id: bar_id })],
                )
            }
            "get" => {
                let option = c
                    .args
                    .get(2)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| "value".into());
                let value = match option.as_str() {
                    "value" => bar.value.to_string(),
                    "max" => bar.max.to_string(),
                    "name" => bar.name.clone(),
                    "visible" => {
                        if bar.visible {
                            "True".into()
                        } else {
                            "False".into()
                        }
                    }
                    "players" => {
                        let mut players = bar.players.clone();
                        players.sort();
                        players.join(", ")
                    }
                    _ => return err(format!("Unknown option: {}", option)),
                };
                ok(format!("Boss bar [{}] {}: {}", bar_id, option, value))
            }
            "set" => {
                let option = c.args[2].to_lowercase();
                let raw_value = c.args[3..].join(" ");
                // Value in the form the server arm applies:
                // color/style as bytes, players as a
                // comma-joined name list (it splits on ',',
                // so space-joined names became one bogus
                // player), name flattened like add.
                let value = match option.as_str() {
                    "name" => velors_command::component::bedrock_plain_text(&raw_value),
                    // Bounds (value >= 0, max >= 1) are owned by
                    // the tree_misc gate (int_min nodes).
                    "value" | "max" => raw_value,
                    "color" => {
                        let names: Vec<&str> =
                            COLORS.iter().map(|(n, _)| *n).collect();
                        match velors_command::args::bedrock_enum(
                            &names,
                            &raw_value,
                        )
                        .and_then(|name| {
                            COLORS
                                .iter()
                                .find(|(n, _)| *n == name)
                                .map(|(_, byte)| *byte)
                        }) {
                            Some(byte) => byte.to_string(),
                            None => {
                                return err(format!(
                                    "Color must be one of: {}",
                                    COLORS
                                        .iter()
                                        .map(|(n, _)| *n)
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ))
                            }
                        }
                    }
                    "visible" => raw_value.to_lowercase(),
                    "players" => {
                        // Every token must resolve through the
                        // single target owner: a plain name was
                        // stored unchecked (a nonexistent viewer
                        // claimed success and could never render)
                        // and a selector matching nobody was
                        // silently dropped beside a valid name.
                        // Canonical names, deduplicated (set
                        // semantics, like the tree's PLAYERS arg).
                        let mut names: Vec<String> = Vec::new();
                        for token in raw_value.split_whitespace() {
                            let targets =
                                self.targets(c.sender, Some(token));
                            if targets.is_empty() {
                                return err("No player was found");
                            }
                            for target in targets {
                                if !names.contains(&target.name) {
                                    names.push(target.name);
                                }
                            }
                        }
                        if names.is_empty() {
                            return err("No player was found");
                        }
                        names.join(",")
                    }
                    "style" => {
                        let names: Vec<&str> =
                            STYLES.iter().map(|(n, _)| *n).collect();
                        match velors_command::args::bedrock_enum(
                            &names,
                            &raw_value,
                        )
                        .and_then(|name| {
                            STYLES
                                .iter()
                                .find(|(n, _)| *n == name)
                                .map(|(_, byte)| *byte)
                        }) {
                            Some(byte) => byte.to_string(),
                            None => {
                                return err(
                                    "Style must be progress or notched_6/10/12/20",
                                )
                            }
                        }
                    }
                    _ => return err(format!("Unknown bossbar option: {}", option)),
                };
                // Mirror the set in the snapshot copy (like
                // team modify) so a chained /bossbar get in
                // this Exec does not report the stale value.
                if let Some(bar) =
                    self.snap.bossbars.iter_mut().find(|b| b.id == bar_id)
                {
                    match option.as_str() {
                        "name" => bar.name = value.clone(),
                        "value" => {
                            bar.value = velors_core::text::parse_java_long(&value).unwrap_or(bar.value)
                        }
                        "max" => bar.max = velors_core::text::parse_java_long(&value).unwrap_or(bar.max),
                        "color" => {
                            bar.color = velors_command::args::bedrock_u8(&value)
                                .unwrap_or(bar.color)
                        }
                        "style" => {
                            bar.overlay = velors_command::args::bedrock_u8(&value)
                                .unwrap_or(bar.overlay)
                        }
                        "visible" => bar.visible = value == "true",
                        "players" => {
                            bar.players = value
                                .split(',')
                                .map(|n| n.trim().to_string())
                                .collect()
                        }
                        _ => {}
                    }
                }
                ok_fx(
                    format!("Boss bar [{}] {} updated", bar_id, option),
                    vec![Effect::Bossbar(BossbarEffect::Set {
                        id: bar_id,
                        option,
                        value,
                    })],
                )
            }
            _ => err(format!("Unknown bossbar action: {}", action)),
        }
    }

    // -- worldborder / forceload -------------------------------------------------

    fn cmd_worldborder(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        let border = self.snap.worldborder.clone();
        if c.args.is_empty()
            || (c.args[0].to_lowercase() == "get" && c.args.len() == 1)
        {
            return ok(format!(
                "World border is {} blocks wide centered at {}, {}",
                velors_core::java_number::format_fixed(border.size(), 0),
                velors_core::java_number::format_fixed2(border.center()[0]),
                velors_core::java_number::format_fixed2(border.center()[1])
            ));
        }
        let action = c.args[0].to_lowercase();
        let mut new_border = border;
        let message = match action.as_str() {
            "set" | "add" => {
                if c.args.len() != 2 {
                    return err(format!("Usage: /worldborder {} <distance>", action));
                }
                // NaN/inf used to be stored as the border size,
                // and any finite magnitude was accepted: set
                // 1e308 stuck, and add on top of it overflowed
                // the stored size to inf. Vanilla bounds the
                // argument to ±MAX_SIZE and fails (no silent
                // clamp) when the resulting diameter leaves
                // 1..=MAX_SIZE.
                let distance: f64 = match velors_command::args::bedrock_double(
                    &c.args[1],
                    -velors_core::geometry::border::MAX_SIZE,
                    velors_core::geometry::border::MAX_SIZE,
                ) {
                    Some(v) => {
                        v
                    }
                    _ => {
                        return err(format!(
                            "Distance must be between {} and {}",
                            velors_core::java_number::double_to_string(-velors_core::geometry::border::MAX_SIZE),
                            velors_core::java_number::double_to_string(velors_core::geometry::border::MAX_SIZE)
                        ))
                    }
                };
                let size = if action == "set" {
                    distance
                } else {
                    new_border.size() + distance
                };
                if !(1.0..=velors_core::geometry::border::MAX_SIZE).contains(&size) {
                    return err(format!(
                        "World border size must be between 1 and {}",
                        velors_core::java_number::double_to_string(velors_core::geometry::border::MAX_SIZE)
                    ));
                }
                new_border.set_size(size).expect("validated border size");
                format!(
                    "World border set to {} blocks wide (damage enforced; no wall rendering)",
                    velors_core::java_number::format_fixed(new_border.size(), 1)
                )
            }
            "center" => {
                if c.args.len() != 3 {
                    return err("Usage: /worldborder center <x> <z>");
                }
                // Parse in f64, not parse_coord's f32: at the
                // ±29,999,984 cap f32 spacing is 4 blocks, so
                // 29999985 rounded down inside the cap and
                // was stored, and any finite f32 magnitude
                // (center 1e30) was accepted with no cap at
                // all. java_parse_double accepts NaN/Infinity
                // (and 1e999 overflows to inf), so finiteness
                // and the vanilla center cap are checked on
                // the resolved value, ~relative included.
                let coord = |token: &str, base: f32| -> Option<f64> {
                    let (relative, rest) =
                        match token.strip_prefix(['~', '^']) {
                            Some(rest) => (true, rest),
                            None => (false, token),
                        };
                    let value = if rest.is_empty() {
                        if relative { 0.0 } else { return None }
                    } else {
                        velors_command::args::java_parse_double(
                            rest,
                        )?
                    };
                    let resolved = if relative {
                        f64::from(base) + value
                    } else {
                        value
                    };
                    (resolved.is_finite()
                        && resolved.abs() <= velors_core::geometry::border::MAX_CENTER)
                        .then_some(resolved)
                };
                let x = coord(&c.args[1], c.sender.position.0);
                let z = coord(&c.args[2], c.sender.position.2);
                match (x, z) {
                    (Some(x), Some(z)) => {
                        new_border.set_center([x, z]).expect("validated border centre");
                        format!(
                            "World border center set to {}, {}",
                            velors_core::java_number::format_fixed2(x),
                            velors_core::java_number::format_fixed2(z)
                        )
                    }
                    _ => {
                        return err(format!(
                            "Coordinates must be numbers between {} and {}",
                            velors_core::java_number::double_to_string(-velors_core::geometry::border::MAX_CENTER),
                            velors_core::java_number::double_to_string(velors_core::geometry::border::MAX_CENTER)
                        ))
                    }
                }
            }
            "damage" => {
                if c.args.len() != 3 {
                    return err("Usage: /worldborder damage <amount|buffer> <value>");
                }
                // Vanilla takes a float here; an f64-only
                // magnitude (1e308) overflowed the per-tick
                // damage product to inf downstream.
                let value: f64 = match velors_command::args::bedrock_double(&c.args[2], 0.0, f64::MAX) {
                    Some(v) if (v as f32).is_finite() => {
                        v
                    }
                    _ => return err("Value must be a non-negative finite number"),
                };
                match c.args[1].to_lowercase().as_str() {
                    "amount" => new_border.set_damage_per_block(value),
                    "buffer" => new_border.set_damage_safe_zone(value),
                    _ => return err("Use damage amount or damage buffer"),
                }
                format!(
                    "World border damage {} set to {}",
                    c.args[1],
                    velors_core::java_number::format_fixed2(value)
                )
            }
            "warning" => {
                if c.args.len() != 3 {
                    return err("Usage: /worldborder warning <distance|time> <value>");
                }
                // Vanilla takes an int; i64::MAX was stored.
                let value: i64 = match velors_core::text::parse_java_long(&c.args[2]) {
                    Some(v) if (0..=i64::from(i32::MAX)).contains(&v) => v,
                    _ => return err("Value must be a non-negative number"),
                };
                match c.args[1].to_lowercase().as_str() {
                    "distance" => new_border.set_warning_blocks(value as i32),
                    "time" => new_border.set_warning_time(value as i32),
                    _ => return err("Use warning distance or warning time"),
                }
                format!("World border warning {} set to {}", c.args[1], value)
            }
            _ => return err(format!("Unknown worldborder action: {}", action)),
        };
        self.snap.worldborder = new_border.clone();
        ok_fx(message, vec![Effect::WorldBorder(new_border)])
    }

    fn cmd_forceload(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax is owned by velors_command::tree_world::command_id
        // at dispatch.
        let action = c.args[0].to_lowercase();
        if action == "remove" && c.args.len() == 2 {
            // `forceload remove all` (tree shape): clear every
            // force-loaded chunk through the same effect channel.
            let chunks = std::mem::take(&mut self.snap.forceload_chunks);
            let removed = chunks.len();
            return ok_fx(
                format!("Stopped force loading {} chunk(s)", removed),
                vec![Effect::Forceload {
                    chunks,
                    add: false,
                }],
            );
        }
        let chunk_of = |exec: &Self, x_token: &str, z_token: &str| -> Option<(i32, i32)> {
            let _ = exec;
            let x = velors_command::args::bedrock_coord(x_token, c.sender.position.0)?;
            let z = velors_command::args::bedrock_coord(z_token, c.sender.position.2)?;
            Some(((x / 16.0).floor() as i32, (z / 16.0).floor() as i32))
        };
        if action == "query" {
            if c.args.len() == 3 {
                return match chunk_of(self, &c.args[1], &c.args[2]) {
                    Some((cx, cz)) => ok(format!(
                        "Chunk [{}, {}] is {}",
                        cx,
                        cz,
                        if self.snap.forceload_chunks.contains(&(cx, cz)) {
                            "force loaded"
                        } else {
                            "not force loaded"
                        }
                    )),
                    None => err("Coordinates must be numbers"),
                };
            }
            let mut chunks = self.snap.forceload_chunks.clone();
            chunks.sort();
            return ok(format!(
                "{} chunk(s) force loaded: {}",
                chunks.len(),
                chunks
                    .iter()
                    .map(|(cx, cz)| format!("[{}, {}]", cx, cz))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let (x1, z1) = match chunk_of(self, &c.args[1], &c.args[2]) {
            Some(v) => v,
            None => return err("Coordinates must be numbers"),
        };
        let (x2, z2) = if c.args.len() == 5 {
            match chunk_of(self, &c.args[3], &c.args[4]) {
                Some(v) => v,
                None => return err("Coordinates must be numbers"),
            }
        } else {
            (x1, z1)
        };
        // Cap before materialising the rectangle: checking
        // chunks.len() after the loops meant a wide-but-valid
        // range (0 0 to 160000 160000 = 10001x10001 chunks)
        // allocated ~100M entries before being rejected.
        // Spans are i128: chunk_of saturates huge coordinates
        // to the i32 edges, so the product can exceed i64.
        let chunk_count =
            (i128::from(x1.max(x2)) - i128::from(x1.min(x2)) + 1)
                * (i128::from(z1.max(z2)) - i128::from(z1.min(z2)) + 1);
        if chunk_count > 256 {
            return err("Too many chunks (max 256 at once)");
        }
        let mut chunks = Vec::new();
        for cx in x1.min(x2)..=x1.max(x2) {
            for cz in z1.min(z2)..=z1.max(z2) {
                chunks.push((cx, cz));
            }
        }
        match action.as_str() {
            "add" => {
                for chunk in &chunks {
                    if !self.snap.forceload_chunks.contains(chunk) {
                        self.snap.forceload_chunks.push(*chunk);
                    }
                }
                ok_fx(
                    format!(
                        "Force loaded {} chunk(s) (generated and cached; not ticked)",
                        chunks.len()
                    ),
                    vec![Effect::Forceload { chunks, add: true }],
                )
            }
            "remove" => {
                let removed = chunks
                    .iter()
                    .filter(|chunk| self.snap.forceload_chunks.contains(chunk))
                    .count();
                self.snap.forceload_chunks.retain(|ch| !chunks.contains(ch));
                ok_fx(
                    format!("Stopped force loading {} chunk(s)", removed),
                    vec![Effect::Forceload {
                        chunks,
                        add: false,
                    }],
                )
            }
            _ => err(format!("Unknown forceload action: {}", action)),
        }
    }
}

// ---------------------------------------------------------------------------
// Bedrock commands (BH171): live on existing Effect channels where
// one exists; packet-only commands validate Bedrock syntax and
// resolve targets, then fail honestly (see module doc).
// ---------------------------------------------------------------------------

/// Reserved `Effect::DataStorage` id for Bedrock command state
/// that has no dedicated effect (named ticking areas, saved
/// structures, mob-event toggles). The server stores the pairs
/// in memory and feeds them back in the next snapshot; it does
/// not persist them yet, which the status rows say out loud.
pub static BEDROCK_COMMAND_STORAGE: &str = "velors:commands";

impl Exec {
    /// Current Bedrock-command storage pairs (snapshot copy).
    fn bh_pairs(&self) -> Vec<(String, String)> {
        self.snap
            .storage_data
            .iter()
            .find(|(id, _)| id == BEDROCK_COMMAND_STORAGE)
            .map(|(_, pairs)| pairs.clone())
            .unwrap_or_default()
    }
    fn bh_get(&self, key: &str) -> Option<String> {
        self.bh_pairs()
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    /// Set one key in the snapshot copy and return the effect
    /// that makes the server store the same pairs (the server
    /// replaces the entry wholesale, so always send all pairs).
    // Single-key forms delegate to bh_set_many (one owner
    // of the replace-or-append / retain logic); identical
    // pair order and snapshot update.
    fn bh_set(&mut self, key: &str, value: String) -> Effect {
        self.bh_set_many(vec![(key.to_string(), Some(value))])
    }
    fn bh_remove(&mut self, key: &str) -> Effect {
        self.bh_set_many(vec![(key.to_string(), None)])
    }
    fn bh_store(&mut self, pairs: Vec<(String, String)>) -> Effect {
        if let Some(entry) = self
            .snap
            .storage_data
            .iter_mut()
            .find(|(id, _)| id == BEDROCK_COMMAND_STORAGE)
        {
            entry.1 = pairs.clone();
        } else {
            self.snap
                .storage_data
                .push((BEDROCK_COMMAND_STORAGE.to_string(), pairs.clone()));
        }
        Effect::DataStorage {
            storage_id: BEDROCK_COMMAND_STORAGE.to_string(),
            pairs,
            remove: None,
        }
    }
    /// Block position from three coordinate tokens at `index`.
    fn block_pos_args(&self, c: &Call, index: usize) -> Option<BlockPos> {
        let pos =
            self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, index, true)?;
        Some((pos.0 as i32, pos.1 as i32, pos.2 as i32))
    }

    // -- tickingarea -----------------------------------------------------
    // Bedrock syntax; runs on Effect::Forceload (the server's
    // force-loaded chunk set) with named areas in BH storage.
    // Vanilla ticking areas also tick entities/blocks and are
    // per-dimension + persisted; this set is none of those yet.
    fn cmd_tickingarea(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        const USAGE: &str = "Usage: /tickingarea <add|remove|remove_all|list|preload> ...";
        if c.args.is_empty() {
            return err(USAGE);
        }
        // Named areas: key "tickingarea:<name>", value
        // "preload=<0|1>;x,z;x,z;...".
        let area_key = |name: &str| format!("tickingarea:{}", name);
        let parse_area = |value: &str| -> (bool, Vec<(i32, i32)>) {
            let mut preload = false;
            let mut chunks = Vec::new();
            for part in value.split(';') {
                if let Some(v) = part.strip_prefix("preload=") {
                    preload = v == "1";
                } else if let Some((x, z)) = part.split_once(',') {
                    if let (Some(x), Some(z)) =
                        (velors_command::args::bedrock_int(x, i32::MIN, i32::MAX), velors_command::args::bedrock_int(z, i32::MIN, i32::MAX))
                    {
                        chunks.push((x, z));
                    }
                }
            }
            (preload, chunks)
        };
        let encode_area = |preload: bool, chunks: &[(i32, i32)]| -> String {
            let mut out = format!("preload={}", i32::from(preload));
            for (x, z) in chunks {
                out.push_str(&format!(";{},{}", x, z));
            }
            out
        };
        match c.args[0].to_lowercase().as_str() {
            "add" => {
                // add <from> <to> [name] [preload]
                // add circle <center> <radius> [name] [preload]
                let (chunks, rest): (Vec<(i32, i32)>, usize) =
                    if c.args.get(1).is_some_and(|a| a.eq_ignore_ascii_case("circle")) {
                        let Some(center) = self.block_pos_args(c, 2) else {
                            return err("Usage: /tickingarea add circle <center> <radius> [name] [preload]");
                        };
                        let Some(radius) = c
                            .args
                            .get(5)
                            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
                        else {
                            return err("Radius must be a number");
                        };
                        if !(1..=4).contains(&radius) {
                            return err("Radius must be between 1 and 4 chunks");
                        }
                        let (cx, cz) = (center.0.div_euclid(16), center.2.div_euclid(16));
                        let mut chunks = Vec::new();
                        for x in cx - radius..=cx + radius {
                            for z in cz - radius..=cz + radius {
                                if (x - cx) * (x - cx) + (z - cz) * (z - cz)
                                    <= radius * radius
                                {
                                    chunks.push((x, z));
                                }
                            }
                        }
                        (chunks, 6)
                    } else {
                        let (Some(from), Some(to)) = (
                            self.block_pos_args(c, 1),
                            self.block_pos_args(c, 4),
                        ) else {
                            return err("Usage: /tickingarea add <from> <to> [name] [preload]");
                        };
                        let (x1, x2) = (
                            from.0.div_euclid(16).min(to.0.div_euclid(16)),
                            from.0.div_euclid(16).max(to.0.div_euclid(16)),
                        );
                        let (z1, z2) = (
                            from.2.div_euclid(16).min(to.2.div_euclid(16)),
                            from.2.div_euclid(16).max(to.2.div_euclid(16)),
                        );
                        // Cap before materialising the
                        // rectangle (same defect as
                        // /forceload): the shared >100 check
                        // below ran only after the loops, so
                        // 0 64 0 to 160000 64 160000 allocated
                        // 10001x10001 chunk entries first.
                        let chunk_count =
                            (i128::from(x2) - i128::from(x1) + 1)
                                * (i128::from(z2) - i128::from(z1) + 1);
                        if chunk_count > 100 {
                            return err(format!(
                                "Ticking area is too large: {} chunks (max 100)",
                                chunk_count
                            ));
                        }
                        let mut chunks = Vec::new();
                        for x in x1..=x2 {
                            for z in z1..=z2 {
                                chunks.push((x, z));
                            }
                        }
                        (chunks, 7)
                    };
                if chunks.len() > 100 {
                    return err(format!(
                        "Ticking area is too large: {} chunks (max 100)",
                        chunks.len()
                    ));
                }
                let name = c.args.get(rest).cloned();
                let preload = match c.args.get(rest + 1) {
                    Some(v) => match velors_command::args::bedrock_bool(v) {
                        Some(b) => b,
                        None => return err("Preload must be true or false"),
                    },
                    None => false,
                };
                if let Some(name) = &name {
                    if self.bh_get(&area_key(name)).is_some() {
                        return err(format!(
                            "A ticking area named {} already exists",
                            name
                        ));
                    }
                }
                for chunk in &chunks {
                    if !self.snap.forceload_chunks.contains(chunk) {
                        self.snap.forceload_chunks.push(*chunk);
                    }
                }
                let mut effects =
                    vec![Effect::Forceload { chunks: chunks.clone(), add: true }];
                if let Some(name) = &name {
                    effects.push(
                        self.bh_set(&area_key(name), encode_area(preload, &chunks)),
                    );
                }
                ok_fx(
                    format!(
                        "Added ticking area{} covering {} chunk(s) (force-loaded; not ticked like vanilla yet{})",
                        name.as_ref()
                            .map(|n| format!(" {}", n))
                            .unwrap_or_default(),
                        chunks.len(),
                        // Core forceload effect is real, so add
                        // stays success:true; the preload flag
                        // alone has no consumer and must not be
                        // silently claimed as applied.
                        if preload {
                            "; preload flag stored, preload loading not applied yet"
                        } else {
                            ""
                        }
                    ),
                    effects,
                )
            }
            "remove" => {
                if c.args.len() < 2 {
                    return err("Usage: /tickingarea remove <position|name>");
                }
                if let Some(pos) = self.block_pos_args(c, 1) {
                    let chunk = (pos.0.div_euclid(16), pos.2.div_euclid(16));
                    if !self.snap.forceload_chunks.contains(&chunk) {
                        return err("No ticking area at that position");
                    }
                    self.snap.forceload_chunks.retain(|ch| *ch != chunk);
                    // Drop the chunk from any named area too.
                    let mut effects = vec![Effect::Forceload {
                        chunks: vec![chunk],
                        add: false,
                    }];
                    for (key, value) in self.bh_pairs() {
                        if key.starts_with("tickingarea:") {
                            let (preload, mut chunks) = parse_area(&value);
                            if chunks.contains(&chunk) {
                                chunks.retain(|ch| *ch != chunk);
                                effects.push(self.bh_set(
                                    &key,
                                    encode_area(preload, &chunks),
                                ));
                            }
                        }
                    }
                    return ok_fx(
                        format!(
                            "Removed ticking area chunk [{}, {}]",
                            chunk.0, chunk.1
                        ),
                        effects,
                    );
                }
                let name = &c.args[1];
                let Some(value) = self.bh_get(&area_key(name)) else {
                    return err(format!("No ticking area named {}", name));
                };
                let (_, chunks) = parse_area(&value);
                self.snap
                    .forceload_chunks
                    .retain(|ch| !chunks.contains(ch));
                let mut effects =
                    vec![Effect::Forceload { chunks: chunks.clone(), add: false }];
                effects.push(self.bh_remove(&area_key(name)));
                ok_fx(
                    format!(
                        "Removed ticking area {} ({} chunk(s))",
                        name,
                        chunks.len()
                    ),
                    effects,
                )
            }
            "remove_all" => {
                let count = self.snap.forceload_chunks.len();
                let chunks = std::mem::take(&mut self.snap.forceload_chunks);
                let mut effects =
                    vec![Effect::Forceload { chunks, add: false }];
                for (key, _) in self.bh_pairs() {
                    if key.starts_with("tickingarea:") {
                        effects.push(self.bh_remove(&key));
                    }
                }
                ok_fx(
                    format!("Removed all ticking areas ({} chunk(s))", count),
                    effects,
                )
            }
            "list" => {
                if c.args.len() > 1
                    && !c.args[1].eq_ignore_ascii_case("all-dimensions")
                {
                    return err("Usage: /tickingarea list [all-dimensions]");
                }
                let mut messages = vec![(
                    true,
                    format!(
                        "Ticking areas: {} chunk(s) force-loaded (dimension {})",
                        self.snap.forceload_chunks.len(),
                        bedrock_dimension_name_or_overworld(c.dim)
                    ),
                )];
                for (key, value) in self.bh_pairs() {
                    if let Some(name) = key.strip_prefix("tickingarea:") {
                        let (preload, chunks) = parse_area(&value);
                        messages.push((
                            true,
                            format!(
                                "- {}: {} chunk(s), preload {}",
                                name,
                                chunks.len(),
                                preload
                            ),
                        ));
                    }
                }
                CommandResult { success: true, messages, effects: Vec::new() }
            }
            "preload" => {
                if c.args.len() < 2 {
                    return err("Usage: /tickingarea preload <position|name> [true|false]");
                }
                // Position form has 3 coords; name form is one token.
                let (name, value_index) =
                    if self.block_pos_args(c, 1).is_some() && c.args.len() >= 4 {
                        let pos = self.block_pos_args(c, 1).unwrap();
                        let chunk =
                            (pos.0.div_euclid(16), pos.2.div_euclid(16));
                        let found = self.bh_pairs().into_iter().find(|(k, v)| {
                            k.starts_with("tickingarea:")
                                && parse_area(v).1.contains(&chunk)
                        });
                        match found {
                            Some((key, _)) => {
                                (key["tickingarea:".len()..].to_string(), 4)
                            }
                            None => {
                                return err(
                                    "No named ticking area at that position",
                                )
                            }
                        }
                    } else {
                        (c.args[1].clone(), 2)
                    };
                let Some(value) = self.bh_get(&area_key(&name)) else {
                    return err(format!("No ticking area named {}", name));
                };
                let (preload, chunks) = parse_area(&value);
                match c.args.get(value_index) {
                    // Query: success:true is honest (stored
                    // value only, disclosed not applied).
                    None => ok(format!(
                        "Ticking area {} preload is {} (stored value; not applied yet: no preload consumer reads it)",
                        name, preload
                    )),
                    Some(v) => match velors_command::args::bedrock_bool(v) {
                        Some(b) => {
                            let effect = self.bh_set(
                                &area_key(&name),
                                encode_area(b, &chunks),
                            );
                            // No core effect here: the flag is
                            // only stored and nothing reads it
                            // (zero preload consumers outside
                            // this file), so claiming success
                            // was the mobevent-class lie.
                            // Storage effect still persists.
                            Self::stored_partial_fx(
                                format!(
                                    "Ticking area {} preload set to {}",
                                    name, b
                                ),
                                "preload loading (no chunk preload consumer reads the stored flag yet)",
                                effect,
                            )
                        }
                        None => err("Preload must be true or false"),
                    },
                }
            }
            other => err(format!("Unknown tickingarea action: {}", other)),
        }
    }

    // -- structure -------------------------------------------------------
    // Bedrock syntax; saved structures live in BH storage as a
    // palette + run-length block list (block names only, no
    // states, no .mcstructure file, not persisted). Load writes
    // through World::set_block and reports BlocksChanged, the
    // same path setblock/fill/clone use.
    fn cmd_structure(
        &mut self,
        ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        const MAX_BLOCKS: i64 = 65_536;
        if c.args.is_empty() {
            return err("Usage: /structure <save|load|delete|list> ...");
        }
        let key_of = |name: &str| format!("structure:{}", name.to_lowercase());
        match c.args[0].to_lowercase().as_str() {
            "save" => {
                if c.args.len() < 8 {
                    return err("Usage: /structure save <name> <from> <to> [includeEntities] [saveMode] [includeBlocks]");
                }
                let name = c.args[1].clone();
                let (Some(from), Some(to)) = (
                    self.block_pos_args(c, 2),
                    self.block_pos_args(c, 5),
                ) else {
                    return err("Coordinates must be numbers");
                };
                let include_entities = match c.args.get(8) {
                    Some(v) => match velors_command::args::bedrock_bool(v) {
                        Some(b) => b,
                        None => return err("includeEntities must be true or false"),
                    },
                    None => true,
                };
                if let Some(mode) = c.args.get(9) {
                    if !matches!(mode.to_lowercase().as_str(), "memory" | "disk") {
                        return err("saveMode must be memory or disk");
                    }
                }
                let include_blocks = match c.args.get(10) {
                    Some(v) => match velors_command::args::bedrock_bool(v) {
                        Some(b) => b,
                        None => return err("includeBlocks must be true or false"),
                    },
                    None => true,
                };
                let lo = (
                    from.0.min(to.0),
                    from.1.min(to.1),
                    from.2.min(to.2),
                );
                let size = (
                    i64::from(from.0.max(to.0)) - i64::from(lo.0) + 1,
                    i64::from(from.1.max(to.1)) - i64::from(lo.1) + 1,
                    i64::from(from.2.max(to.2)) - i64::from(lo.2) + 1,
                );
                let volume = region_volume(from, to);
                if volume > MAX_BLOCKS {
                    return err(format!(
                        "Structure is too large for this server: {} blocks (max {})",
                        volume, MAX_BLOCKS
                    ));
                }
                // Palette + RLE in x-fastest order.
                let mut palette: Vec<String> = Vec::new();
                let mut runs: Vec<(usize, i64)> = Vec::new();
                if include_blocks {
                    for y in 0..size.1 {
                        for z in 0..size.2 {
                            for x in 0..size.0 {
                                let pos = (
                                    lo.0 + x as i32,
                                    lo.1 + y as i32,
                                    lo.2 + z as i32,
                                );
                                let block = ctx.block_name(pos, c.dim);
                                let idx = match palette.iter().position(|b| *b == block) {
                                    Some(i) => i,
                                    None => {
                                        palette.push(block);
                                        palette.len() - 1
                                    }
                                };
                                match runs.last_mut() {
                                    Some((last, count)) if *last == idx => {
                                        *count += 1
                                    }
                                    _ => runs.push((idx, 1)),
                                }
                            }
                        }
                    }
                }
                let mut entities = Vec::new();
                if include_entities {
                    for e in self.snap.entities.iter().filter(|e| {
                        e.dimension == c.dim
                            && e.position.0 >= lo.0 as f32
                            && e.position.0 < (lo.0 as i64 + size.0) as f32
                            && e.position.1 >= lo.1 as f32
                            && e.position.1 < (lo.1 as i64 + size.1) as f32
                            && e.position.2 >= lo.2 as f32
                            && e.position.2 < (lo.2 as i64 + size.2) as f32
                    }) {
                        entities.push(format!(
                            "{}@{:.2},{:.2},{:.2}",
                            e.kind,
                            e.position.0 - lo.0 as f32,
                            e.position.1 - lo.1 as f32,
                            e.position.2 - lo.2 as f32
                        ));
                    }
                }
                let value = format!(
                    "v1;size={},{},{};palette={};runs={};entities={}",
                    size.0,
                    size.1,
                    size.2,
                    palette.join(","),
                    runs.iter()
                        .map(|(i, n)| format!("{}:{}", i, n))
                        .collect::<Vec<_>>()
                        .join(","),
                    entities.join("|")
                );
                let effect = self.bh_set(&key_of(&name), value);
                ok_fx(
                    format!(
                        "Saved structure {} ({}x{}x{}, {} entit{}; in memory only, block states not stored)",
                        name,
                        size.0,
                        size.1,
                        size.2,
                        entities.len(),
                        if entities.len() == 1 { "y" } else { "ies" }
                    ),
                    vec![effect],
                )
            }
            "load" => {
                if c.args.len() < 5 {
                    return err("Usage: /structure load <name> <position> [rotation] [mirror] [animationMode] [animationSeconds] [includeEntities] [includeBlocks] [waterlogged] [integrity] [seed]");
                }
                let name = c.args[1].clone();
                let Some(origin) = self.block_pos_args(c, 2) else {
                    return err("Coordinates must be numbers");
                };
                let rotation = match c.args.get(5).map(|s| s.to_lowercase()).as_deref() {
                    None | Some("0_degrees") => 0,
                    Some("90_degrees") => 90,
                    Some("180_degrees") => 180,
                    Some("270_degrees") => 270,
                    Some(other) => {
                        return err(format!("Unknown rotation: {}", other))
                    }
                };
                let mirror = match c.args.get(6).map(|s| s.to_lowercase()).as_deref() {
                    None | Some("none") => (false, false),
                    Some("x") => (true, false),
                    Some("z") => (false, true),
                    Some("xz") => (true, true),
                    Some(other) => {
                        return err(format!("Unknown mirror: {}", other))
                    }
                };
                if let Some(mode) = c.args.get(7) {
                    if !matches!(
                        mode.to_lowercase().as_str(),
                        "block_by_block" | "layer_by_layer"
                    ) {
                        return err(
                            "animationMode must be block_by_block or layer_by_layer",
                        );
                    }
                }
                if let Some(seconds) = c.args.get(8) {
                    if velors_command::args::java_parse_double(seconds).is_none() {
                        return err("animationSeconds must be a number");
                    }
                }
                let bool_arg = |index: usize, label: &str| -> Result<bool, String> {
                    match c.args.get(index) {
                        None => Ok(true),
                        Some(v) => velors_command::args::bedrock_bool(v)
                            .ok_or_else(|| format!("{} must be true or false", label)),
                    }
                };
                let include_entities = match bool_arg(9, "includeEntities") {
                    Ok(b) => b,
                    Err(e) => return err(e),
                };
                let include_blocks = match bool_arg(10, "includeBlocks") {
                    Ok(b) => b,
                    Err(e) => return err(e),
                };
                if let Err(e) = bool_arg(11, "waterlogged") {
                    return err(e);
                }
                let integrity = match c.args.get(12) {
                    None => 100.0,
                    Some(v) => match velors_command::args::java_parse_double(v) {
                        Some(n) if (0.0..=100.0).contains(&n) => n,
                        _ => return err("integrity must be between 0 and 100"),
                    },
                };
                let Some(value) = self.bh_get(&key_of(&name)) else {
                    return err(format!(
                        "Structure {} does not exist (saved structures are in memory only)",
                        name
                    ));
                };
                // Parse the v1 encoding written by save above.
                let mut size = (0i64, 0i64, 0i64);
                let mut palette: Vec<String> = Vec::new();
                let mut runs: Vec<(usize, i64)> = Vec::new();
                let mut entities: Vec<String> = Vec::new();
                for field in value.split(';') {
                    if let Some(v) = field.strip_prefix("size=") {
                        let parts: Vec<i64> =
                            v.split(',').filter_map(velors_core::text::parse_java_long).collect();
                        if parts.len() == 3 {
                            size = (parts[0], parts[1], parts[2]);
                        }
                    } else if let Some(v) = field.strip_prefix("palette=") {
                        if !v.is_empty() {
                            palette =
                                v.split(',').map(|s| s.to_string()).collect();
                        }
                    } else if let Some(v) = field.strip_prefix("runs=") {
                        for run in v.split(',').filter(|r| !r.is_empty()) {
                            if let Some((i, n)) = run.split_once(':') {
                                if let (Ok(i), Some(n)) =
                                    (i.parse::<usize>(), velors_core::text::parse_java_long(n))
                                {
                                    runs.push((i, n));
                                }
                            }
                        }
                    } else if let Some(v) = field.strip_prefix("entities=") {
                        if !v.is_empty() {
                            entities =
                                v.split('|').map(|s| s.to_string()).collect();
                        }
                    }
                }
                if size.0 <= 0 || size.1 <= 0 || size.2 <= 0 {
                    return err(format!("Saved structure {} is corrupt", name));
                }
                // The stored encoding is not trusted input:
                // `/data modify storage velors:commands
                // structure:<name> set value "..."` writes this
                // same key, so a crafted size/runs pair reached
                // the placement loop unchecked -- size.0*size.2
                // overflowed i64, a run count of i64::MAX looped
                // near-endlessly for a 1-block volume, and a
                // multi-block footprint loaded onto i32::MAX
                // overflowed origin+tx (debug panic; release
                // wrap, writing at the opposite world edge).
                // Save caps volume at MAX_BLOCKS and writes runs
                // summing to at most the volume with in-range
                // palette indices, so anything else is corrupt
                // and is rejected before any block is written.
                let volume =
                    i128::from(size.0) * i128::from(size.1) * i128::from(size.2);
                let runs_total: i128 =
                    runs.iter().map(|(_, count)| i128::from(*count)).sum();
                if volume > i128::from(MAX_BLOCKS)
                    || runs_total > volume
                    || runs.iter().any(|(palette_index, count)| {
                        *count <= 0 || *palette_index >= palette.len()
                    })
                {
                    return err(format!("Saved structure {} is corrupt", name));
                }
                if include_blocks {
                    // Rotated footprint must fit the i32 block
                    // range from `origin` (same shifted-region
                    // rule as clone/testforblocks); a 90/270
                    // rotation swaps the x/z extents.
                    let (width, depth) = if matches!(rotation, 90 | 270) {
                        (size.2, size.0)
                    } else {
                        (size.0, size.2)
                    };
                    let fits = |origin_axis: i32, extent: i64| {
                        i64::from(origin_axis) + extent - 1
                            <= i64::from(i32::MAX)
                    };
                    if !fits(origin.0, width)
                        || !fits(origin.1, size.1)
                        || !fits(origin.2, depth)
                    {
                        return err("Structure destination is out of range");
                    }
                }
                let transform = |x: i64, z: i64| -> (i64, i64) {
                    let (mut x, mut z) = (x, z);
                    if mirror.0 {
                        x = size.0 - 1 - x;
                    }
                    if mirror.1 {
                        z = size.2 - 1 - z;
                    }
                    match rotation {
                        90 => (size.2 - 1 - z, x),
                        180 => (size.0 - 1 - x, size.2 - 1 - z),
                        270 => (z, size.0 - 1 - x),
                        _ => (x, z),
                    }
                };
                let mut positions: Vec<BlockPos> = Vec::new();
                let mut placed = 0i64;
                if include_blocks {
                    let mut index = 0i64;
                    for (palette_index, count) in &runs {
                        for _ in 0..*count {
                            let x = index % size.0;
                            let z = (index / size.0) % size.2;
                            let y = index / (size.0 * size.2);
                            index += 1;
                            let Some(block) = palette.get(*palette_index)
                            else {
                                continue;
                            };
                            if integrity < 100.0
                                && self.rng.range_f64(0.0, 100.0) >= integrity
                            {
                                continue;
                            }
                            let (tx, tz) = transform(x, z);
                            let pos = (
                                origin.0 + tx as i32,
                                origin.1 + y as i32,
                                origin.2 + tz as i32,
                            );
                            ctx.set_block(pos, c.dim, block, &[]);
                            positions.push(pos);
                            placed += 1;
                        }
                    }
                }
                let mut effects = Vec::new();
                if !positions.is_empty() {
                    effects.push(Effect::BlocksChanged {
                        dimension: c.dim,
                        positions,
                    });
                }
                if include_entities {
                    for entity in &entities {
                        if let Some((kind, at)) = entity.split_once('@') {
                            let coords: Vec<f32> = at
                                .split(',')
                                .filter_map(|p| {
                                        velors_command::args::bedrock_float(
                                            p,
                                            f32::MIN,
                                            f32::MAX,
                                        )
                                    })
                                .collect();
                            // Save only writes relative coords
                            // inside the footprint (its {:.2}
                            // rounding can land exactly on the
                            // size); a crafted
                            // entity (see above) at -1e30 made
                            // the mirror/rotation subtraction in
                            // `transform` overflow i64. Skip
                            // out-of-footprint records instead.
                            if coords.len() == 3
                                && (0.0..=size.0 as f32).contains(&coords[0])
                                && (0.0..=size.1 as f32).contains(&coords[1])
                                && (0.0..=size.2 as f32).contains(&coords[2])
                            {
                                let (tx, tz) = transform(
                                    coords[0].floor() as i64,
                                    coords[2].floor() as i64,
                                );
                                effects.push(Effect::Summon {
                                    kind: kind.to_string(),
                                    position: (
                                        origin.0 as f32 + tx as f32 + 0.5,
                                        origin.1 as f32 + coords[1],
                                        origin.2 as f32 + tz as f32 + 0.5,
                                    ),
                                    dimension: c.dim,
                                });
                            }
                        }
                    }
                }
                ok_fx(
                    format!(
                        "Loaded structure {} at {}, {}, {} ({} blocks placed instantly; animation/waterlogged not applied)",
                        name, origin.0, origin.1, origin.2, placed
                    ),
                    effects,
                )
            }
            "delete" => {
                if c.args.len() < 2 {
                    return err("Usage: /structure delete <name>");
                }
                let name = &c.args[1];
                if self.bh_get(&key_of(name)).is_none() {
                    return err(format!("Structure {} does not exist", name));
                }
                let effect = self.bh_remove(&key_of(name));
                ok_fx(format!("Deleted structure {}", name), vec![effect])
            }
            "list" => {
                if c.args.len() > 1 && !c.args[1].eq_ignore_ascii_case("all") {
                    return err("Usage: /structure list [all]");
                }
                let mut names: Vec<String> = self
                    .bh_pairs()
                    .into_iter()
                    .filter_map(|(k, _)| {
                        k.strip_prefix("structure:").map(|s| s.to_string())
                    })
                    .collect();
                names.sort();
                if names.is_empty() {
                    ok("No structures saved (in-memory structures only)")
                } else {
                    ok(format!(
                        "Saved structures ({}): {}",
                        names.len(),
                        names.join(", ")
                    ))
                }
            }
            other => err(format!("Unknown structure action: {}", other)),
        }
    }

    fn cmd_testforblocks(
        &mut self,
        ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Trailing junk used to be ignored and the comparison
        // still claimed success (same rule as /toggledownfall).
        if c.args.len() > 10 {
            return err(
                "Usage: /testforblocks <begin> <end> <destination> [all|masked]",
            );
        }
        let (Some(begin), Some(end), Some(dest)) = (
            self.block_pos_args(c, 0),
            self.block_pos_args(c, 3),
            self.block_pos_args(c, 6),
        ) else {
            return err(
                "Usage: /testforblocks <begin> <end> <destination> [all|masked]",
            );
        };
        let masked = match c.args.get(9).map(|s| s.to_lowercase()).as_deref() {
            None | Some("all") => false,
            Some("masked") => true,
            Some(other) => return err(format!("Unknown mode: {}", other)),
        };
        let lo = (begin.0.min(end.0), begin.1.min(end.1), begin.2.min(end.2));
        let hi = (begin.0.max(end.0), begin.1.max(end.1), begin.2.max(end.2));
        let volume = region_volume(lo, hi);
        if volume > 32_768 {
            return err("Region is too large (max 32768 blocks)");
        }
        // Same shifted-destination overflow as /clone: the
        // comparison target wrapped to the opposite world edge
        // (or panicked in debug) instead of failing.
        if shifted_region_bounds(dest, lo, lo, hi).is_none() {
            return err(
                "Destination region is out of range (shifted blocks would overflow the world coordinate range)",
            );
        }
        let mut compared = 0i64;
        for y in lo.1..=hi.1 {
            for z in lo.2..=hi.2 {
                for x in lo.0..=hi.0 {
                    let source = ctx.block_name((x, y, z), c.dim);
                    if masked && source == "minecraft:air" {
                        continue;
                    }
                    compared += 1;
                    let target = (
                        dest.0 + (x - lo.0),
                        dest.1 + (y - lo.1),
                        dest.2 + (z - lo.2),
                    );
                    // Bedrock `all` requires every block to
                    // match exactly, and `masked` only exempts
                    // source air: same name with different
                    // block states (log axis, stair facing,
                    // open door) is not a match. The runtime
                    // id encodes name + states, so compare it
                    // too -- name alone used to claim
                    // "identical" for differently-stated
                    // blocks. Name stays in the check for
                    // blocks whose runtime falls back to a
                    // shared default.
                    if ctx.block_name(target, c.dim) != source
                        || ctx.block_runtime(target, c.dim)
                            != ctx.block_runtime((x, y, z), c.dim)
                    {
                        return err(format!(
                            "Source and destination are not identical (first mismatch at {}, {}, {})",
                            x, y, z
                        ));
                    }
                }
            }
        }
        ok(format!(
            "Source and destination are identical ({} blocks compared)",
            compared
        ))
    }
}

impl Exec {
    // -- allowlist / permission / mobevent / music / toggledownfall -----
    fn cmd_allowlist(
        &mut self,
        ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Bedrock name for the whitelist store; same Effect.
        let result = self.cmd_whitelist(ctx, c);
        CommandResult {
            success: result.success,
            messages: result
                .messages
                .into_iter()
                .map(|(ok, text)| {
                    (
                        ok,
                        text.replace("whitelist", "allowlist")
                            .replace("Whitelist", "Allowlist")
                            .replace("whitelisted", "allowlisted"),
                    )
                })
                .collect(),
            effects: result.effects,
        }
    }

    fn cmd_permission(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() == 1 && c.args[0].eq_ignore_ascii_case("list") {
            let mut lines = vec![(true, "Player permissions:".to_string())];
            for player in &self.snap.players {
                lines.push((
                    true,
                    format!(
                        "- {}: {}",
                        player.name,
                        if player.op { "operator" } else { "member" }
                    ),
                ));
            }
            for op in &self.snap.ops {
                if !self
                    .snap
                    .players
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(op))
                {
                    lines.push((true, format!("- {}: operator (offline)", op)));
                }
            }
            return CommandResult {
                success: true,
                messages: lines,
                effects: Vec::new(),
            };
        }
        if c.args.len() < 2 || c.args.len() > 2 {
            // Trailing junk used to be ignored while the
            // permission change was applied and claimed.
            return err("Usage: /permission <player> <visitor|member|operator> or /permission list");
        }
        let name = c.args[0].clone();
        match c.args[1].to_lowercase().as_str() {
            "operator" | "member" => {
                let grant = c.args[1].eq_ignore_ascii_case("operator");
                let key = name.to_lowercase();
                let currently_op = self.snap.ops.contains(&key)
                    || self
                        .online_by_name(&name)
                        .map(|p| p.op)
                        .unwrap_or(false);
                if grant == currently_op {
                    return err(format!(
                        "{} is already {}",
                        name,
                        if grant { "operator" } else { "member" }
                    ));
                }
                if grant {
                    if !self.snap.ops.contains(&key) {
                        self.snap.ops.push(key);
                    }
                } else {
                    self.snap.ops.retain(|n| *n != key);
                }
                if let Some(target) = self.online_by_name(&name).cloned() {
                    self.update_player(target.id, |p| p.op = grant);
                }
                ok_fx(
                    format!(
                        "Set {}'s permission level to {}",
                        name,
                        if grant { "operator" } else { "member" }
                    ),
                    vec![Effect::SetOp { name, op: grant }],
                )
            }
            "visitor" => err(
                "Visitor permission has no server state yet (only member/operator are stored); not faked",
            ),
            other => err(format!("Unknown permission level: {}", other)),
        }
    }

    fn cmd_mobevent(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        const EVENTS: &[&str] = &[
            "minecraft:ender_dragon_event",
            "minecraft:pillager_patrols_event",
            "minecraft:wandering_trader_event",
            "events_enabled",
        ];
        if c.args.is_empty() || c.args.len() > 2 {
            // Trailing junk used to be ignored: the set form
            // still stored the toggle, the query still claimed
            // success. Reject before anything is stored.
            return err("Usage: /mobevent <event> [true|false]");
        }
        let Some(event) = velors_command::args::bedrock_id(&c.args[0]) else {
            return err(format!("Invalid mob event: {}", c.args[0]));
        };
        // events_enabled has no namespace in Bedrock syntax.
        let event = if event == "minecraft:events_enabled" {
            "events_enabled".to_string()
        } else {
            event
        };
        if !EVENTS.contains(&event.as_str()) {
            return err(format!(
                "Unknown mob event: {} (known: {})",
                c.args[0],
                EVENTS.join(", ")
            ));
        }
        let key = format!("mobevent:{}", event);
        match c.args.get(1) {
            // Query form: success:true is honest here — it only
            // reports the stored/default value and says not
            // applied (same rule as inputpermission/ability).
            None => ok(format!(
                "Mob event {} is {} ({})",
                event,
                self.bh_get(&key).as_deref().unwrap_or("true"),
                if event == "minecraft:wandering_trader_event" {
                    "applied: the wandering-trader spawner reads it"
                } else if event == "events_enabled" {
                    "applied to the wandering-trader spawner;                      patrol/dragon spawners do not read it yet"
                } else {
                    "stored/default value; not applied yet:                      mob spawner does not read it yet"
                }
            )),
            Some(v) => match velors_command::args::bedrock_bool(v) {
                Some(b) => {
                    // Set form: the wandering-trader toggle
                    // is applied (the server spawner tick
                    // reads it via velors-gameplay
                    // `wandering_trader::mob_event_enabled`),
                    // so it reports success with its storage
                    // effect. The other toggles are still
                    // stored-not-applied (success:false via
                    // `CommandResult::stored_not_applied`, as
                    // for the 12 packet-only commands);
                    // `events_enabled` reaches only the
                    // trader spawner so far. The storage
                    // effect persists either way.
                    let effect = self.bh_set(&key, b.to_string());
                    if event == "minecraft:wandering_trader_event" {
                        ok_fx(
                            format!("Mob event {} set to {}", event, b),
                            vec![effect],
                        )
                    } else {
                        Self::stored_partial_fx(
                            format!("Mob event {} set to {}", event, b),
                            if event == "events_enabled" {
                                "patrol/dragon spawners reading                                  events_enabled (wandering-trader                                  spawner already does)"
                            } else {
                                "mob spawner reading the stored                                  mobevent:* toggles"
                            },
                            effect,
                        )
                    }
                }
                None => err("Value must be true or false"),
            },
        }
    }

    fn cmd_music(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /music <play|queue|stop|volume> ...");
        }
        match c.args[0].to_lowercase().as_str() {
            "play" | "queue" => {
                if c.args.len() < 2 || c.args.len() > 6 {
                    return err("Usage: /music play <trackName> [player] [volume] [fadeSeconds] [repeatMode]");
                }
                let track = c.args[1].clone();
                let targets = match c.args.get(2) {
                    Some(token) => self.targets(c.sender, Some(token)),
                    None => vec![c.sender.clone()],
                };
                if targets.is_empty() {
                    return err("No player was found");
                }
                let volume = match c.args.get(3) {
                    None => 1.0,
                    Some(v) => match velors_command::args::java_parse_double(v) {
                        Some(n) if (0.0..=1.0).contains(&n) => n as f32,
                        _ => return err("Volume must be between 0 and 1"),
                    },
                };
                if let Some(fade) = c.args.get(4) {
                    // Disclosed as not applied below, but a bogus
                    // value must still fail, not pass silently
                    // (same rule as playsound minimumVolume).
                    match velors_command::args::java_parse_double(fade) {
                        Some(n) if n.is_finite() && n >= 0.0 => {}
                        _ => return err("fadeSeconds must be a non-negative number"),
                    }
                }
                if let Some(mode) = c.args.get(5) {
                    if !matches!(
                        mode.to_lowercase().as_str(),
                        "play_once" | "loop"
                    ) {
                        return err("repeatMode must be play_once or loop");
                    }
                }
                ok_fx(
                    format!(
                        "Playing music {} for {} player(s) (as a sound; fade/repeat/queue are not applied yet)",
                        track,
                        targets.len()
                    ),
                    vec![Effect::PlaySound {
                        targets: ids(&targets),
                        sound: track,
                        position: None,
                        volume,
                        pitch: 1.0,
                    }],
                )
            }
            "stop" => {
                if c.args.len() > 2 {
                    return err("Usage: /music stop [player]");
                }
                if let Some(token) = c.args.get(1) {
                    if self.targets(c.sender, Some(token)).is_empty() {
                        return err("No player was found");
                    }
                }
                err("/music stop needs a music packet effect (stopping all sounds would be wrong); not faked")
            }
            "volume" => {
                if c.args.len() > 2 {
                    return err("Usage: /music volume <volume>");
                }
                let Some(v) = c.args.get(1) else {
                    return err("Usage: /music volume <volume>");
                };
                match velors_command::args::java_parse_double(v) {
                    Some(n) if (0.0..=1.0).contains(&n) => err(
                        "/music volume needs a music packet effect; not faked",
                    ),
                    _ => err("Volume must be between 0 and 1"),
                }
            }
            other => err(format!("Unknown music action: {}", other)),
        }
    }

    fn cmd_toggledownfall(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // No-argument command (def overload is empty): trailing
        // junk must not toggle the weather and claim success,
        // same rule as the dispatch no-arg guard / cmd_list.
        if !c.args.is_empty() {
            return err("Usage: /toggledownfall (no arguments)");
        }
        // Flip + stored-weather fallback owned by
        // `velors_gameplay::commands::BedrockWeather::toggled_stored`
        // (single owner; no local copy): an unrecognized stored
        // weather counts as precipitation, so it toggles to clear.
        let weather =
            velors_gameplay::commands::BedrockWeather::toggled_stored(
                &self.snap.weather,
            )
            .as_str();
        self.snap.weather = weather.to_string();
        ok_fx(
            format!("Weather set to {}", weather),
            vec![Effect::SetWeather {
                weather: weather.to_string(),
                duration: None,
            }],
        )
    }

    // -- packet-only Bedrock commands (BH wave2: honest partial) -------
    // Syntax + target resolution are real and the resulting state
    // is stored under BEDROCK_COMMAND_STORAGE (mobevent set now
    // follows the same stored-not-applied rule), so queries
    // answer from it and an integrator can consume the keys to
    // emit the real packets. The final packet
    // has no Effect channel yet, so every mutation reply says
    // the state is stored and not applied yet and returns
    // success: false (queries excepted: they truthfully report
    // the stored value) — client-visible success is never
    // claimed, but the storage effect still persists the state.
    fn bh_set_many(
        &mut self,
        entries: Vec<(String, Option<String>)>,
    ) -> Effect {
        let mut pairs = self.bh_pairs();
        for (key, value) in entries {
            match value {
                Some(v) => {
                    if let Some(entry) =
                        pairs.iter_mut().find(|(k, _)| *k == key)
                    {
                        entry.1 = v;
                    } else {
                        pairs.push((key, v));
                    }
                }
                None => pairs.retain(|(k, _)| *k != key),
            }
        }
        self.bh_store(pairs)
    }
    fn bh_remove_prefix(&mut self, prefix: &str) -> Effect {
        let mut pairs = self.bh_pairs();
        pairs.retain(|(k, _)| !k.starts_with(prefix));
        self.bh_store(pairs)
    }
    /// Honest failure reply for a stored-but-not-applied
    /// Bedrock state change (`success: false`, storage effect
    /// still carried); `missing` names the packet/setter
    /// still needed. See `PACKET_ONLY_COMMANDS`.
    fn stored_partial(
        &mut self,
        detail: String,
        missing: &str,
        entries: Vec<(String, Option<String>)>,
    ) -> CommandResult {
        let effect = self.bh_set_many(entries);
        Self::stored_partial_fx(detail, missing, effect)
    }
    fn stored_partial_fx(
        detail: String,
        missing: &str,
        effect: Effect,
    ) -> CommandResult {
        CommandResult::stored_not_applied(
            format!(
                "{} (stored in {}; not applied yet: {})",
                detail, BEDROCK_COMMAND_STORAGE, missing
            ),
            vec![effect],
        )
    }
    fn player_key(target: &EntityRef) -> String {
        target.name.to_lowercase()
    }
    fn require_targets(
        &mut self,
        c: &Call,
        token: Option<&String>,
    ) -> Result<Vec<EntityRef>, CommandResult> {
        let Some(token) = token else {
            return Err(err("Missing target"));
        };
        let targets = self.targets(c.sender, Some(token));
        if targets.is_empty() {
            Err(err("No targets matched selector"))
        } else {
            Ok(targets)
        }
    }
    /// Like `require_targets`, but for entity (not player)
    /// arguments: dialogue's NPC, event's entity, playanimation's
    /// entity. `targets` is the player-only resolver, where a
    /// positive non-player type= (e.g. @e[type=zombie]) matches
    /// nothing by design, so routing entity arguments through it
    /// reported "No targets matched selector" for a live zombie
    /// and never reached the honest reply.
    fn require_entities(
        &mut self,
        c: &Call,
        token: Option<&String>,
    ) -> Result<Vec<EntityRef>, CommandResult> {
        let Some(token) = token else {
            return Err(err("Missing target"));
        };
        let targets = self.entities(c.sender, token);
        if targets.is_empty() {
            Err(err("No targets matched selector"))
        } else {
            Ok(targets)
        }
    }

    fn cmd_camera(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /camera <player> <clear|fade|set|target_entity|target_block|remove_target> ...");
        }
        let targets = match self.require_targets(c, c.args.first()) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let action = c.args[1].to_lowercase();
        // Lossless last-action record: clear and remove_target
        // are different CameraInstruction optionals, so neither
        // may collapse into a deleted key (spec rule 1); the
        // integrator reads action=... and decides re-apply.
        let value: Option<String> = match action.as_str() {
            "clear" | "remove_target" => {
                if c.args.len() > 2 {
                    return err(format!(
                        "Usage: /camera <player> {}",
                        action
                    ));
                }
                Some(format!("action={}", action))
            }
            "fade" => {
                // fade time <in> <hold> <out> color <r> <g> <b>
                if c.args.len() != 10
                    || !c.args[2].eq_ignore_ascii_case("time")
                    || !c.args[6].eq_ignore_ascii_case("color")
                {
                    return err("Usage: /camera <player> fade time <fadeIn> <hold> <fadeOut> color <r> <g> <b>");
                }
                for token in &c.args[3..6] {
                    // Finite only: Infinity / 1e999 used to pass
                    // `n >= 0.0` and be stored verbatim as a
                    // validated fade time no packet could carry
                    // (same rule as /music fadeSeconds).
                    match velors_command::args::java_parse_double(token) {
                        Some(n) if n.is_finite() && n >= 0.0 => {}
                        _ => {
                            return err(
                                "Fade times must be finite non-negative numbers",
                            )
                        }
                    }
                }
                for token in &c.args[7..10] {
                    match velors_command::args::bedrock_int(token, i32::MIN, i32::MAX) {
                        Some(n) if (0..=255).contains(&n) => {}
                        _ => return err("Fade color values must be 0-255"),
                    }
                }
                Some(format!(
                    "action=fade;fade_in={};hold={};fade_out={};color={},{},{}",
                    c.args[3], c.args[4], c.args[5], c.args[7],
                    c.args[8], c.args[9]
                ))
            }
            "set" => {
                if c.args.len() < 3 || velors_command::args::bedrock_id(&c.args[2]).is_none() {
                    return err("Usage: /camera <player> set <preset> ...");
                }
                // Preset id normalised; the sub-arg tail stays
                // raw until its field mapping is captured.
                Some(format!(
                    "action=set;preset={};tail={}",
                    velors_command::args::bedrock_id(&c.args[2]).expect("validated above"),
                    c.args[3..].join(" ")
                ))
            }
            "target_entity" => {
                // Resolved entity ids, not the raw selector:
                // a selector cannot be re-resolved later
                // against a changed world. (Runtime vs unique
                // id space is still the integrator's capture.)
                let entities = match self.require_entities(c, c.args.get(2)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                Some(format!(
                    "action=target_entity;entities={};tail={}",
                    entities
                        .iter()
                        .map(|e| e.id.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    c.args[3..].join(" ")
                ))
            }
            "target_block" => {
                // Resolved absolute block, not raw ~/^ tokens.
                let Some(pos) = self.block_pos_args(c, 2) else {
                    return err(
                        "Usage: /camera <player> target_block <x> <y> <z>",
                    );
                };
                if c.args.len() > 5 {
                    return err(
                        "Usage: /camera <player> target_block <x> <y> <z>",
                    );
                }
                Some(format!(
                    "action=target_block;block={},{},{}",
                    pos.0, pos.1, pos.2
                ))
            }
            other => return err(format!("Unknown camera action: {}", other)),
        };
        let entries = targets
            .iter()
            .map(|t| {
                (
                    format!("camera:{}", Self::player_key(t)),
                    value.clone(),
                )
            })
            .collect();
        self.stored_partial(
            format!(
                "Camera {} for {} player(s)",
                action,
                targets.len()
            ),
            "no Camera packet effect on this server yet",
            entries,
        )
    }

    fn cmd_camerashake(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        let (targets, value) = match c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .as_deref()
        {
            Some("add") => {
                if c.args.len() < 4 {
                    return err("Usage: /camerashake add <player> <intensity> <seconds> [positional|rotational]");
                }
                let targets = match self.require_targets(c, c.args.get(1)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                for token in &c.args[2..4] {
                    // Finite only, as in camera fade above:
                    // Infinity / 1e999 is not a storable shake.
                    match velors_command::args::java_parse_double(token) {
                        Some(n) if n.is_finite() && n >= 0.0 => {}
                        _ => {
                            return err(
                                "Intensity and seconds must be finite non-negative numbers",
                            )
                        }
                    }
                }
                if c.args.len() > 5 {
                    return err("Usage: /camerashake add <player> <intensity> <seconds> [positional|rotational]");
                }
                let kind = c
                    .args
                    .get(4)
                    .map(|k| k.to_lowercase())
                    .unwrap_or_else(|| "positional".to_string());
                if !matches!(kind.as_str(), "positional" | "rotational") {
                    return err("shakeType must be positional or rotational");
                }
                (
                    targets,
                    Some(format!(
                        "action=add;intensity={};seconds={};type={}",
                        c.args[2], c.args[3], kind
                    )),
                )
            }
            Some("stop") => {
                if c.args.len() > 2 {
                    return err("Usage: /camerashake stop [player]");
                }
                let targets = match c.args.get(1) {
                    Some(token) => {
                        match self.require_targets(c, Some(token)) {
                            Ok(t) => t,
                            Err(e) => return e,
                        }
                    }
                    None => vec![c.sender.clone()],
                };
                // Marker: the stop record is built per target
                // below so it can carry the shake it stopped
                // (deleting the key lost intensity/type).
                (targets, Some("action=stop".to_string()))
            }
            _ => {
                return err(
                    "Usage: /camerashake <add|stop> <player> [intensity] [seconds]",
                )
            }
        };
        let stopped = value.as_deref() == Some("action=stop");
        let action = if stopped { "stopped" } else { "added" };
        let entries = targets
            .iter()
            .map(|t| {
                let key =
                    format!("camerashake:{}", Self::player_key(t));
                let value = if stopped {
                    Some(format!(
                        "action=stop;previous={}",
                        self.bh_get(&key)
                            .unwrap_or_else(|| "none".to_string())
                    ))
                } else {
                    value.clone()
                };
                (key, value)
            })
            .collect();
        self.stored_partial(
            format!(
                "Camera shake {} for {} player(s)",
                action,
                targets.len()
            ),
            "no CameraShake packet effect on this server yet",
            entries,
        )
    }

    fn cmd_fog(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /fog <player> <push|pop|remove> [fogId] [userProvidedId]");
        }
        let targets = match self.require_targets(c, c.args.first()) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let action = c.args[1].to_lowercase();
        let (user_id, value) = match action.as_str() {
            "push" => {
                if c.args.len() > 4 {
                    // Trailing junk used to be ignored while the
                    // fog was stored (stored-not-applied).
                    return err(
                        "Usage: /fog <player> push <fogId> <userProvidedId>",
                    );
                }
                let Some(fog_id) =
                    c.args.get(2).and_then(|t| velors_command::args::bedrock_id(t))
                else {
                    return err(
                        "Usage: /fog <player> push <fogId> <userProvidedId>",
                    );
                };
                let Some(user_id) = c.args.get(3) else {
                    return err(
                        "Usage: /fog <player> push <fogId> <userProvidedId>",
                    );
                };
                (user_id.clone(), Some(fog_id))
            }
            "pop" | "remove" => {
                if c.args.len() > 3 {
                    return err("Usage: /fog <player> pop <userProvidedId>");
                }
                let Some(user_id) = c.args.get(2) else {
                    return err("Usage: /fog <player> pop <userProvidedId>");
                };
                // Real stack semantics: popping an id that was
                // never pushed is an error, not a silent success.
                for target in &targets {
                    let key = format!(
                        "fog:{}:{}",
                        Self::player_key(target),
                        user_id
                    );
                    if self.bh_get(&key).is_none() {
                        return err(format!(
                            "No fog with userProvidedId {} for {} (nothing removed)",
                            user_id, target.name
                        ));
                    }
                }
                (user_id.clone(), None)
            }
            other => return err(format!("Unknown fog action: {}", other)),
        };
        // Push order is stack order: re-pushing an existing
        // userProvidedId must move it to the end, not replace
        // in place, so a push is delete-then-set in one
        // storage effect (bh_set_many applies entries in
        // order). Pop/remove is the plain delete.
        let mut entries: Vec<(String, Option<String>)> = Vec::new();
        for t in &targets {
            let key = format!(
                "fog:{}:{}",
                Self::player_key(t),
                user_id
            );
            if value.is_some() {
                entries.push((key.clone(), None));
            }
            entries.push((key, value.clone()));
        }
        self.stored_partial(
            format!(
                "Fog {} ({}) for {} player(s)",
                action,
                user_id,
                targets.len()
            ),
            "no PlayerFog packet effect on this server yet",
            entries,
        )
    }

    fn cmd_hud(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        const ELEMENTS: &[&str] = &[
            "paperdoll", "armor", "tooltips", "touch_controls", "crosshair",
            "hotbar", "health", "progress_bar", "hunger", "air_bubbles",
            "horse_health", "status_effects", "item_text",
        ];
        if c.args.len() < 2 {
            return err("Usage: /hud <player> <hide|show|reset> [hudElement]");
        }
        let targets = match self.require_targets(c, c.args.first()) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let action = c.args[1].to_lowercase();
        if !matches!(action.as_str(), "hide" | "show" | "reset") {
            return err(format!("Unknown hud action: {}", c.args[1]));
        }
        let element = c.args.get(2).map(|e| e.to_lowercase());
        if let Some(element) = &element {
            if !ELEMENTS.contains(&element.as_str()) {
                return err(format!("Unknown HUD element: {}", element));
            }
        }
        let detail = format!(
            "HUD {} {} for {} player(s)",
            element.as_deref().unwrap_or("all elements"),
            action,
            targets.len()
        );
        if element.is_none() {
            // All-elements hide/show/reset supersedes every
            // per-element record: leaving e.g. hud:<player>:
            // hotbar=show beside hud:<player>:all=hide stored
            // two contradictory visibilities with no order an
            // integrator could trust (reset-all already
            // cleared them; hide/show-all did not). The action
            // itself is still recorded (hud:<player>:all =
            // hide/show/reset -- reset is a distinct SetHud
            // visibility, not show), never collapsed into
            // deleted keys. Each step updates the snapshot, so
            // the last effect carries the full remaining pair
            // set; a later per-element record appends after
            // the all record, keeping pair order as recency.
            // Intermediate effects are discarded on purpose:
            // each step already updated the snapshot via
            // bh_store, and the final bh_set_many effect
            // carries the full remaining pair set (the server
            // replaces the storage entry wholesale).
            for target in &targets {
                let prefix = format!("hud:{}:", Self::player_key(target));
                let _ = self.bh_remove_prefix(&prefix);
            }
            let entries = targets
                .iter()
                .map(|t| {
                    (
                        format!("hud:{}:all", Self::player_key(t)),
                        Some(action.clone()),
                    )
                })
                .collect();
            let effect = self.bh_set_many(entries);
            return Self::stored_partial_fx(
                detail,
                "no SetHud packet effect on this server yet",
                effect,
            );
        }
        if c.args.len() > 3 {
            return err("Usage: /hud <player> <hide|show|reset> [hudElement]");
        }
        let element = element.unwrap_or_else(|| "all".to_string());
        // hide/show/reset all recorded verbatim: reset is not
        // show and neither is a deleted key.
        let value = Some(action.clone());
        let entries = targets
            .iter()
            .map(|t| {
                (
                    format!("hud:{}:{}", Self::player_key(t), element),
                    value.clone(),
                )
            })
            .collect();
        self.stored_partial(
            detail,
            "no SetHud packet effect on this server yet",
            entries,
        )
    }

    fn cmd_inputpermission(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        let action = c.args.first().map(|s| s.to_lowercase());
        match action.as_deref() {
            Some("set") if c.args.len() == 4 => {
                let targets = match self.require_targets(c, c.args.get(1)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let permission = c.args[2].to_lowercase();
                if !matches!(permission.as_str(), "camera" | "movement") {
                    return err("Permission must be camera or movement");
                }
                let state = c.args[3].to_lowercase();
                if !matches!(state.as_str(), "enabled" | "disabled") {
                    return err("State must be enabled or disabled");
                }
                let entries = targets
                    .iter()
                    .map(|t| {
                        (
                            format!(
                                "inputpermission:{}:{}",
                                Self::player_key(t),
                                permission
                            ),
                            Some(state.clone()),
                        )
                    })
                    .collect();
                self.stored_partial(
                    format!(
                        "Input permission {} set to {} for {} player(s)",
                        permission,
                        state,
                        targets.len()
                    ),
                    "no input-permission packet effect on this server yet",
                    entries,
                )
            }
            // Query form: success:true is honest here — it only
            // reports the stored value and says not applied.
            Some("query") if c.args.len() == 3 => {
                let targets = match self.require_targets(c, c.args.get(1)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let permission = c.args[2].to_lowercase();
                if !matches!(permission.as_str(), "camera" | "movement") {
                    return err("Permission must be camera or movement");
                }
                let lines = targets
                    .iter()
                    .map(|t| {
                        let key = format!(
                            "inputpermission:{}:{}",
                            Self::player_key(t),
                            permission
                        );
                        let state = self
                            .bh_get(&key)
                            .unwrap_or_else(|| "enabled (default)".into());
                        (
                            true,
                            format!(
                                "Input permission {} for {} is {} (stored value; not applied yet: no input-permission packet effect on this server yet)",
                                permission, t.name, state
                            ),
                        )
                    })
                    .collect();
                CommandResult {
                    success: true,
                    messages: lines,
                    effects: Vec::new(),
                }
            }
            _ => err(
                "Usage: /inputpermission <set|query> <player> <camera|movement> [enabled|disabled]",
            ),
        }
    }

    fn cmd_dialogue(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        let (entries, detail) = match c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .as_deref()
        {
            Some("open") if (3..=4).contains(&c.args.len()) => {
                let npcs = match self.require_entities(c, c.args.get(1)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let players = match self.require_targets(c, c.args.get(2)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let scene = c
                    .args
                    .get(3)
                    .cloned()
                    .unwrap_or_else(|| "default".to_string());
                let mut entries = Vec::new();
                for npc in &npcs {
                    for player in &players {
                        entries.push((
                            format!(
                                "dialogue:{}:{}",
                                npc.id,
                                Self::player_key(player)
                            ),
                            Some(scene.clone()),
                        ));
                    }
                }
                let detail = format!(
                    "Dialogue scene {} opened for {} player(s)",
                    scene,
                    players.len()
                );
                (entries, detail)
            }
            Some("change") if (3..=4).contains(&c.args.len()) => {
                let npcs = match self.require_entities(c, c.args.get(1)) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let scene = c.args[2].clone();
                let entries = match c.args.get(3) {
                    Some(token) => {
                        let players =
                            match self.require_targets(c, Some(token)) {
                                Ok(t) => t,
                                Err(e) => return e,
                            };
                        let mut entries = Vec::new();
                        for npc in &npcs {
                            for player in &players {
                                entries.push((
                                    format!(
                                        "dialogue:{}:{}",
                                        npc.id,
                                        Self::player_key(player)
                                    ),
                                    Some(scene.clone()),
                                ));
                            }
                        }
                        entries
                    }
                    None => npcs
                        .iter()
                        .map(|npc| {
                            (
                                format!("dialogue-scene:{}", npc.id),
                                Some(scene.clone()),
                            )
                        })
                        .collect::<Vec<_>>(),
                };
                let detail =
                    format!("Dialogue scene changed to {}", scene);
                (entries, detail)
            }
            _ => {
                return err(
                    "Usage: /dialogue open <npc> <player> [scene] or /dialogue change <npc> <scene> [players]",
                )
            }
        };
        self.stored_partial(
            detail,
            "no NPC dialogue packet effect on this server yet",
            entries,
        )
    }

    fn cmd_event(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() != 3 || !c.args[0].eq_ignore_ascii_case("entity") {
            // Trailing junk used to be ignored while the event
            // was queued in storage (stored-not-applied).
            return err("Usage: /event entity <target> <eventName>");
        }
        let entities = match self.require_entities(c, c.args.get(1)) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let Some(event) = velors_command::args::bedrock_id(&c.args[2]) else {
            return err(format!("Invalid event name: {}", c.args[2]));
        };
        // Queue semantics: count how often each entity was sent
        // this event, so a future mob-AI consumer can drain it.
        let entries = entities
            .iter()
            .map(|entity| {
                let key = format!("event:{}:{}", entity.id, event);
                let count = self
                    .bh_get(&key)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
                    + 1;
                (key, Some(count.to_string()))
            })
            .collect();
        self.stored_partial(
            format!(
                "Entity event {} queued for {} entit{}",
                event,
                entities.len(),
                if entities.len() == 1 { "y" } else { "ies" }
            ),
            "entity events are not wired into mob AI yet",
            entries,
        )
    }

    fn cmd_playanimation(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /playanimation <entity> <animation> [nextState] [blendOutTime] [stopExpression] [controller]");
        }
        let entities = match self.require_entities(c, c.args.first()) {
            Ok(t) => t,
            Err(e) => return e,
        };
        if c.args.len() > 6 {
            return err("Usage: /playanimation <entity> <animation> [nextState] [blendOutTime] [stopExpression] [controller]");
        }
        if let Some(blend) = c.args.get(3) {
            // Finite only, as in camera fade above.
            match velors_command::args::java_parse_double(blend) {
                Some(n) if n.is_finite() && n >= 0.0 => {}
                _ => {
                    return err(
                        "blendOutTime must be a finite non-negative number",
                    )
                }
            }
        }
        // Structured per argument position: a raw joined tail
        // cannot be split back when a stop expression
        // contains spaces. Omitted optionals stay empty --
        // their defaults are capture-needed, not guessed.
        let field = |index: usize| {
            c.args.get(index).cloned().unwrap_or_default()
        };
        let request = format!(
            "animation={};next_state={};blend_out={};stop={};controller={}",
            field(1),
            field(2),
            field(3),
            field(4),
            field(5)
        );
        let entries = entities
            .iter()
            .map(|entity| {
                (
                    format!("playanimation:{}", entity.id),
                    Some(request.clone()),
                )
            })
            .collect();
        self.stored_partial(
            format!(
                "Animation {} requested for {} entit{}",
                c.args[1],
                entities.len(),
                if entities.len() == 1 { "y" } else { "ies" }
            ),
            "no AnimateEntity packet effect on this server yet",
            entries,
        )
    }

    fn cmd_scriptevent(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /scriptevent <messageId> [message]");
        }
        // Bedrock requires a namespaced id (namespace:message).
        if !c.args[0].contains(':') || velors_command::args::bedrock_id(&c.args[0]).is_none() {
            return err(format!(
                "Invalid message id: {} (expected namespace:message)",
                c.args[0]
            ));
        }
        let id = c.args[0].clone();
        let message = c.args[1..].join(" ");
        let key = format!("scriptevent:{}", id);
        let count = self
            .bh_get(&key)
            .and_then(|v| {
                v.split('|').next().and_then(|n| n.parse::<u64>().ok())
            })
            .unwrap_or(0)
            + 1;
        self.stored_partial(
            format!("Script event {} queued (#{})", id, count),
            "no script engine listens for scriptevent on this server yet",
            vec![(key, Some(format!("{}|{}", count, message)))],
        )
    }

    fn cmd_ability(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() < 2 || c.args.len() > 3 {
            // Trailing junk used to be ignored while the ability
            // was stored (stored-not-applied).
            return err("Usage: /ability <player> <worldbuilder|mayfly|mute> [true|false]");
        }
        let targets = match self.require_targets(c, c.args.first()) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let ability = c.args[1].to_lowercase();
        if !matches!(ability.as_str(), "worldbuilder" | "mayfly" | "mute") {
            return err(format!("Unknown ability: {}", c.args[1]));
        }
        match c.args.get(2) {
            Some(v) => {
                let Some(value) = velors_command::args::bedrock_bool(v) else {
                    return err("Value must be true or false");
                };
                let entries = targets
                    .iter()
                    .map(|t| {
                        (
                            format!(
                                "ability:{}:{}",
                                Self::player_key(t),
                                ability
                            ),
                            Some(value.to_string()),
                        )
                    })
                    .collect();
                self.stored_partial(
                    format!(
                        "Ability {} set to {} for {} player(s)",
                        ability,
                        value,
                        targets.len()
                    ),
                    "no UpdateAbilities effect for worldbuilder/mayfly/mute yet",
                    entries,
                )
            }
            None => {
                // Query form (success:true, stored value only,
                // not applied): stored value wins; mayfly defaults
                // from gamemode (creative/spectator can fly).
                let lines = targets
                    .iter()
                    .map(|t| {
                        let key = format!(
                            "ability:{}:{}",
                            Self::player_key(t),
                            ability
                        );
                        let value = self.bh_get(&key).unwrap_or_else(|| {
                            (ability == "mayfly"
                                && matches!(t.gamemode, 1 | 3))
                            .to_string()
                        });
                        (
                            true,
                            format!(
                                "Ability {} for {} is {} (stored/default value; not applied yet: no UpdateAbilities effect yet)",
                                ability, t.name, value
                            ),
                        )
                    })
                    .collect();
                CommandResult {
                    success: true,
                    messages: lines,
                    effects: Vec::new(),
                }
            }
        }
    }

    fn cmd_changesetting(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.len() != 2
            || !c.args[0].eq_ignore_ascii_case("allow-cheats")
            || velors_command::args::bedrock_bool(&c.args[1]).is_none()
        {
            return err("Usage: /changesetting allow-cheats <true|false>");
        }
        let value = velors_command::args::bedrock_bool(&c.args[1]).expect("validated above");
        self.stored_partial(
            format!("Setting allow-cheats set to {}", value),
            "allow-cheats enforcement has no live setter yet",
            vec![(
                "setting:allow-cheats".to_string(),
                Some(value.to_string()),
            )],
        )
    }

    fn cmd_setmaxplayers(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Trailing junk used to be ignored while the requested
        // limit was stored (stored-not-applied).
        if c.args.len() != 1 {
            return err("Usage: /setmaxplayers <maxPlayers>");
        }
        let Some(n) = c
            .args
            .first()
            .and_then(|a| velors_command::args::bedrock_int(a, i32::MIN, i32::MAX))
        else {
            return err("Usage: /setmaxplayers <maxPlayers>");
        };
        // Floor owned by
        // `velors_gameplay::commands::bedrock_max_players`
        // (single owner; no local copy, and no invented upper
        // clamp: that vanilla capture is still owed). The value
        // stays stored-not-applied below.
        let n = match velors_gameplay::commands::bedrock_max_players(n) {
            Ok(n) => n,
            Err(msg) => return err(msg),
        };
        self.stored_partial(
            format!(
                "Max players set to {} (enforced limit is still {} from server.properties)",
                n, self.snap.max_players
            ),
            "no live max-players setter effect yet",
            vec![(
                "setting:max-players".to_string(),
                Some(n.to_string()),
            )],
        )
    }

}

impl Exec {
    // -- execute -------------------------------------------------------------
    //
    // Bedrock 1.19.50+ syntax: eleven subcommands (align, anchored,
    // as, at, facing, if, unless, in, positioned, rotated, run).
    // Each subcommand forks/filters a list of execution contexts
    // (executor, position, dimension, rotation, anchor) left to
    // right, so `execute as @a if score @s obj matches 1 run ...`
    // tests each player in their own context, and selectors /
    // relative coordinates in later subcommands resolve against
    // the forked context, not the original sender. Java-only
    // if biome/dimension also work (data is in the snapshot);
    // Java-only store/summon/on and if data/predicate/items/
    // loaded are honest errors, not fakes.

    fn ctx_sender(&self, e: &ExecCtx) -> EntityRef {
        let mut sender = self.sender(e.executor, Some(e.pos));
        sender.yaw = e.yaw;
        sender.pitch = e.pitch;
        sender.dimension = e.dim;
        sender
    }

    /// Entities matching `token` in context `e`. @e/@p/@n (and
    /// @r of a non-player type) only see the context dimension,
    /// like vanilla; @a/@s and bare names are dimension-blind.
    fn exec_entities(&mut self, e: &ExecCtx, token: &str) -> Vec<EntityRef> {
        let sender = self.ctx_sender(e);
        // Resolve from this context's selector origin (after
        // `as @a`, each fork measures r=/c= from its own
        // executor), not the outer command's origin or the
        // unmoved execution position in sender.position.
        let prev_sel_pos =
            std::mem::replace(&mut self.sel_pos, Some(e.sel_pos));
        let mut found = self.entities(&sender, token);
        self.sel_pos = prev_sel_pos;
        if token.starts_with('@') {
            let sel = parse_selector(token);
            let dim_limited = matches!(sel.kind.as_str(), "@e" | "@p" | "@n")
                || (sel.kind == "@r" && positive_nonplayer_type(&sel));
            if dim_limited {
                found.retain(|ent| ent.dimension == e.dim);
            }
        }
        found
    }

    fn exec_pos(
        &self,
        e: &ExecCtx,
        tokens: &[String],
        index: usize,
        integer: bool,
    ) -> Option<Vec3> {
        let sender = self.ctx_sender(e);
        self.pos_args_anchor(&sender, e.anchor_eyes, tokens, index, integer)
    }

    /// Score holders named by `token` in context `e`: a selector
    /// resolves to entity names, anything else is a fake-player
    /// holder name (vanilla `if score game_settings var ...`).
    fn exec_score_holders(&mut self, e: &ExecCtx, token: &str) -> Vec<String> {
        if token.starts_with('@') {
            self.exec_entities(e, token)
                .iter()
                .map(|ent| ent.name.clone())
                .collect()
        } else {
            vec![token.to_string()]
        }
    }

    fn cmd_execute(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err(format!(
                "Usage: /execute <{}> ... run <command>",
                velors_command::tree_execute::bedrock_subcommands()
                    .iter()
                    .filter(|w| **w != "run")
                    .copied()
                    .collect::<Vec<_>>()
                    .join("|")
            ));
        }
        let tokens: Vec<String> = c.args.to_vec();
        let mut contexts: Vec<ExecCtx> = vec![ExecCtx {
            executor: c.sender.id,
            pos: c.sender.position,
            // Inherit an outer /execute selector origin; at the
            // top level it is the sender's (execution) position.
            sel_pos: self.sel_pos.unwrap_or(c.sender.position),
            dim: c.dim,
            yaw: c.sender.yaw,
            pitch: c.sender.pitch,
            anchor_eyes: c.anchor_eyes,
        }];
        // Why the context list is empty (for the run/terminal
        // failure message); syntax is still validated to the end.
        let mut empty_reason = "Test failed".to_string();
        let mut ended_with_condition = false;
        let mut index = 0;
        while index < tokens.len() {
            let word = tokens[index].to_lowercase();
            let was_condition = matches!(word.as_str(), "if" | "unless");
            match word.as_str() {
                "run" => {
                    if index + 1 >= tokens.len() {
                        return err("Missing command after run");
                    }
                    if contexts.is_empty() {
                        return err(empty_reason);
                    }
                    let command = tokens[index + 1..].join(" ");
                    let mut success = false;
                    let mut messages = Vec::new();
                    let mut effects = Vec::new();
                    for e in contexts {
                        let result = self.run(
                            ctx,
                            &command,
                            e.executor,
                            Some(e.pos),
                            Some(e.dim),
                            Some((e.yaw, e.pitch)),
                            e.anchor_eyes,
                            Some(c.perm_op),
                            Some(e.sel_pos),
                            c.depth + 1,
                        );
                        success = success || result.success;
                        messages.extend(result.messages);
                        effects.extend(result.effects);
                    }
                    return CommandResult {
                        success,
                        messages,
                        effects,
                    };
                }
                "as" | "at" => {
                    let Some(token) = tokens.get(index + 1) else {
                        return err(format!("Usage: execute {} <targets> ...", word));
                    };
                    let token = token.clone();
                    let mut next = Vec::new();
                    for e in &contexts {
                        for ent in self.exec_entities(e, &token) {
                            next.push(if word == "as" {
                                // Executor only; execution
                                // position/rotation/dimension stay
                                // with the context. The selector
                                // origin follows the new executor,
                                // so `as @a at @e[r=6]` measures
                                // r= from each forked player.
                                ExecCtx {
                                    executor: ent.id,
                                    sel_pos: ent.position,
                                    ..*e
                                }
                            } else {
                                // Position/rotation/dimension of
                                // the entity; executor stays.
                                ExecCtx {
                                    pos: ent.position,
                                    sel_pos: ent.position,
                                    dim: ent.dimension,
                                    yaw: ent.yaw,
                                    pitch: ent.pitch,
                                    ..*e
                                }
                            });
                        }
                    }
                    if next.is_empty() && !contexts.is_empty() {
                        empty_reason = "No entity was found".into();
                    }
                    contexts = next;
                    index += 2;
                }
                "positioned" => {
                    // Second-level form literals are tree-owned
                    // (tree_execute); no local as/over compares.
                    if tokens.get(index + 1).is_some_and(|s| {
                        velors_command::tree_execute::is_positioned_as(s)
                    }) {
                        let Some(token) = tokens.get(index + 2) else {
                            return err("Usage: execute positioned as <targets> ...");
                        };
                        let token = token.clone();
                        let mut next = Vec::new();
                        for e in &contexts {
                            for ent in self.exec_entities(e, &token) {
                                next.push(ExecCtx {
                                    pos: ent.position,
                                    sel_pos: ent.position,
                                    ..*e
                                });
                            }
                        }
                        if next.is_empty() && !contexts.is_empty() {
                            empty_reason = "No entity was found".into();
                        }
                        contexts = next;
                        index += 3;
                    } else if tokens.get(index + 1).is_some_and(|s| {
                        velors_command::tree_execute::is_positioned_over(s)
                    }) {
                        let heightmap = tokens
                            .get(index + 2)
                            .map(|s| s.to_lowercase())
                            .unwrap_or_default();
                        if velors_command::tree_execute::is_heightmap(&heightmap)
                        {
                            return err(format!(
                                "execute positioned over {} is Java-only \
                                 and not supported on this Bedrock server",
                                heightmap
                            ));
                        }
                        return err(format!(
                            "Invalid heightmap: {} (one of {})",
                            heightmap,
                            velors_command::tree_execute::heightmaps().join(", ")
                        ));
                    } else {
                        // Relative/local coordinates resolve per
                        // context (positioned ~ ~1 ~ after `at @s`
                        // is above that entity, not the sender).
                        let mut next = Vec::with_capacity(contexts.len());
                        for e in &contexts {
                            match self.exec_pos(e, &tokens, index + 1, false) {
                                Some(pos) => next.push(ExecCtx { pos, sel_pos: pos, ..*e }),
                                None => {
                                    return err(
                                        "Usage: execute positioned <x> <y> <z> ...",
                                    )
                                }
                            }
                        }
                        if contexts.is_empty()
                            && self
                                .exec_pos(
                                    &ExecCtx {
                                        executor: c.sender.id,
                                        pos: c.sender.position,
                                        sel_pos: c.sender.position,
                                        dim: c.dim,
                                        yaw: c.sender.yaw,
                                        pitch: c.sender.pitch,
                                        anchor_eyes: c.anchor_eyes,
                                    },
                                    &tokens,
                                    index + 1,
                                    false,
                                )
                                .is_none()
                        {
                            return err("Usage: execute positioned <x> <y> <z> ...");
                        }
                        contexts = next;
                        index += 4;
                    }
                }
                "align" => {
                    let Some(axes) = tokens.get(index + 1) else {
                        return err("Usage: execute align <axes> ...");
                    };
                    let Some(axes) =
                        velors_command::args::bedrock_swizzle(axes)
                    else {
                        return err(format!(
                            "Invalid align axes: {} (any of x, y, z, each once)",
                            axes.to_lowercase()
                        ));
                    };
                    for e in &mut contexts {
                        if axes.contains('x') {
                            e.pos.0 = e.pos.0.floor();
                        }
                        if axes.contains('y') {
                            e.pos.1 = e.pos.1.floor();
                        }
                        if axes.contains('z') {
                            e.pos.2 = e.pos.2.floor();
                        }
                        // align moves the execution position, so
                        // the selector origin moves with it.
                        e.sel_pos = e.pos;
                    }
                    index += 2;
                }
                "anchored" => {
                    match tokens
                        .get(index + 1)
                        .and_then(|s| velors_command::args::bedrock_anchor(s))
                    {
                        Some(eyes) => {
                            for e in &mut contexts {
                                e.anchor_eyes = eyes;
                            }
                        }
                        None => {
                            return err("Usage: execute anchored <eyes|feet> ...")
                        }
                    }
                    index += 2;
                }
                "rotated" => {
                    if tokens.get(index + 1).is_some_and(|s| {
                        velors_command::tree_execute::is_rotated_as(s)
                    }) {
                        let Some(token) = tokens.get(index + 2) else {
                            return err("Usage: execute rotated as <targets> ...");
                        };
                        let token = token.clone();
                        let mut next = Vec::new();
                        for e in &contexts {
                            for ent in self.exec_entities(e, &token) {
                                next.push(ExecCtx {
                                    yaw: ent.yaw,
                                    pitch: ent.pitch,
                                    ..*e
                                });
                            }
                        }
                        if next.is_empty() && !contexts.is_empty() {
                            empty_reason = "No entity was found".into();
                        }
                        contexts = next;
                        index += 3;
                    } else {
                        let (Some(yaw_token), Some(pitch_token)) =
                            (tokens.get(index + 1), tokens.get(index + 2))
                        else {
                            return err("Usage: execute rotated <yaw> <pitch> ...");
                        };
                        let (yaw_token, pitch_token) =
                            (yaw_token.clone(), pitch_token.clone());
                        // ~ is relative to the context rotation;
                        // parsing/resolution is upstream
                        // `velors_command::args::bedrock_angle`
                        // (ArgType::Angle), no local copy.
                        let parse_rot = velors_command::args::bedrock_angle;
                        for e in &mut contexts {
                            let (Some(yaw), Some(pitch)) = (
                                parse_rot(&yaw_token, e.yaw),
                                parse_rot(&pitch_token, e.pitch),
                            ) else {
                                return err(
                                    "Usage: execute rotated <yaw> <pitch> ...",
                                );
                            };
                            e.yaw = yaw;
                            e.pitch = pitch.clamp(-90.0, 90.0);
                        }
                        if contexts.is_empty()
                            && (parse_rot(&yaw_token, 0.0).is_none()
                                || parse_rot(&pitch_token, 0.0).is_none())
                        {
                            return err("Usage: execute rotated <yaw> <pitch> ...");
                        }
                        index += 3;
                    }
                }
                "facing" => {
                    if tokens.get(index + 1).is_some_and(|s| {
                        velors_command::tree_execute::is_facing_entity(s)
                    }) {
                        let (Some(token), Some(anchor)) =
                            (tokens.get(index + 2), tokens.get(index + 3))
                        else {
                            return err(
                                "Usage: execute facing entity <targets> <eyes|feet> ...",
                            );
                        };
                        let (token, anchor) = (token.clone(), anchor.clone());
                        let Some(anchor_eyes) =
                            velors_command::args::bedrock_anchor(&anchor)
                        else {
                            return err(
                                "Usage: execute facing entity <targets> <eyes|feet> ...",
                            );
                        };
                        let mut next = Vec::new();
                        for e in &contexts {
                            for ent in self.exec_entities(e, &token) {
                                let mut target = ent.position;
                                if anchor_eyes {
                                    target.1 += eye_height(&ent);
                                }
                                let mut origin = e.pos;
                                if e.anchor_eyes {
                                    origin.1 += eye_height(&self.ctx_sender(e));
                                }
                                let (yaw, pitch) =
                                    facing_rotation(origin, target);
                                next.push(ExecCtx {
                                    yaw,
                                    pitch,
                                    ..*e
                                });
                            }
                        }
                        if next.is_empty() && !contexts.is_empty() {
                            empty_reason = "No entity was found".into();
                        }
                        contexts = next;
                        index += 4;
                    } else {
                        let mut next = Vec::with_capacity(contexts.len());
                        for e in &contexts {
                            match self.exec_pos(e, &tokens, index + 1, false) {
                                Some(target) => {
                                    let mut origin = e.pos;
                                if e.anchor_eyes {
                                    origin.1 += eye_height(&self.ctx_sender(e));
                                }
                                let (yaw, pitch) =
                                    facing_rotation(origin, target);
                                    next.push(ExecCtx {
                                        yaw,
                                        pitch,
                                        ..*e
                                    });
                                }
                                None => {
                                    return err(
                                        "Usage: execute facing <x> <y> <z> ...",
                                    )
                                }
                            }
                        }
                        contexts = next;
                        index += 4;
                    }
                }
                "in" => {
                    let Some(token) = tokens.get(index + 1) else {
                        return err("Usage: execute in <dimension> ...");
                    };
                    let Some(dim) = parse_bedrock_dimension(token) else {
                        return err(format!("Unknown dimension: {}", token));
                    };
                    for e in &mut contexts {
                        // Overworld <-> nether coordinate scale,
                        // like vanilla (x/z only).
                        let scale = match (e.dim, dim) {
                            (0, 1) => 0.125,
                            (1, 0) => 8.0,
                            _ => 1.0,
                        };
                        e.pos.0 *= scale;
                        e.pos.2 *= scale;
                        e.sel_pos.0 *= scale;
                        e.sel_pos.2 *= scale;
                        e.dim = dim;
                    }
                    index += 2;
                }
                "if" | "unless" => {
                    let negate = word == "unless";
                    let Some(check_token) = tokens.get(index + 1) else {
                        return err(format!(
                            "Usage: execute {} <{}> ...",
                            word,
                            velors_command::tree_execute::bedrock_conditions()
                                .join("|")
                        ));
                    };
                    let check = check_token.to_lowercase();
                    // Evaluate the condition once per context and
                    // keep only the contexts that pass: a failed
                    // branch drops out, it does not abort the
                    // whole command for the other branches.
                    let mut keep: Vec<bool> = vec![false; contexts.len()];
                    let consumed = match check.as_str() {
                        "entity" => {
                            let Some(token) = tokens.get(index + 2) else {
                                return err(format!(
                                    "Usage: execute {} entity <targets> ...",
                                    word
                                ));
                            };
                            let token = token.clone();
                            for (i, e) in contexts.iter().enumerate() {
                                keep[i] = !self.exec_entities(e, &token).is_empty();
                            }
                            3
                        }
                        "block" => {
                            if index + 5 >= tokens.len() {
                                return err(format!(
                                    "Usage: execute {} block <x> <y> <z> <block> \
                                     [states] ...",
                                    word
                                ));
                            }
                            let (name, mut states) =
                                match parse_block_arg(&tokens[index + 5]) {
                                    Ok(v) => v,
                                    Err(e) => return err(e),
                                };
                            let mut consumed = 6;
                            // Bedrock block-states token, or a
                            // legacy data value (-1 = any; other
                            // values have no state mapping here).
                            if let Some(extra) = tokens.get(index + 6) {
                                if extra.starts_with('[') {
                                    match parse_block_states_arg(
                                        extra, &name, &states,
                                    ) {
                                        Ok(extra_states) => {
                                            states.extend(extra_states)
                                        }
                                        Err(e) => return err(e),
                                    }
                                    consumed = 7;
                                } else if let Some(data) = velors_core::text::parse_java_long(extra) {
                                    if data != -1 {
                                        return err(
                                            "Legacy block data values are not \
                                             supported; use block states, e.g. \
                                             [\"open_bit\"=true]",
                                        );
                                    }
                                    consumed = 7;
                                }
                            }
                            for (i, e) in contexts.iter().enumerate() {
                                let Some(pos) =
                                    self.exec_pos(e, &tokens, index + 2, true)
                                else {
                                    return err(format!(
                                        "Usage: execute {} block <x> <y> <z> \
                                         <block> [states] ...",
                                        word
                                    ));
                                };
                                let pos =
                                    (pos.0 as i32, pos.1 as i32, pos.2 as i32);
                                keep[i] = block_matches(
                                    ctx, pos, e.dim, &name, &states,
                                );
                            }
                            consumed
                        }
                        "blocks" => {
                            if index + 11 >= tokens.len() {
                                return err(format!(
                                    "Usage: execute {} blocks <begin> <end> \
                                     <destination> <{}> ...",
                                    word,
                                    velors_command::tree_execute::blocks_modes()
                                        .join("|")
                                ));
                            }
                            let mode = &tokens[index + 11];
                            // Scan-mode word set and the masked
                            // semantics are tree-owned
                            // (tree_execute); no local all/masked
                            // list or literal compare, and the raw
                            // token is classified ASCII-case-
                            // insensitively there.
                            if !velors_command::tree_execute::is_blocks_mode(
                                mode,
                            ) {
                                return err(format!(
                                    "Unknown blocks scan mode: {} ({})",
                                    mode,
                                    velors_command::tree_execute::blocks_modes()
                                        .join("|")
                                ));
                            }
                            for (i, e) in contexts.iter().enumerate() {
                                let (Some(begin), Some(end), Some(dest)) = (
                                    self.exec_pos(e, &tokens, index + 2, true),
                                    self.exec_pos(e, &tokens, index + 5, true),
                                    self.exec_pos(e, &tokens, index + 8, true),
                                ) else {
                                    return err(format!(
                                        "Usage: execute {} blocks <begin> <end> \
                                         <destination> <{}> ...",
                                        word,
                                        velors_command::tree_execute::blocks_modes()
                                            .join("|")
                                    ));
                                };
                                let begin =
                                    (begin.0 as i32, begin.1 as i32, begin.2 as i32);
                                let end =
                                    (end.0 as i32, end.1 as i32, end.2 as i32);
                                let dest =
                                    (dest.0 as i32, dest.1 as i32, dest.2 as i32);
                                let volume = region_volume(begin, end);
                                if volume > 32768 {
                                    return err(format!(
                                        "Too many blocks in the specified area \
                                         ({} > 32768)",
                                        volume
                                    ));
                                }
                                // Destination is the corner that
                                // corresponds to <begin>. The
                                // shifted region must fit i32
                                // (see shifted_region_bounds):
                                // dest-begin and x+offset both
                                // overflowed i32 at the world
                                // edge, wrapping the comparison
                                // to the opposite side.
                                let lo = (
                                    begin.0.min(end.0),
                                    begin.1.min(end.1),
                                    begin.2.min(end.2),
                                );
                                let hi = (
                                    begin.0.max(end.0),
                                    begin.1.max(end.1),
                                    begin.2.max(end.2),
                                );
                                if shifted_region_bounds(
                                    dest, begin, lo, hi,
                                )
                                .is_none()
                                {
                                    return err(
                                        "Destination region is out of range (shifted blocks would overflow the world coordinate range)",
                                    );
                                }
                                let offset = (
                                    i64::from(dest.0) - i64::from(begin.0),
                                    i64::from(dest.1) - i64::from(begin.1),
                                    i64::from(dest.2) - i64::from(begin.2),
                                );
                                let mut matches = true;
                                'scan: for x in begin.0.min(end.0)..=begin.0.max(end.0)
                                {
                                    for y in begin.1.min(end.1)..=begin.1.max(end.1) {
                                        for z in
                                            begin.2.min(end.2)..=begin.2.max(end.2)
                                        {
                                            let src = (x, y, z);
                                            // Fits i32: the shifted
                                            // bounds were checked
                                            // above.
                                            let dst = (
                                                (i64::from(x) + offset.0)
                                                    as i32,
                                                (i64::from(y) + offset.1)
                                                    as i32,
                                                (i64::from(z) + offset.2)
                                                    as i32,
                                            );
                                            if velors_command::tree_execute::is_blocks_masked(
                                                mode,
                                            )
                                                && matches!(
                                                    ctx.block_name(src, e.dim).as_str(),
                                                    "minecraft:air"
                                                        | "minecraft:cave_air"
                                                        | "minecraft:void_air"
                                                )
                                            {
                                                continue;
                                            }
                                            if ctx.block_runtime(src, e.dim)
                                                != ctx.block_runtime(dst, e.dim)
                                            {
                                                matches = false;
                                                break 'scan;
                                            }
                                        }
                                    }
                                }
                                keep[i] = matches;
                            }
                            12
                        }
                        "score" => {
                            if index + 5 >= tokens.len() {
                                return err(format!(
                                    "Usage: execute {} score <target> <objective> \
                                     <matches <range>|<operator> <source> \
                                     <objective>> ...",
                                    word
                                ));
                            }
                            let target_token = tokens[index + 2].clone();
                            let objective = tokens[index + 3].clone();
                            let operator = tokens[index + 4].clone();
                            if !self
                                .snap
                                .objectives
                                .iter()
                                .any(|o| o.name == objective)
                            {
                                return err(format!(
                                    "Unknown objective: {}",
                                    objective
                                ));
                            }
                            // A holder with no score entry fails
                            // every test (vanilla), it is not 0.
                            let value_of = |snap: &ContextSnapshot,
                                            objective: &str,
                                            holder: &str|
                             -> Option<i32> {
                                snap.scores
                                    .iter()
                                    .find(|(o, h, _)| {
                                        o == objective && h == holder
                                    })
                                    .map(|(_, _, s)| *s)
                            };
                            // Range-form word is tree-owned
                            // (tree_execute), case-folding like
                            // the other execute words; no local
                            // `matches` literal.
                            if velors_command::tree_execute::is_score_matches(
                                &operator,
                            ) {
                                let Some(range) =
                                    velors_command::args::bedrock_int_range(&tokens[index + 5])
                                else {
                                    return err(format!(
                                        "Invalid range: {}",
                                        tokens[index + 5]
                                    ));
                                };
                                for (i, e) in contexts.iter().enumerate() {
                                    let holders =
                                        self.exec_score_holders(e, &target_token);
                                    keep[i] = !holders.is_empty()
                                        && holders.iter().all(|h| {
                                            value_of(&self.snap, &objective, h)
                                                .is_some_and(|v| {
                                                    int_range_contains(range, v)
                                                })
                                        });
                                }
                                6
                            } else if velors_command::tree_execute::is_score_comparison(
                                &operator,
                            ) {
                                // A tree comparison the tree owner
                                // has no semantics for yet is an
                                // honest unknown-operator error,
                                // never a guessed comparison.
                                if velors_command::tree_execute::score_comparison_holds(
                                    &operator, 0, 0,
                                )
                                .is_none()
                                {
                                    return err(format!(
                                        "Unknown operator: {} ({})",
                                        operator,
                                        velors_command::tree_execute::score_operators()
                                            .join(", ")
                                    ));
                                }
                                // Vanilla form compares against
                                // another score; a lone integer
                                // (nothing, or a subcommand, after
                                // it) keeps the old extension.
                                let after = tokens.get(index + 6);
                                let legacy_int =
                                    velors_command::args::bedrock_int(&tokens[index + 5], i32::MIN, i32::MAX)
                                    .filter(|_| {
                                        after.is_none_or(|t| {
                                            velors_command::tree_execute::is_bedrock_subcommand(t)
                                        })
                                    });
                                let (source_token, source_objective, consumed) =
                                    match legacy_int {
                                        Some(_) => (None, None, 6),
                                        None => {
                                            let Some(source_objective) =
                                                tokens.get(index + 6)
                                            else {
                                                return err(format!(
                                                    "Usage: execute {} score \
                                                     <target> <objective> {} \
                                                     <source> <objective> ...",
                                                    word, operator
                                                ));
                                            };
                                            if !self.snap.objectives.iter().any(
                                                |o| o.name == *source_objective,
                                            ) {
                                                return err(format!(
                                                    "Unknown objective: {}",
                                                    source_objective
                                                ));
                                            }
                                            (
                                                Some(tokens[index + 5].clone()),
                                                Some(source_objective.clone()),
                                                7,
                                            )
                                        }
                                    };
                                for (i, e) in contexts.iter().enumerate() {
                                    let holders =
                                        self.exec_score_holders(e, &target_token);
                                    let sources: Vec<Option<i32>> =
                                        match (&source_token, &source_objective) {
                                            (Some(token), Some(objective)) => self
                                                .exec_score_holders(e, token)
                                                .iter()
                                                .map(|h| {
                                                    value_of(
                                                        &self.snap, objective, h,
                                                    )
                                                })
                                                .collect(),
                                            _ => vec![legacy_int],
                                        };
                                    keep[i] = !holders.is_empty()
                                        && !sources.is_empty()
                                        && holders.iter().all(|h| {
                                            let Some(current) = value_of(
                                                &self.snap, &objective, h,
                                            ) else {
                                                return false;
                                            };
                                            sources.iter().all(|source| {
                                                let Some(source) = source else {
                                                    return false;
                                                };
                                                // Operator semantics are
                                                // tree-owned; no local
                                                // match/catch-all `>=`.
                                                velors_command::tree_execute::score_comparison_holds(
                                                    &operator, current, *source,
                                                )
                                                .unwrap_or(false)
                                            })
                                        });
                                }
                                consumed
                            } else {
                                return err(format!(
                                    "Unknown operator: {} ({})",
                                    operator,
                                    velors_command::tree_execute::score_operators()
                                        .join(", ")
                                ));
                            }
                        }
                        // Java-only conditions the snapshot can
                        // answer honestly.
                        "dimension" => {
                            let Some(token) = tokens.get(index + 2) else {
                                return err(format!(
                                    "Usage: execute {} dimension <dimension> ...",
                                    word
                                ));
                            };
                            let Some(dim) = parse_bedrock_dimension(token) else {
                                return err(format!(
                                    "Unknown dimension: {}",
                                    token
                                ));
                            };
                            for (i, e) in contexts.iter().enumerate() {
                                keep[i] = e.dim == dim;
                            }
                            3
                        }
                        "biome" => {
                            if index + 5 >= tokens.len() {
                                return err(format!(
                                    "Usage: execute {} biome <x> <y> <z> <biome> ...",
                                    word
                                ));
                            }
                            // Same shared resolver as
                            // /fillbiome + /locate biome:
                            // alias and definition spellings
                            // are one biome by id (131
                            // windswept_gravelly_hills != 20
                            // extreme_hills_edge, redwood_taiga
                            // = 32 mega_taiga, hell 8 !=
                            // soulsand_valley 178); an unknown
                            // spelling errors instead of
                            // silently failing `if` / passing
                            // `unless`.
                            let Some((want_id, _)) =
                                resolve_biome_name(&tokens[index + 5])
                            else {
                                return err(format!(
                                    "Unknown biome: {}",
                                    tokens[index + 5]
                                ));
                            };
                            for (i, e) in contexts.iter().enumerate() {
                                let Some(pos) =
                                    self.exec_pos(e, &tokens, index + 2, true)
                                else {
                                    return err(format!(
                                        "Usage: execute {} biome <x> <y> <z> \
                                         <biome> ...",
                                        word
                                    ));
                                };
                                keep[i] = ctx
                                    .biome_at(pos.0 as i32, pos.2 as i32, e.dim)
                                    .is_some_and(|biome| {
                                        resolve_biome_name(&biome)
                                            .map(|(id, _)| id)
                                            == Some(want_id)
                                    });
                            }
                            6
                        }
                        "predicate" => {
                            // Inline (SNBT) predicate: decoded by
                            // the velors-command codec owner
                            // (`codec::inline_value`, registry
                            // `minecraft:predicate`) before the run
                            // command can emit any effect. The
                            // predicate may contain spaces, so it
                            // is everything up to the `run` token.
                            // A valid predicate is not evaluated
                            // yet (no loot context on this Bedrock
                            // path), so it gets that honest error
                            // instead of the generic Java-only one.
                            let end = tokens[index + 2..]
                                .iter()
                                .position(|t| t.eq_ignore_ascii_case("run"))
                                .map(|off| index + 2 + off)
                                .unwrap_or(tokens.len());
                            if end == index + 2 {
                                return err(format!(
                                    "Usage: execute {} predicate <predicate> ...",
                                    word
                                ));
                            }
                            let text = tokens[index + 2..end].join(" ");
                            return match velors_command::codec::inline_value(
                                &text,
                                "minecraft:predicate",
                                &velors_command::Registries::default(),
                            ) {
                                Ok(_) => err(format!(
                                    "execute {} predicate decoded, but \
                                     predicate evaluation is not supported \
                                     on this Bedrock server yet",
                                    word
                                )),
                                Err(m) => {
                                    err(format!("Invalid predicate: {m}"))
                                }
                            };
                        }
                        _ => {
                            // Tree-owned classification: Java-tree
                            // conditions (data/function/items/loaded/
                            // predicate/slots/stopwatch) get the
                            // honest Java-only error; words outside
                            // the tree are unsupported.
                            let supported =
                                velors_command::tree_execute::bedrock_conditions()
                                    .join(", ");
                            if velors_command::tree_execute::classify_condition(
                                &check,
                            ) == velors_command::tree_execute::ExecuteWord::JavaOnly
                            {
                                return err(format!(
                                    "execute {} {} is Java-only and not \
                                     supported on this Bedrock server \
                                     (supported: {})",
                                    word, check, supported
                                ));
                            }
                            return err(format!(
                                "Unsupported execute condition: {} \
                                 (supported: {})",
                                check, supported
                            ));
                        }
                    };
                    let before = contexts.len();
                    let mut kept = Vec::new();
                    for (e, passed) in contexts.into_iter().zip(keep) {
                        if passed != negate {
                            kept.push(e);
                        }
                    }
                    contexts = kept;
                    if contexts.is_empty() && before > 0 {
                        empty_reason = "Test failed".into();
                    }
                    index += consumed;
                }
                _ => {
                    if word == "on" {
                        let relation = tokens
                            .get(index + 1)
                            .map(|s| s.to_lowercase())
                            .unwrap_or_default();
                        if !velors_command::tree_execute::is_relation(&relation)
                        {
                            return err(format!(
                                "Invalid execute on relation: {} (one of {})",
                                relation,
                                velors_command::tree_execute::relations().join(", ")
                            ));
                        }
                    }
                    if velors_command::tree_execute::classify_subcommand(&word)
                        == velors_command::tree_execute::ExecuteWord::JavaOnly
                    {
                        return err(format!(
                            "execute {} is Java-only and not supported on \
                             this Bedrock server",
                            word
                        ));
                    }
                    return err(format!(
                        "Unsupported execute subcommand: {} (supported: {})",
                        word,
                        velors_command::tree_execute::bedrock_subcommands()
                            .join(", ")
                    ));
                }
            }
            ended_with_condition = was_condition;
            // Forking safety: as/at chains multiply contexts.
            if contexts.len() > 4096 {
                return err("Too many execute contexts (> 4096)");
            }
        }
        // A chain may end with a condition (vanilla): it reports
        // the test result instead of running a command.
        if ended_with_condition {
            if contexts.is_empty() {
                err(empty_reason)
            } else {
                ok("Test passed")
            }
        } else {
            err("Missing 'run <command>' at the end")
        }
    }

    fn cmd_data(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Arity/action/target-kind shape guaranteed by the
        // tree_data gate in dispatch.
        let action = c.args[0].to_lowercase();
        let kind = c.args[1].to_lowercase();
        match kind.as_str() {
            "storage" => {
                let storage_id = c.args[2].clone();
                let store: Vec<(String, String)> = self
                    .snap
                    .storage_data
                    .iter()
                    .find(|(id, _)| *id == storage_id)
                    .map(|(_, pairs)| pairs.clone())
                    .unwrap_or_default();
                let shown = |pairs: &[(String, String)]| {
                    format!(
                        "{{{}}}",
                        pairs
                            .iter()
                            .map(|(k, v)| format!("'{}': '{}'", k, v))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                match action.as_str() {
                    "get" => {
                        if c.args.len() > 3 {
                            let value = store
                                .iter()
                                .find(|(k, _)| *k == c.args[3])
                                .map(|(_, v)| v.clone());
                            ok(format!(
                                "{} {}: {}",
                                storage_id,
                                c.args[3],
                                value.as_deref().unwrap_or("None")
                            ))
                        } else {
                            ok(format!(
                                "{} has the following data: {}",
                                storage_id,
                                shown(&store)
                            ))
                        }
                    }
                    "merge" | "modify" => {
                        // SNBT is parsed by its single owner
                        // (`velors_command::snbt`); the former
                        // local split-on-','/':' scan mangled quoted
                        // commas/colons and accepted malformed NBT,
                        // and the modify shape fell through to
                        // storing the literal "x set value {...}"
                        // text as the pair value. String values
                        // store bare (the pair model is strings);
                        // other tags store their SNBT text.
                        let pairs: Vec<(String, String)> =
                            if action == "modify" {
                                // Gate shape (tree_data):
                                // <path> <op> value <tag>; the
                                // from/string/compute sources and
                                // append/prepend/insert/merge ops
                                // have no pair-model wiring yet, so
                                // they error instead of storing junk.
                                let op = c
                                    .args
                                    .get(4)
                                    .map(|v| v.to_lowercase());
                                let source = c
                                    .args
                                    .get(5)
                                    .map(|v| v.to_lowercase());
                                if op.as_deref() != Some("set")
                                    || source.as_deref() != Some("value")
                                {
                                    return err(
                                        "Only '/data modify storage <id> <path> set value <nbt>' is supported yet",
                                    );
                                }
                                let raw = c.args[6..].join(" ");
                                let tag = match velors_command::snbt::parse_fully(
                                    raw.trim(),
                                ) {
                                    Ok(tag) => tag,
                                    Err(_) => {
                                        return err(format!(
                                            "Invalid NBT: {}",
                                            raw.trim()
                                        ))
                                    }
                                };
                                vec![(
                                    c.args[3].clone(),
                                    tag.as_string().unwrap_or_else(|| {
                                        velors_world::snbt_text::to_snbt(&tag)
                                    }),
                                )]
                            } else {
                                let raw = c.args[3..].join(" ");
                                let compound =
                                    match velors_command::snbt::parse_compound_fully(
                                        raw.trim(),
                                    ) {
                                        Ok(compound) => compound,
                                        _ => {
                                            return err(format!(
                                                "Invalid NBT: {}",
                                                raw.trim()
                                            ))
                                        }
                                    };
                                compound
                                    .iter()
                                    .map(|(key, value)| {
                                        (
                                            key.to_string_lossy(),
                                            value.as_string().unwrap_or_else(
                                                || {
                                                    velors_world::snbt_text::to_snbt(
                                                        value,
                                                    )
                                                },
                                            ),
                                        )
                                    })
                                    .collect()
                            };
                        if pairs.is_empty() {
                            return err("Nothing to merge (use {key:value})");
                        }
                        let mut new_store = store.clone();
                        for (k, v) in &pairs {
                            if let Some(entry) = new_store.iter_mut().find(|(ek, _)| ek == k)
                            {
                                entry.1 = v.clone();
                            } else {
                                new_store.push((k.clone(), v.clone()));
                            }
                        }
                        ok_fx(
                            format!(
                                "Modified data of {}: {}",
                                storage_id,
                                shown(&new_store)
                            ),
                            vec![Effect::DataStorage {
                                storage_id,
                                pairs,
                                remove: None,
                            }],
                        )
                    }
                    "remove" => {
                        if !store.iter().any(|(k, _)| *k == c.args[3]) {
                            return err(format!("No such path: {}", c.args[3]));
                        }
                        ok_fx(
                            format!("Removed {} from {}", c.args[3], storage_id),
                            vec![Effect::DataStorage {
                                storage_id,
                                pairs: Vec::new(),
                                remove: Some(c.args[3].clone()),
                            }],
                        )
                    }
                    _ => err(format!("Unknown data action: {}", action)),
                }
            }
            "entity" => {
                let entities = self.entities(c.sender, &c.args[2]);
                if entities.is_empty() {
                    return err("No entity was found");
                }
                let target = &entities[0];
                let mut data: Vec<(String, String)> = vec![
                    ("id".into(), target.kind.clone()),
                    (
                        "Pos".into(),
                        format!(
                            "[{:.2}, {:.2}, {:.2}]",
                            target.position.0, target.position.1, target.position.2
                        ),
                    ),
                    (
                        "Health".into(),
                        velors_core::java_number::float_to_string(target.health),
                    ),
                    (
                        "CustomName".into(),
                        target
                            .custom_name
                            .clone()
                            .unwrap_or_else(|| "None".into()),
                    ),
                    ("Tags".into(), format!("{:?}", target.tags)),
                ];
                if target.is_player {
                    let (level, _) = packets::xp_level_and_progress(target.xp_total);
                    data.push(("XpLevel".into(), level.to_string()));
                    data.push(("XpTotal".into(), target.xp_total.to_string()));
                    data.push(("foodLevel".into(), (target.hunger as i32).to_string()));
                    data.push(("playerGameType".into(), target.gamemode.to_string()));
                }
                match action.as_str() {
                    "get" => {
                        if c.args.len() > 3 {
                            let path = &c.args[3];
                            match data.iter().find(|(k, _)| k == path) {
                                Some((_, v)) => ok(format!("{}: {}", path, v)),
                                None => err(format!(
                                    "No such path: {} (available: {})",
                                    path,
                                    data.iter()
                                        .map(|(k, _)| k.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )),
                            }
                        } else {
                            ok(format!(
                                "Entity has the following data: {{{}}}",
                                data.iter()
                                    .map(|(k, v)| format!("'{}': {}", k, v))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ))
                        }
                    }
                    "merge" | "modify" => {
                        // SNBT via its single owner
                        // (`velors_command::snbt`); the former
                        // contains/split scans matched field names
                        // inside string values and truncated quoted
                        // names at the first comma, and the modify
                        // shape was fed to the compound parser as
                        // "CustomName set value ..." text.
                        let entries: Vec<(String, velors_core::nbt::Tag)> =
                            if action == "modify" {
                                let op = c
                                    .args
                                    .get(4)
                                    .map(|v| v.to_lowercase());
                                let source = c
                                    .args
                                    .get(5)
                                    .map(|v| v.to_lowercase());
                                if op.as_deref() != Some("set")
                                    || source.as_deref() != Some("value")
                                {
                                    return err(
                                        "Only '/data modify entity <target> <path> set value <nbt>' is supported yet",
                                    );
                                }
                                let raw = c.args[6..].join(" ");
                                let tag = match velors_command::snbt::parse_fully(
                                    raw.trim(),
                                ) {
                                    Ok(tag) => tag,
                                    Err(_) => {
                                        return err(format!(
                                            "Invalid NBT: {}",
                                            raw.trim()
                                        ))
                                    }
                                };
                                vec![(c.args[3].clone(), tag)]
                            } else {
                                let raw = c.args[3..].join(" ");
                                let compound =
                                    match velors_command::snbt::parse_compound_fully(
                                        raw.trim(),
                                    ) {
                                        Ok(compound) => compound,
                                        _ => {
                                            return err(format!(
                                                "Invalid NBT: {}",
                                                raw.trim()
                                            ))
                                        }
                                    };
                                compound
                                    .into_iter()
                                    .map(|(key, value)| {
                                        (key.to_string_lossy(), value)
                                    })
                                    .collect()
                            };
                        let field = |name: &str| {
                            entries
                                .iter()
                                .find(|(key, _)| key == name)
                                .map(|(_, value)| value)
                        };
                        let mut changed = Vec::new();
                        let mut effects = Vec::new();
                        if let Some(name) =
                            field("CustomName").and_then(|v| v.as_string())
                        {
                            changed.push("CustomName");
                            effects.push(Effect::DataEntity {
                                target: target.id,
                                field: "CustomName".into(),
                                value: Some(name),
                            });
                        }
                        // Production audit: the server's
                        // SetHealth arm resolves players only,
                        // so Health on a mob silently no-ops.
                        // Never claim it for a non-player.
                        let mut health_not_applied = false;
                        if let Some(health) =
                            field("Health").and_then(|v| v.as_f32())
                        {
                            if target.is_player {
                                changed.push("Health");
                                effects.push(Effect::SetHealth {
                                    target: target.id,
                                    health: health.max(0.0),
                                });
                            } else {
                                health_not_applied = true;
                            }
                        }
                        if changed.is_empty() {
                            return err(if health_not_applied {
                                "Health can only be modified on players yet (mob health is not wired through SetHealth)"
                            } else {
                                "Supported entity fields: CustomName, Health"
                            });
                        }
                        if health_not_applied {
                            return CommandResult {
                                success: true,
                                messages: vec![
                                    (
                                        true,
                                        format!(
                                            "Modified entity data: {}",
                                            changed.join(", ")
                                        ),
                                    ),
                                    (
                                        false,
                                        "Warning: Health was not applied (mob health is not wired through SetHealth)"
                                            .to_string(),
                                    ),
                                ],
                                effects,
                            };
                        }
                        ok_fx(
                            format!("Modified entity data: {}", changed.join(", ")),
                            effects,
                        )
                    }
                    "remove" => {
                        if c.args.len() > 3 && c.args[3] == "CustomName" {
                            ok_fx(
                                "Removed CustomName",
                                vec![Effect::DataEntity {
                                    target: target.id,
                                    field: "CustomName".into(),
                                    value: None,
                                }],
                            )
                        } else {
                            err("Only CustomName can be removed")
                        }
                    }
                    _ => err(format!("Unknown data action: {}", action)),
                }
            }
            "block" => {
                let pos = self.pos_args_anchor(c.sender, c.anchor_eyes, c.args, 2, true);
                let pos = match pos {
                    Some(p) => (p.0 as i32, p.1 as i32, p.2 as i32),
                    None => return err("Usage: /data get block <x> <y> <z>"),
                };
                if action == "get" {
                    let name = ctx.block_name(pos, c.dim);
                    let runtime = ctx.block_runtime(pos, c.dim);
                    let states = registry()
                        .by_hash
                        .get(&runtime)
                        .and_then(|(block, idx)| {
                            registry().blocks.get(block).map(|def| {
                                def.state_keys
                                    .iter()
                                    .zip(def.states[*idx].iter())
                                    .map(|(k, v)| {
                                        format!(
                                            "'{}': {}",
                                            k,
                                            match v {
                                                StateValue::Int(i) => i.to_string(),
                                                StateValue::Str(s) =>
                                                    format!("'{}'", s),
                                            }
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                        })
                        .unwrap_or_default();
                    ok(format!(
                        "Block at {}, {}, {}: {} {{{}}}",
                        pos.0, pos.1, pos.2, name, states
                    ))
                } else {
                    err("Block entity data editing is not supported (no block entities)")
                }
            }
            _ => err("Usage: /data <action> <entity|block|storage> ..."),
        }
    }

    // -- advancement / recipe / datapack / schedule ------------------------------

    fn cmd_advancement(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        // Shape owned by the vanilla gate in dispatch.
        let action = c.args[0].to_lowercase();
        let targets = self.targets(c.sender, Some(&c.args[1]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let name = c
            .args
            .get(2)
            .cloned()
            .unwrap_or_else(|| "everything".into());
        match action.as_str() {
            "test" if name == "everything" => err(
                "Testing every advancement is not supported yet: no advancement catalog exists (test by name instead)",
            ),
            "test" => CommandResult {
                success: true,
                messages: targets
                    .iter()
                    .map(|t| {
                        (
                            true,
                            format!(
                                "{} {} advancement {}",
                                t.name,
                                if t.advancements.contains(&name) {
                                    "has"
                                } else {
                                    "does not have"
                                },
                                name
                            ),
                        )
                    })
                    .collect(),
                effects: Vec::new(),
            },
            "grant" => {
                // Production audit: the server arm inserts the
                // name verbatim, so grant-everything stored a
                // literal "everything" advancement (and
                // revoke-everything removed only that literal
                // while claiming all). There is no advancement
                // catalog here to expand a grant, so it fails
                // honestly; revoke below expands for real.
                if name == "everything" {
                    return err(
                        "Granting every advancement is not supported yet: no advancement catalog exists to expand it (grant by name instead)",
                    );
                }
                // Only targets that actually gain it count;
                // granting what everyone already has is a
                // no-change success lie.
                let gaining: Vec<&EntityRef> = targets
                    .iter()
                    .filter(|t| !t.advancements.contains(&name))
                    .collect();
                if gaining.is_empty() {
                    return err(format!(
                        "Every target already has advancement {}",
                        name
                    ));
                }
                let gained = gaining.len();
                ok_fx(
                    format!(
                        "Granted advancement {} to {} player(s) (stored; no criteria \
                         engine or UI)",
                        name, gained
                    ),
                    vec![Effect::Advancement {
                        targets: gaining.iter().map(|t| t.id).collect(),
                        action,
                        name,
                    }],
                )
            }
            "revoke" => {
                if name == "everything" {
                    // Expand to one real revoke effect per
                    // stored (player, advancement) pair -- the
                    // existing Effect channel applies each.
                    let mut effects = Vec::new();
                    for target in &targets {
                        for stored in &target.advancements {
                            effects.push(Effect::Advancement {
                                targets: vec![target.id],
                                action: action.clone(),
                                name: stored.clone(),
                            });
                        }
                    }
                    let removed = effects.len();
                    if removed == 0 {
                        return err("No target has any advancement to revoke");
                    }
                    return ok_fx(
                        format!("Revoked {} advancement(s)", removed),
                        effects,
                    );
                }
                let removed: usize = targets
                    .iter()
                    .filter(|t| t.advancements.contains(&name))
                    .count();
                if removed == 0 {
                    return err(format!(
                        "No target has advancement {}",
                        name
                    ));
                }
                ok_fx(
                    format!("Revoked {} advancement(s)", removed),
                    vec![Effect::Advancement {
                        targets: ids(&targets),
                        action,
                        name,
                    }],
                )
            }
            _ => unreachable!("vanilla gate owns advancement actions"),
        }
    }

    fn cmd_recipe(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Bedrock/Java: /recipe <give|take> <player> <recipe|*>
        // The recipe argument is required (it used to default to
        // *), must name a real recipe (unknown ids used to be
        // stored verbatim), and * expands to every known recipe
        // id (it used to store a literal "*", unlocking nothing).
        // Syntax (give|take, arity) is owned by
        // velors_command::tree_world::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        let mut targets: Vec<EntityRef> = Vec::new();
        for target in self.targets(c.sender, Some(&c.args[1])) {
            // @s under `execute as <mob>` resolves to the mob;
            // vanilla recipe targets must be players.
            if target.is_player && !targets.iter().any(|t| t.id == target.id) {
                targets.push(target);
            }
        }
        if targets.is_empty() {
            return err("No player was found");
        }
        let raw = c.args[2].trim();
        let known: Vec<String> = {
            let mut ids: Vec<String> = crate::crafting::recipes()
                .iter()
                .map(|r| r.id.clone())
                .collect();
            ids.sort();
            ids.dedup();
            ids
        };
        // Bare ids get the minecraft: namespace, like Java
        // resource locations; Bedrock's own ids are unnamespaced.
        // Qualification itself is recipe_sources::qualified (single
        // owner); only the trim/lowercase is local to this command.
        let canonical = |name: &str| -> String {
            velors_items::recipe_sources::qualified(&name.trim().to_lowercase())
        };
        let wanted: Vec<String> = if raw == "*" {
            known.clone()
        } else {
            let id = canonical(raw);
            if !known.contains(&id) {
                return err(format!("Unknown recipe: {}", raw));
            }
            vec![id]
        };
        // Per recipe id, the targets whose stored set actually
        // changes; counts and effects only cover real changes.
        let mut effects = Vec::new();
        let mut changed = 0usize;
        if action == "give" {
            for id in &wanted {
                let missing: Vec<u64> = targets
                    .iter()
                    .filter(|t| !t.recipes.contains(id))
                    .map(|t| t.id)
                    .collect();
                if !missing.is_empty() {
                    changed += missing.len();
                    effects.push(Effect::Recipe {
                        targets: missing,
                        action: action.clone(),
                        name: id.clone(),
                    });
                }
            }
            for target in &targets {
                let wanted = wanted.clone();
                self.update_player(target.id, |p| {
                    for id in wanted {
                        if !p.recipes.contains(&id) {
                            p.recipes.push(id);
                        }
                    }
                });
            }
            ok_fx(
                format!(
                    "Gave {} recipe(s) to {} player(s)",
                    changed,
                    targets.len()
                ),
                effects,
            )
        } else {
            // take *: every known id the target holds, plus any
            // legacy stored entry (a literal "*", a bare id, an
            // unknown id from before validation) so it is really
            // cleared server-side too.
            let mut removals: Vec<(String, Vec<u64>)> = Vec::new();
            for target in &targets {
                for stored in &target.recipes {
                    let hit = if raw == "*" {
                        true
                    } else {
                        stored == &wanted[0] || canonical(stored) == wanted[0]
                    };
                    if hit {
                        match removals.iter_mut().find(|(id, _)| id == stored) {
                            Some((_, ids)) => ids.push(target.id),
                            None => removals.push((stored.clone(), vec![target.id])),
                        }
                    }
                }
            }
            for (id, ids) in removals {
                changed += ids.len();
                effects.push(Effect::Recipe {
                    targets: ids,
                    action: action.clone(),
                    name: id,
                });
            }
            for target in &targets {
                let wanted = wanted.clone();
                let all = raw == "*";
                self.update_player(target.id, |p| {
                    if all {
                        p.recipes.clear();
                    } else {
                        p.recipes
                            .retain(|stored| canonical(stored) != wanted[0]);
                    }
                });
            }
            ok_fx(
                format!(
                    "Took {} recipe(s) from {} player(s)",
                    changed,
                    targets.len()
                ),
                effects,
            )
        }
    }

    fn cmd_datapack(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_misc::command_id at dispatch.
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "list".into());
        if action == "list" && c.args.len() <= 1 {
            ok("There is 1 data pack enabled: [vanilla] (built-in). \
                This server has no datapack loader")
        } else {
            err("Datapacks are not supported: this server has no datapack loader, \
                 so packs cannot be enabled or disabled")
        }
    }

    fn cmd_schedule(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_misc::command_id at dispatch.
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "clear" => {
                let before = self.snap.scheduled_functions.len();
                if !self.snap.scheduled_functions.contains(&c.args[1]) {
                    return err(format!(
                        "Function {} is not scheduled; nothing cleared",
                        c.args[1]
                    ));
                }
                self.snap
                    .scheduled_functions
                    .retain(|f| f != &c.args[1]);
                ok_fx(
                    format!(
                        "Cleared {} scheduled function(s)",
                        before - self.snap.scheduled_functions.len()
                    ),
                    vec![Effect::ScheduleClear {
                        function: c.args[1].clone(),
                    }],
                )
            }
            "function" => err(
                "Scheduling datapack functions is not supported: no datapack \
                 functions exist",
            ),
            _ => err(format!("Unknown schedule action: {}", action)),
        }
    }

    // -- profiling / tick / version / paper ---------------------------------------

    fn cmd_debug(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "report".into());
        match action.as_str() {
            // Effect::Debug is a no-op arm in server.rs: no
            // profiling session starts, so start must not
            // claim one. stop/report below are truthful
            // queries over the snapshot tick stats.
            "start" => err(
                "Debug profiling sessions are not implemented on this server (no session state); use /debug report for tick times",
            ),
            "stop" | "report" => ok(format!(
                "Debug report: TPS {:.1}, MSPT {:.2}ms, {} tick samples \
                 (tick-time profiling only; no profiling session was running)",
                self.snap.tps, self.snap.mspt, self.snap.tick_samples
            )),
            _ => unreachable!("tree_extra gate owns debug actions"),
        }
    }

    fn cmd_tick(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        // Syntax owned by tree_misc::command_id at dispatch.
        if c.args.is_empty() || c.args[0].to_lowercase() == "query" {
            return ok(format!(
                "Tick rate: {} TPS ({}), total ticks {}",
                velors_core::java_number::double_to_string(self.snap.tick_rate),
                if self.snap.tick_frozen {
                    "frozen"
                } else {
                    "running"
                },
                self.snap.total_ticks
            ));
        }
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "rate" => {
                // NaN/inf passed the parse and an out-of-range
                // rate was silently clamped to a different one.
                let rate: f64 = match velors_command::args::bedrock_double(&c.args[1], 1.0, 1000.0) {
                    Some(v) => v,
                    _ => return err("Rate must be a number between 1 and 1000"),
                };
                self.snap.tick_rate = rate;
                ok_fx(
                    format!(
                        "Tick rate set to {} TPS",
                        velors_core::java_number::double_to_string(self.snap.tick_rate)
                    ),
                    vec![Effect::Tick(TickEffect::Rate(self.snap.tick_rate))],
                )
            }
            "freeze" => {
                self.snap.tick_frozen = true;
                ok_fx(
                    "Game is frozen",
                    vec![Effect::Tick(TickEffect::Freeze(true))],
                )
            }
            "unfreeze" => {
                self.snap.tick_frozen = false;
                ok_fx(
                    "Game is running normally",
                    vec![Effect::Tick(TickEffect::Freeze(false))],
                )
            }
            "step" | "sprint" => {
                // A negative count claimed "Stepping -5 tick(s)"
                // while the effect carried 0.
                let ticks: i64 = match c.args.get(1) {
                    Some(a) => match velors_core::text::parse_java_long(a) {
                        Some(v) if v >= 0 => v,
                        _ => return err("Ticks must be a non-negative number"),
                    },
                    None => 1,
                };
                let mut verb = action.clone();
                verb[..1].make_ascii_uppercase();
                ok_fx(
                    format!("{}ing {} tick(s)", verb, ticks),
                    vec![Effect::Tick(if action == "step" {
                        TickEffect::Step(ticks)
                    } else {
                        TickEffect::Sprint(ticks)
                    })],
                )
            }
            _ => err(format!("Unknown tick action: {}", action)),
        }
    }

    fn cmd_version(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if let Some(plugin) = c.args.first() {
            // The command snapshot carries no plugin list, so
            // "not found / none loaded" would be invented.
            return err(format!(
                "Plugin {} cannot be looked up here: the plugin list is not in \
                 the command snapshot; use /plugins directly",
                plugin
            ));
        }
        CommandResult {
            success: true,
            messages: vec![
                (
                    true,
                    format!(
                        "This server is running {} (Minecraft Bedrock {}, protocol {})",
                        self.snap.software_version,
                        crate::config::MINECRAFT_VERSION,
                        crate::config::PROTOCOL_VERSION
                    ),
                ),
                (
                    true,
                    "PaperMC command set implemented in Rust; Bukkit plugins cannot run, velors plugins are listed by /plugins".into(),
                ),
                (
                    true,
                    format!(
                        "{} commands, {} player(s) online",
                        COMMAND_DEFS.len(),
                        self.snap.players.len()
                    ),
                ),
            ],
            effects: Vec::new(),
        }
    }

    fn cmd_timings(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() > 1 {
            return err("Usage: /timings [report]");
        }
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "report".into());
        match action.as_str() {
            // Effect::Timings is a no-op arm in server.rs:
            // nothing is enabled/disabled/reset, so those
            // forms fail honestly; the report form below is a
            // truthful query over snapshot stats.
            "on" | "off" | "reset" | "paste" | "merged" => err(format!(
                "Timings {} is not implemented on this server (no timings session state or paste upload); use /timings report",
                action
            )),
            "report" => ok(format!(
                "Timings report: TPS {:.1}, MSPT {:.2}ms, {} command(s) run, {} tick \
                 samples (deprecated in Paper; use /spark or /mspt)",
                self.snap.tps, self.snap.mspt, self.snap.command_count,
                self.snap.tick_samples
            )),
            _ => err(format!(
                "Unknown timings action: {} (report)",
                action
            )),
        }
    }

    fn cmd_spark(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() > 1 {
            return err("Usage: /spark [tps|healthreport|gc]");
        }
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "tps".into());
        match action.as_str() {
            "tps" | "healthreport" | "health" => ok(format!(
                "spark: TPS {:.1}, MSPT {:.2}ms, {} player(s), {} summoned, {} item \
                 entities{}",
                self.snap.tps,
                self.snap.mspt,
                self.snap.players.len(),
                self.snap.entities.len(),
                self.snap.item_entity_count,
                if self.snap.perf_report.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", self.snap.perf_report)
                }
            )),
            "gc" => ok("spark gc: collected 0 unreachable object(s) (no GC in Rust)"),
            "profiler" | "heapdump" | "heapsummary" => err(
                "spark sampling profiler/heap dump needs the JVM; use /debug or \
                 /mspt for tick timings here",
            ),
            _ => err(format!(
                "Unknown spark action: {} (supported: tps, healthreport, gc)",
                action
            )),
        }
    }

    fn cmd_paper(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err(
                "Usage: /paper <version|reload|chunkinfo|entity|dumpitem|dumpplugins|\
                 mobcaps|playermobcaps|fixlight|holderinfo|debug|heap|syncloadinfo|\
                 dumplisteners>",
            );
        }
        if c.args.len() > 1 {
            return err("Usage: /paper <action>");
        }
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "version" => self.cmd_version(ctx, &Call { args: &[], ..*c }),
            "reload" => ok_fx(
                "Reloading server.properties...",
                vec![Effect::Reload],
            ),
            // Snapshot has no plugin list; never invent a count.
            "dumpplugins" => err(
                "Plugin list is not in the command snapshot; use /plugins directly",
            ),
            "chunkinfo" => ok(format!(
                "Chunks: {} sent to players, {} force loaded, {} cached payloads",
                self.snap.loaded_chunks,
                self.snap.forceload_chunks.len(),
                self.snap.cached_chunk_payloads
            )),
            "entity" => ok(format!(
                "Entities: {} player(s), {} summoned, {} item(s), {} projectile(s)",
                self.snap.players.len(),
                self.snap.entities.len(),
                self.snap.item_entity_count,
                self.snap.projectile_count
            )),
            "dumpitem" => match c.sender.held_item() {
                Some(stack) => ok(format!(
                    "Held item dump: {} x{} meta={} stack_id={}",
                    stack.name, stack.count, stack.meta, stack.stack_id
                )),
                None => err("You are not holding an item"),
            },
            // Cap numbers live in server config/spawner state,
            // not this snapshot: report only what is known
            // instead of hard-coding vanilla caps as ours.
            "mobcaps" | "playermobcaps" => ok(format!(
                "Mob caps are not exposed in the command snapshot (not \
                 reporting invented cap numbers); {} summoned entities loaded, \
                 {} player(s) online",
                self.snap.entities.len(),
                self.snap.players.len()
            )),
            "debug" => self.cmd_debug(
                ctx,
                &Call {
                    args: &["report".to_string()],
                    ..*c
                },
            ),
            "fixlight" | "holderinfo" | "heap" | "syncloadinfo" | "dumplisteners" => {
                err(format!(
                    "/paper {} inspects JVM/Paper internals that do not exist in this \
                     Rust server",
                    action
                ))
            }
            _ => err(format!("Unknown paper action: {}", action)),
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Mock {
        snap: ContextSnapshot,
        blocks: HashMap<BlockPos, String>,
        runtimes: HashMap<BlockPos, i32>,
        /// Name `biome_at` reports everywhere.
        biome: String,
    }
    impl Mock {
        fn new() -> Self {
            let mut snap = ContextSnapshot::default();
            let mut alice = EntityRef::new_player(1, "Alice", (0.5, 64.0, 0.5));
            alice.op = true; // Alice is the operator fixture
            alice.inventory[0] = Some(ItemStack::new("minecraft:stone", 10, 0));
            let mut bob = EntityRef::new_player(2, "Bob", (10.5, 64.0, 0.5));
            bob.op = false;
            bob.gamemode = 1;
            snap.players = vec![alice, bob];
            snap.entities = vec![EntityRef::new_mob(3, "minecraft:zombie", (5.5, 64.0, 0.5))];
            snap.sender_id = 1;
            Self {
                snap,
                blocks: HashMap::new(),
                runtimes: HashMap::new(),
                biome: "plains".into(),
            }
        }
        fn run(&mut self, line: &str) -> CommandResult {
            execute_command(self, line)
        }
    }
    impl World for Mock {
        fn block_name(&mut self, pos: BlockPos, _dim: i32) -> String {
            self.blocks
                .get(&pos)
                .cloned()
                .unwrap_or_else(|| "minecraft:air".into())
        }
        fn block_runtime(&mut self, pos: BlockPos, _dim: i32) -> i32 {
            if let Some(runtime) = self.runtimes.get(&pos) {
                return *runtime;
            }
            let name = self
                .blocks
                .get(&pos)
                .cloned()
                .unwrap_or_else(|| "minecraft:air".into());
            registry().runtime_id(&name, &[])
        }
        fn set_block(
            &mut self,
            pos: BlockPos,
            _dim: i32,
            name: &str,
            states: &[(String, String)],
        ) -> i32 {
            self.blocks.insert(pos, name.to_string());
            let runtime = block_runtime_for(name, states);
            self.runtimes.insert(pos, runtime);
            runtime
        }
        fn biome_at(&mut self, _x: i32, _z: i32, _dim: i32) -> Option<String> {
            Some(self.biome.clone())
        }
        fn locate_structure(
            &mut self,
            _structure: &str,
            _from: Vec3,
            _dim: i32,
        ) -> Option<BlockPos> {
            Some((100, 64, 200))
        }
    }
    impl CommandContext for Mock {
        fn snapshot(&mut self) -> ContextSnapshot {
            self.snap.clone()
        }
    }

    #[test]
    fn defs_count_and_status() {
        assert_eq!(COMMAND_DEFS.len(), 117);
        assert_eq!(status_counts(), (44, 68, 5));
        assert_eq!(implementation_status("give"), ImplementationStatus::Partial);
        assert_eq!(
            implementation_status("datapack"),
            ImplementationStatus::Unsupported
        );
        assert_eq!(implementation_status("locate"), ImplementationStatus::Partial);
        // Stored-not-applied wire-ready table: 13 rows (the 12
        // packet-only commands + mobevent set, whose missing
        // consumer is the mob spawner), each a real partial
        // command whose status text admits stored-not-applied
        // / success=false until wired. Counts are 44/68/5
        // (clear/setblock/fill/clone/testforblock, then
        // weather/particle/playsound/stopsound/spreadplayers/
        // forceload/xp/effect/title, moved to partial when their
        // unapplied pieces were disclosed in the reply/status).
        // /title advertises the three Bedrock overloads
        // (clear|reset / set-text / times-ints), not the old
        // single optional-text shape.
        assert_eq!(
            implementation_status("title"),
            ImplementationStatus::Partial
        );
        assert_eq!(command_def("title").unwrap().4.len(), 3);
        assert_eq!(PACKET_ONLY_COMMANDS.len(), 13);
        for row in PACKET_ONLY_COMMANDS {
            assert!(command_def(row.name).is_some(), "{}", row.name);
            assert_eq!(
                implementation_status(row.name),
                ImplementationStatus::Partial,
                "{}",
                row.name
            );
            let text = command_status(row.name).unwrap_or("");
            assert!(
                text.contains("stored-not-applied")
                    && text.contains("success=false"),
                "{}: {}",
                row.name,
                text
            );
            assert!(!row.storage_key.is_empty() && !row.missing.is_empty());
            // Capture/content blocker is documented per row;
            // verified packet shape alone never wires a row.
            assert!(
                row.blocker.contains("capture")
                    || row.blocker.contains("blocked"),
                "{}: {}",
                row.name,
                row.blocker
            );
            assert_eq!(packet_only_command(row.name), Some(row));
            // No invented packet effect: the row must name what
            // is missing (packet/setter/consumer) and the status
            // must admit it is not applied/sent/consumed yet --
            // never a bare success claim. Handler-level proof
            // (mutations carry exactly one DataStorage effect,
            // success=false) is in the packet-only execution
            // test below; there is no Effect variant for any of
            // these packets in this file.
            assert!(
                text.contains("not applied")
                    || text.contains("no ")
                    || text.contains("does not"),
                "{}: {}",
                row.name,
                text
            );
        }
        assert_eq!(packet_only_command("give"), None);
        // Recipe toast honesty: /recipe sends no client sync
        // or toast yet; the old "is server-side" wording hid
        // that. Ability's encoder exists — only the
        // override/resend/enforcement wiring is missing.
        let recipe = command_status("recipe").unwrap_or("");
        assert!(recipe.contains("no UnlockedRecipes"), "{}", recipe);
        assert!(!recipe.contains("is server-side"), "{}", recipe);
        assert!(packet_only_command("ability")
            .unwrap()
            .missing
            .contains("encoder exists"));
        let mobevent = packet_only_command("mobevent").unwrap();
        assert_eq!(mobevent.storage_key, "mobevent:<event>");
        assert!(mobevent.missing.contains("mob spawner"));
        // Explicit "full:" rows are full, not partial.
        assert_eq!(implementation_status("dimension"), ImplementationStatus::Full);
        assert_eq!(implementation_status("reload"), ImplementationStatus::Full);
        // Every status row names a real command, once, with a
        // recognised prefix.
        for (name, text) in COMMAND_STATUS {
            assert!(command_def(name).is_some(), "status row {}", name);
            assert!(
                text.starts_with("full")
                    || text.starts_with("partial")
                    || text.starts_with("unsupported"),
                "status row {}: {}",
                name,
                text
            );
            assert_eq!(
                COMMAND_STATUS.iter().filter(|(n, _)| n == name).count(),
                1,
                "duplicate status row {}",
                name
            );
        }
        // every def has a handler path (unknown-command fallback never hit
        // for a def name): checked indirectly by core execution tests.
        let def = available_commands_def(&["Alice".into()]);
        // 113 handlers, Java-only ones not advertised to Bedrock
        // (BH172); /function and /schedule are Bedrock commands
        // and stay advertised.
        assert_eq!(def.commands.len(), COMMAND_DEFS.len());
        assert!(def.commands.iter().any(|c| c.name == "function"));
        assert!(def.commands.iter().any(|c| c.name == "tickingarea"));
        assert!(def.commands.iter().any(|c| c.name == "allowlist"));
        for name in JAVA_ONLY_COMMANDS {
            assert!(command_def(name).is_some(), "{}", name);
            assert!(
                def.commands.iter().any(|c| c.name == *name),
                "/{} missing from AvailableCommands",
                name
            );
        }
        assert!(def.commands.iter().any(|c| c.name == "give"));
        // /xp advertises both Bedrock overloads first:
        // points (int=1, target=8, player optional), then
        // levels (amount Suffixed("L") for the packets
        // suffix table, player optional), and the Java
        // add|set|query extension third (see
        // COMMAND_STATUS "xp"; /xp itself did not move the
        // counts, now 44/68/5 after the /damage downgrade).
        let xp = def.commands.iter().find(|c| c.name == "xp").unwrap();
        assert_eq!(xp.overloads.len(), 3);
        assert_eq!(xp.overloads[0].len(), 2);
        assert_eq!(xp.overloads[0][0].name, "amount");
        assert!(matches!(
            xp.overloads[0][0].kind,
            CommandParamKind::Type(1)
        ));
        assert!(!xp.overloads[0][0].optional);
        assert_eq!(xp.overloads[0][1].name, "player");
        assert!(matches!(
            xp.overloads[0][1].kind,
            CommandParamKind::Type(8)
        ));
        assert!(xp.overloads[0][1].optional);
        assert_eq!(xp.overloads[1].len(), 2);
        assert_eq!(xp.overloads[1][0].name, "amount");
        assert!(matches!(
            &xp.overloads[1][0].kind,
            CommandParamKind::Suffixed(s) if s == "L"
        ));
        assert!(!xp.overloads[1][0].optional);
        assert_eq!(xp.overloads[1][1].name, "player");
        assert!(matches!(
            xp.overloads[1][1].kind,
            CommandParamKind::Type(8)
        ));
        assert!(xp.overloads[1][1].optional);
        assert!(matches!(
            &xp.overloads[2][0].kind,
            CommandParamKind::Enum(e) if e == "XpAction"
        ));
        // The L suffix is the only suffixed param in the
        // whole advertised table, and the status text must
        // say so (no stale "not advertised" claim).
        let suffixed: Vec<&str> = def
            .commands
            .iter()
            .flat_map(|c| c.overloads.iter().flatten())
            .filter_map(|param| match &param.kind {
                CommandParamKind::Suffixed(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(suffixed, vec!["L"]);
        let xp_status = command_status("xp").unwrap_or("");
        assert!(xp_status.contains("Suffixed"), "{}", xp_status);
        assert!(
            !xp_status.contains("not advertised"),
            "{}",
            xp_status
        );
        assert_eq!(
            implementation_status("xp"),
            ImplementationStatus::Partial
        );
        // /effect advertises the Bedrock player/effect and
        // player/clear overloads first (target=8, int=1),
        // the Java give|clear extension third; the Effect
        // enum carries all 36 names packets::effect_id
        // knows, including trial_omen..infested.
        let effect = def
            .commands
            .iter()
            .find(|c| c.name == "effect")
            .unwrap();
        assert_eq!(effect.overloads.len(), 3);
        assert_eq!(effect.overloads[0][0].name, "player");
        assert!(matches!(
            effect.overloads[0][0].kind,
            CommandParamKind::Type(8)
        ));
        assert_eq!(effect.overloads[0][1].name, "effect");
        assert!(matches!(
            &effect.overloads[0][1].kind,
            CommandParamKind::Enum(e) if e == "Effect"
        ));
        assert!(!effect.overloads[0][1].optional);
        assert!(matches!(
            effect.overloads[0][2].kind,
            CommandParamKind::Type(1)
        ));
        assert!(effect.overloads[0][2].optional);
        assert!(matches!(
            &effect.overloads[1][1].kind,
            CommandParamKind::Enum(e) if e == "EffectClear"
        ));
        assert!(effect.overloads[1][2].optional);
        assert!(matches!(
            &effect.overloads[2][0].kind,
            CommandParamKind::Enum(e) if e == "EffectAction"
        ));
        let effect_enum = def
            .enums
            .iter()
            .find(|(n, _)| n == "Effect")
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(effect_enum.len(), 36);
        // /particle advertises only the Bedrock shape
        // <particle> <position> (position=65 required, no
        // Java count param, no guessed Molang param kind);
        // see COMMAND_STATUS "particle".
        let particle = def
            .commands
            .iter()
            .find(|c| c.name == "particle")
            .unwrap();
        assert_eq!(particle.overloads.len(), 1);
        assert_eq!(particle.overloads[0].len(), 2);
        assert_eq!(particle.overloads[0][0].name, "particle");
        assert!(matches!(
            &particle.overloads[0][0].kind,
            CommandParamKind::SoftEnum(e) if e == "Particle"
        ));
        assert!(!particle.overloads[0][0].optional);
        assert_eq!(particle.overloads[0][1].name, "position");
        assert!(matches!(
            particle.overloads[0][1].kind,
            CommandParamKind::Type(65)
        ));
        assert!(!particle.overloads[0][1].optional);
        // /playsound + /stopsound advertise only the
        // Bedrock shapes (Microsoft Learn): playsound
        // <sound> [player=8] [position=65] [volume=3]
        // [pitch=3] [minimumVolume=3], stopsound
        // <player=8> [sound]; neither offers the Java
        // <source> param the old overloads advertised.
        let playsound = def
            .commands
            .iter()
            .find(|c| c.name == "playsound")
            .unwrap();
        assert_eq!(playsound.overloads.len(), 1);
        let ps_names: Vec<&str> = playsound.overloads[0]
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(
            ps_names,
            vec![
                "sound",
                "player",
                "position",
                "volume",
                "pitch",
                "minimumVolume"
            ]
        );
        assert!(!playsound.overloads[0][0].optional);
        for (param, ty) in playsound.overloads[0][1..]
            .iter()
            .zip([8, 65, 3, 3, 3])
        {
            assert!(param.optional, "{}", param.name);
            assert!(
                matches!(param.kind, CommandParamKind::Type(t) if t == ty),
                "{}",
                param.name
            );
        }
        let stopsound = def
            .commands
            .iter()
            .find(|c| c.name == "stopsound")
            .unwrap();
        assert_eq!(stopsound.overloads.len(), 1);
        assert_eq!(stopsound.overloads[0].len(), 2);
        assert_eq!(stopsound.overloads[0][0].name, "player");
        assert!(matches!(
            stopsound.overloads[0][0].kind,
            CommandParamKind::Type(8)
        ));
        assert!(!stopsound.overloads[0][0].optional);
        assert_eq!(stopsound.overloads[0][1].name, "sound");
        assert!(stopsound.overloads[0][1].optional);
        for name in [
            "trial_omen",
            "raid_omen",
            "wind_charged",
            "weaving",
            "oozing",
            "infested",
        ] {
            assert!(
                effect_enum.iter().any(|v| v.as_str() == name),
                "Effect enum missing {}",
                name
            );
            assert!(packets::effect_id(name).is_some());
        }
        // Soft enums carry no duplicates.
        for (name, values) in &def.soft_enums {
            let mut sorted = values.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), values.len(), "soft enum {}", name);
        }
        assert!(def.enums.iter().any(|(n, _)| n == "GameMode"));
        assert!(def.soft_enums.iter().any(|(n, v)| n == "Item" && v.len() > 1000));
        let packet = packets::available_commands_packet(&def);
        assert!(!packet.is_empty());
    }

    #[test]
    fn tokenizer_quotes_brackets_json() {
        assert_eq!(
            tokenize_command("/tellraw @a {\"text\":\"hi there\"}"),
            vec!["/tellraw", "@a", "{\"text\":\"hi there\"}"]
        );
        assert_eq!(
            tokenize_command("kill @e[type=zombie,limit=2]"),
            vec!["kill", "@e[type=zombie,limit=2]"]
        );
        assert_eq!(
            tokenize_command("setblock ~ ~1 ~ oak_log[axis=y]"),
            vec!["setblock", "~", "~1", "~", "oak_log[axis=y]"]
        );
        assert_eq!(velors_command::component::bedrock_plain_text("{\"text\":\"hi \",\"extra\":[{\"text\":\"there\"}]}"), "hi there");
    }

    #[test]
    fn selector_parsing_and_resolution() {
        let sel = parse_selector("@e[type=zombie,limit=2,sort=nearest]");
        assert_eq!(sel.kind, "@e");
        assert_eq!(sel.arg("type"), Some("zombie"));
        // Nested list value keeps its own closing bracket
        // (only the selector's "]" is stripped).
        let sel = parse_selector(
            "@a[hasitem=[{item=stone,quantity=2..},{item=diamond}]]",
        );
        assert_eq!(
            sel.arg("hasitem"),
            Some("[{item=stone,quantity=2..},{item=diamond}]")
        );
        // Commas/brackets inside a quoted value are literal,
        // and only one quote pair is removed.
        let sel = parse_selector(r#"@a[name="a,b]c",tag=x]"#);
        assert_eq!(sel.arg("name"), Some("a,b]c"));
        assert_eq!(sel.arg("tag"), Some("x"));
        let mut mock = Mock::new();
        let r = mock.run("/kill @e[type=zombie]");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects, vec![Effect::Kill { target: 3 }]);
        let r = mock.run("/tp @p 100 64 100");
        assert!(r.success);
        assert!(matches!(r.effects[0], Effect::Teleport { target: 1, .. }));
        let r = mock.run("/gamemode creative @a[gamemode=survival]");
        assert!(r.success);
        assert_eq!(r.effects.len(), 1); // only Alice
        let r = mock.run("/kill @a[distance=..5]");
        assert_eq!(r.effects.len(), 1);
    }

    #[test]
    fn core_commands_execute() {
        let mut mock = Mock::new();
        let r = mock.run("/give Bob diamond 5");
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(&r.effects[0], Effect::Give { target: 2, stack } if stack.name == "minecraft:diamond" && stack.count == 5));
        let r = mock.run("/gamemode creative Bob");
        assert_eq!(
            r.effects,
            vec![Effect::SetGamemode { target: 2, mode: 1 }]
        );
        let r = mock.run("time set day");
        assert_eq!(r.effects, vec![Effect::SetTime { time_of_day: 1000 }]);
        let r = mock.run("/weather thunder");
        assert!(matches!(&r.effects[0], Effect::SetWeather { weather, .. } if weather == "thunder"));
        let r = mock.run("/clear Alice stone 0 4");
        assert!(matches!(&r.effects[0], Effect::ClearInventory { removed: 4, .. }));
        let r = mock.run("/effect give Bob speed 10 1");
        assert!(matches!(&r.effects[0], Effect::ApplyEffect { effect, .. } if effect == "speed"));
        // Bedrock form, incl. a 1.21 effect the advertised
        // enum used to omit, and the seconds cap.
        let r = mock.run("/effect Bob trial_omen 999999999 0 true");
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::ApplyEffect { effect, seconds, hide_particles, .. }
                if effect == "trial_omen"
                    && *seconds == 1_000_000
                    && *hide_particles
        ));
        assert!(r.messages[0].1.contains("capped at 1000000"));
        let r = mock.run("/effect Bob clear trial_omen");
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::ClearEffects { effect: Some(e), .. }
                if e == "trial_omen"
        ));
        let r = mock.run("/xp add Bob 100 points");
        assert_eq!(r.effects, vec![Effect::SetXp { target: 2, total: 100 }]);
        let r = mock.run("/title Bob title {\"text\":\"Hello\"}");
        assert!(matches!(&r.effects[0], Effect::Title { text, .. } if text == "Hello"));
        let r = mock.run("/playsound random.levelup master Bob");
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run("/particle minecraft:heart_particle ~ ~1 ~ 5");
        assert!(matches!(&r.effects[0], Effect::Particle { count: 5, .. }));
        let r = mock.run("/seed");
        assert!(r.messages[0].1.starts_with("Seed: ["));
        let r = mock.run("/tps");
        assert!(r.success);
        let r = mock.run("/list");
        assert!(r.messages[0].1.contains("Alice"));
        let r = mock.run("/say hello world");
        assert_eq!(
            r.effects,
            vec![Effect::Broadcast("[Alice] hello world".into())]
        );
        let r = mock.run("/msg Bob hi there");
        assert!(r.success);
        let r = mock.run("/help give");
        assert!(r.messages.iter().any(|(_, m)| m.contains("Status: partial")));
        let r = mock.run("/locate structure village");
        assert!(r.success, "{:?}", r.messages);
        assert!(r.messages[0].1.contains("[100, 64, 200]"));
        let r = mock.run("/locate biome plains");
        assert!(r.success, "{:?}", r.messages);
    }

    #[test]
    fn world_editing_commands() {
        let mut mock = Mock::new();
        let r = mock.run("/setblock 1 64 1 stone");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(1, 64, 1)], "minecraft:stone");
        let r = mock.run("/fill 0 64 0 2 64 2 dirt");
        assert!(r.success, "{:?}", r.messages);
        // 3x3 minus the stone already at centre? centre replaced too:
        // fill replaces stone with dirt, so 9 changed... centre was
        // stone, target dirt -> changed. All 9.
        assert!(r.messages[0].1.contains("9 block"));
        let r = mock.run("/clone 0 64 0 2 64 2 10 64 10");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(11, 64, 11)], "minecraft:dirt");
        let r = mock.run("/fill 0 0 0 100 100 100 stone");
        assert!(!r.success); // volume cap
        let r = mock.run("/setblock 0 64 0 not_a_block");
        assert!(!r.success);
    }

    #[test]
    fn admin_and_unsupported() {
        let mut mock = Mock::new();
        let r = mock.run("/ban Bob griefing");
        assert!(r.success);
        assert!(r.effects.iter().any(|e| matches!(e, Effect::Kick { target: 2, .. })));
        let r = mock.run("/kick Bob bye");
        assert!(r.success);
        let r = mock.run("/whitelist add Carol");
        assert!(r.success);
        let r = mock.run("/op Carol");
        assert!(r.success);
        for cmd in ["/datapack enable x", "/function foo", "/publish", "/return 1"] {
            let r = mock.run(cmd);
            assert!(!r.success, "{} should be unsupported", cmd);
        }
        let r = mock.run("/datapack list");
        assert!(r.success);
        // permission: Bob is not op. Every sensitive
        // (permission-1) command must refuse him: creative,
        // give, op-granting, ban, whitelist, summon, time.
        mock.snap.sender_id = 2;
        for cmd in [
            "/give Alice diamond",
            "/gamemode creative",
            "/gamemode creative Bob",
            "/op Bob",
            "/ban Alice",
            "/whitelist add Bob",
            "/summon pig",
            "/time set day",
            "/tp Bob Alice",
            "/kill Alice",
        ] {
            let r = mock.run(cmd);
            assert!(!r.success,
                "non-op must be refused {cmd}: {:?}", r.messages);
        }
        // Permission-0 commands still work for members.
        let r = mock.run("/me waves");
        assert!(r.success);
        let r = mock.run("/list");
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run("/nosuchcommand");
        assert!(!r.success);
    }

    #[test]
    fn publish_rejects_extra_argument_with_usage() {
        let mut mock = Mock::new();
        // Valid shapes (bare, [allowCommands], [allowCommands]
        // [port]) reach execution_role's dedicated-server
        // refusal, not a Usage error.
        for cmd in ["/publish", "/publish true", "/publish true 25565"] {
            let r = mock.run(cmd);
            assert!(!r.success, "{cmd}");
            assert!(
                r.messages[0].1.contains("already a dedicated server"),
                "{cmd}: {:?}",
                r.messages
            );
        }
        // Extra tail beyond [allowCommands] [port]: Usage,
        // exactly like /unpublish with an extra argument.
        for cmd in ["/publish true 25565 extra", "/publish true 25565 1 2"] {
            let r = mock.run(cmd);
            assert!(!r.success, "{cmd}");
            assert_eq!(
                r.messages[0].1, "Usage: /publish [allowCommands] [port]",
                "{cmd}"
            );
        }
        let r = mock.run("/unpublish extra");
        assert!(!r.success);
        assert_eq!(r.messages[0].1, "Usage: /unpublish");
    }

    #[test]
    fn help_list_is_advertised_and_permission_aware() {
        // plan-1100 P1-4: the list used to page all 113 defs
        // ("PaperMC set"), including the 20 Java-only commands
        // the Bedrock client never sees in AvailableCommands
        // and operator commands a non-op cannot run.
        let mut mock = Mock::new();
        // Alice is op: exactly the advertised set, no Java-only
        // names on any page, header count matches.
        let advertised = COMMAND_DEFS.len();
        let pages = advertised.div_ceil(
            velors_gameplay::commands::BEDROCK_HELP_PER_PAGE,
        );
        let mut listed: Vec<String> = Vec::new();
        for page in 1..=pages {
            let r = mock.run(&format!("/help {}", page));
            assert!(r.success, "{:?}", r.messages);
            assert!(
                r.messages[0]
                    .1
                    .contains(&format!("({} commands)", advertised)),
                "{:?}",
                r.messages[0]
            );
            assert!(!r.messages[0].1.contains("PaperMC"));
            for (_, m) in &r.messages[1..r.messages.len() - 1] {
                listed.push(
                    m.trim_start_matches('/')
                        .split(':')
                        .next()
                        .unwrap()
                        .to_string(),
                );
            }
        }
        assert_eq!(listed.len(), advertised);
        for name in JAVA_ONLY_COMMANDS {
            assert!(
                listed.iter().any(|n| n == name),
                "{} missing from /help",
                name
            );
        }
        assert!(listed.iter().any(|n| n == "give"));
        // Bob is not op: only advertised permission-0 commands.
        mock.snap.sender_id = 2;
        let r = mock.run("/help");
        assert!(r.success, "{:?}", r.messages);
        let everyone = COMMAND_DEFS
            .iter()
            .filter(|def| is_advertised(def.0) && def.2 == 0)
            .count();
        assert!(
            r.messages[0]
                .1
                .contains(&format!("({} commands)", everyone)),
            "{:?}",
            r.messages[0]
        );
        assert!(
            !r.messages.iter().any(|(_, m)| m.starts_with("/give:")),
            "{:?}",
            r.messages
        );
        assert!(r.messages.iter().any(|(_, m)| m.starts_with("/help:")));
        // Page range follows the filtered list, not all defs.
        assert!(!mock.run(&format!("/help {}", pages + 1)).success);
    }

#[test]
    fn all_commands_have_handlers() {
        let lines = [
            "gamemode creative",
            "give Alice diamond 2",
            "tp 1 64 1",
            "time query daytime",
            "weather clear",
            "kill @e[type=zombie]",
            "clear Alice",
            "say hi",
            "me hi",
            "help",
            "spawnpoint",
            "setworldspawn",
            "difficulty normal",
            "gamerule pvp",
            "list",
            "advancement test Alice foo",
            "attribute Alice max_health get",
            "ban Carol",
            "ban-ip 1.2.3.4",
            "banlist",
            "bossbar list",
            "clone 0 64 0 0 64 0 5 64 5",
            "damage @e[type=zombie] 2",
            "data get storage foo",
            "datapack list",
            "debug report",
            "defaultgamemode survival",
            "deop Carol",
            "effect clear Alice",
            "enchant Alice sharpness 1",
            "execute run say hi",
            "dimension overworld",
            "fill 0 64 0 0 64 0 stone",
            "fillbiome 0 64 0 0 64 0 plains",
            "forceload query",
            "function foo",
            "item replace entity Alice hotbar.0 with diamond 1",
            "jfr",
            "kick Bob",
            "locate structure village",
            "loot give Alice loot minecraft:chests/buried_treasure",
            "msg Bob hi",
            "op Carol",
            "pardon Carol",
            "pardon-ip 1.2.3.4",
            "particle minecraft:heart_particle",
            "perf",
            "place structure village",
            "playsound random.pop",
            "publish",
            "unpublish",
            "random value 1..10",
            "recipe give Alice *",
            "reload",
            "return",
            "ride Alice dismount",
            "rotate Alice 90 0",
            "save-all",
            "save-off",
            "save-on",
            "schedule clear foo",
            "scoreboard objectives list",
            "seed",
            "setblock 0 64 0 stone",
            "setidletimeout 5",
            "spectate",
            "spreadplayers 0 0 1 10 false Alice",
            "stop",
            "stopsound Alice",
            "summon zombie",
            "swing Alice",
            "tag Alice list",
            "team list",
            "teammsg hi",
            "tellraw Alice hello",
            "tick query",
            "title Alice title Hello",
            "transfer example.com 19132 Alice",
            "trigger foo",
            "whitelist list",
            "worldborder get",
            "xp query Alice",
            "plugins",
            "version",
            "restart",
            "timings report",
            "tps",
            "mspt",
            "spark tps",
            "paper version",
            "clearspawnpoint Alice",
            "daylock true",
            "titleraw Alice title {\"rawtext\":[{\"text\":\"Hi\"}]}",
            "testfor @e[type=zombie]",
            "testforblock 0 64 0 air",
            "replaceitem entity Alice slot.hotbar 0 diamond 3",
            "tickingarea list",
            "structure list",
            "testforblocks 0 64 0 0 64 0 1 64 1",
            "allowlist list",
            "permission list",
            "mobevent events_enabled",
            "music play music.game Alice",
            "toggledownfall",
            "camera Alice clear",
            "camerashake stop Alice",
            "fog Alice push minecraft:fog_default test",
            "hud Alice hide hotbar",
            "inputpermission query Alice camera",
            "dialogue open @e[type=zombie] Alice",
            "event entity @e[type=zombie] minecraft:as_adult",
            "playanimation @e[type=zombie] animation.zombie.walk",
            "scriptevent test:ping hello",
            "ability Alice mayfly true",
            "changesetting allow-cheats true",
            "setmaxplayers 10",
            "stopwatch create test:sw",
        ];
        assert_eq!(lines.len(), 117);
        for line in lines {
            let mut mock = Mock::new();
            let r = mock.run(line);
            for (_, message) in &r.messages {
                assert!(
                    !message.contains("is not implemented yet")
                        && !message.starts_with("Unknown command"),
                    "/{} -> {}",
                    line,
                    message
                );
            }
        }
    }

    #[test]
    fn loot_delegates_to_structures_no_generic_fallback() {
        // Delegation contract (Telegram 2036): structures owns
        // REAL_LOOT_TABLES/roll_real_loot_table; roll_loot must
        // match it stack-for-stack for the seed it draws, not
        // roll a duplicated/generic local copy.
        let mut exec = Exec {
            snap: ContextSnapshot::default(),
            rng: Rng(12345),
            sel_pos: None,
        };
        let seed = Rng(12345).next_u64() as i64;
        let expected = crate::structures::roll_real_loot_table(
            "minecraft:chests/buried_treasure",
            seed,
        )
        .unwrap();
        let got = exec
            .roll_loot("minecraft:chests/buried_treasure")
            .unwrap();
        assert_eq!(got.len(), expected.len());
        for (stack, rolled) in got.iter().zip(&expected) {
            assert_eq!(stack.name, rolled.item);
            assert_eq!(stack.count, rolled.count.max(1));
            assert_eq!(stack.meta, rolled.meta.max(0) as u32);
        }
        assert!(got
            .iter()
            .any(|s| s.name == "minecraft:heart_of_the_sea"));

        // Every definition the owner lists rolls through the
        // command by its bare name (the error-message list),
        // non-empty, registry-valid stacks only. BH wave5
        // count reconciliation: 49 definitions = 38 identity
        // tables (incl. spawn_bonus_chest) + exactly the 11
        // generic dagger stopgaps named below -- not 49 real
        // tables, and no stale 48 anywhere in the status row.
        assert_eq!(crate::structures::REAL_LOOT_TABLES.len(), 49);
        let dagger = [
            "simple_dungeon",
            "desert_pyramid",
            "jungle_temple",
            "shipwreck",
            "village",
            "stronghold",
            "end_city",
            "ancient_city",
            "mineshaft",
            "nether_fortress",
            "bastion",
        ];
        for name in dagger {
            assert!(
                crate::structures::loot_table_def(name).is_some(),
                "dagger stopgap {} missing",
                name
            );
        }
        assert_eq!(
            crate::structures::REAL_LOOT_TABLES
                .iter()
                .filter(|t| !dagger.contains(&t.name))
                .count(),
            38,
            "identity tables (49 total - 11 dagger)"
        );
        assert!(crate::structures::loot_table_def(
            "spawn_bonus_chest"
        )
        .is_some());
        let loot_status = command_status("loot").unwrap_or("");
        assert!(
            loot_status.contains("49 definitions")
                && loot_status.contains("38 identity")
                && loot_status.contains("11 generic dagger")
                && loot_status.contains("not 49 real tables")
                && !loot_status.contains("48 definitions"),
            "{}",
            loot_status
        );
        // Known-table error list is derived from the owner, so
        // it must carry the 38th identity table too.
        assert!(Exec::known_loot_tables()
            .split(", ")
            .any(|n| n == "spawn_bonus_chest"));
        for (i, def) in
            crate::structures::REAL_LOOT_TABLES.iter().enumerate()
        {
            let mut mock = Mock::new();
            mock.snap.command_count = i as u64;
            let r = mock.run(&format!(
                "loot give Alice loot {}",
                def.name
            ));
            assert!(r.success, "{} -> {:?}", def.name, r.messages);
            let given: Vec<&ItemStack> = r
                .effects
                .iter()
                .filter_map(|e| match e {
                    Effect::Give { stack, .. } => Some(stack),
                    _ => None,
                })
                .collect();
            assert!(!given.is_empty(), "{}", def.name);
            for stack in given {
                assert!(stack.count >= 1, "{} {:?}", def.name, stack);
                assert!(
                    registry().item_by_name.contains_key(&stack.name),
                    "{} {}",
                    def.name,
                    stack.name
                );
            }
        }

        // Owner aliasing / canonical ids / case normalisation
        // at the call site; archaeology is exactly one stack.
        for table in [
            "minecraft:chests/village/village_weaponsmith",
            "village_weaponsmith",
            "minecraft:village_weaponsmith",
            "MINECRAFT:CHESTS/BURIED_TREASURE",
            "minecraft:chests/shipwreck_supply",
            "minecraft:chests/stronghold_library",
            "minecraft:chests/spawn_bonus_chest",
            "trial_chambers/reward",
        ] {
            let mut mock = Mock::new();
            let r = mock
                .run(&format!("loot give Alice loot {}", table));
            assert!(r.success, "{} -> {:?}", table, r.messages);
            assert!(
                r.effects
                    .iter()
                    .any(|e| matches!(e, Effect::Give { .. })),
                "{}",
                table
            );
        }
        let mut mock = Mock::new();
        let r = mock.run(
            "loot give Alice loot \
             minecraft:archaeology/trail_ruins_common",
        );
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(
            r.effects
                .iter()
                .filter(|e| matches!(e, Effect::Give { .. }))
                .count(),
            1
        );

        // Unknown ids are honest errors with no generic
        // fallback and no items: the deleted local `fishing`
        // table, invented ids, and near-miss prefixes that a
        // generic collapse would have folded onto
        // village/stronghold/shipwreck.
        for table in [
            "fishing",
            "minecraft:gameplay/fishing",
            "does_not_exist",
            "minecraft:chests/does_not_exist",
            "village_whatever",
            "stronghold_whatever",
            "shipwreck_whatever",
        ] {
            let mut mock = Mock::new();
            let r = mock
                .run(&format!("loot give Alice loot {}", table));
            assert!(!r.success, "{} -> {:?}", table, r.messages);
            assert!(
                r.effects.iter().all(|e| !matches!(
                    e,
                    Effect::Give { .. } | Effect::DropItem { .. }
                )),
                "{}",
                table
            );
            let text = r
                .messages
                .iter()
                .map(|(_, m)| m.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                text.contains("Unknown loot table")
                    && text.contains("No generic fallback")
                    && text.contains("buried_treasure"),
                "{} -> {}",
                table,
                text
            );
        }
        // Same honesty on the spawn path.
        let mut mock = Mock::new();
        let r = mock.run("loot spawn 0 64 0 loot fishing");
        assert!(!r.success, "{:?}", r.messages);
        assert!(r.effects.is_empty());
    }

    #[test]
    fn execute_subcommands() {
        let mut mock = Mock::new();
        let r = mock.run("/execute as Bob run me hi");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects, vec![Effect::Broadcast("* Bob hi".into())]);
        let r = mock.run("/execute if entity @e[type=zombie] run kill @e[type=zombie]");
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run("/execute unless entity @e[type=creeper] run say none");
        assert!(r.success);
        mock.blocks.insert((0, 64, 0), "minecraft:stone".into());
        let r = mock.run("/execute if block 0 64 0 stone run say yes");
        assert!(r.success, "{:?}", r.messages);
    }

    #[test]
    fn bedrock_lane18_selectors_gamerules_locate_commands() {
        let mut mock = Mock::new();
        // Bedrock selector args: c= nearest/furthest, r=/rm=, m=, family=
        let r = mock.run("/kill @e[c=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }], "{:?}", r.messages);
        let r = mock.run("/kill @e[c=-1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[r=5]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run("/kill @a[rm=5]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[m=creative]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[m=!creative]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run("/kill @e[family=undead]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 3 }]);
        let r = mock.run("/kill @e[family=!monster,type=!player]");
        assert!(r.effects.is_empty());
        let r = mock.run("/testfor @initiator");
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run("/testfor @n[type=zombie]");
        assert!(r.success, "{:?}", r.messages);
        // repeated tag= must all hold
        mock.snap.players[0].tags = vec!["a".into(), "b".into()];
        let r = mock.run("/testfor @a[tag=a,tag=b]");
        assert!(r.success);
        let r = mock.run("/testfor @a[tag=a,tag=zzz]");
        assert!(!r.success);
        // l=/lm= XP level bounds (Alice level 0)
        let r = mock.run("/testfor @a[l=0]");
        assert!(r.success);
        let r = mock.run("/testfor @a[lm=1]");
        assert!(!r.success);
        // Gamerules: Bedrock extras query/set/range
        let r = mock.run("/gamerule showtags");
        assert!(r.messages[0].1.contains("showtags = true"), "{:?}", r.messages);
        let r = mock.run("/gamerule functioncommandlimit");
        assert!(r.messages[0].1.contains("10000"));
        let r = mock.run("/gamerule playerssleepingpercentage 50");
        assert!(matches!(&r.effects[0], Effect::SetGameRule { rule, value }
            if rule == "playerssleepingpercentage" && *value == GameRuleValue::Int(50)));
        // Unclamped in vanilla: >100 = night never skips, <=0 = one sleeper.
        let r = mock.run("/gamerule playerssleepingpercentage 101");
        assert!(matches!(&r.effects[0], Effect::SetGameRule { rule, value }
            if rule == "playerssleepingpercentage" && *value == GameRuleValue::Int(101)),
            "{:?}", r.messages);
        let r = mock.run("/gamerule playerssleepingpercentage -5");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(gamerule_int_range("playerssleepingpercentage"), None);
        // dolimitedcrafting: Bedrock bool, default false.
        let r = mock.run("/gamerule dolimitedcrafting");
        assert!(r.messages[0].1.contains("dolimitedcrafting = false"), "{:?}", r.messages);
        let r = mock.run("/gamerule dolimitedcrafting true");
        assert!(matches!(&r.effects[0], Effect::SetGameRule { rule, value }
            if rule == "dolimitedcrafting" && *value == GameRuleValue::Bool(true)));
        let r = mock.run("/gamerule dolimitedcrafting 1");
        assert!(!r.success);
        // Int caps: randomtickspeed 0..=4096, spawnradius 0..=128.
        assert_eq!(gamerule_int_range("randomtickspeed"), Some((0, 4096)));
        assert_eq!(gamerule_int_range("spawnradius"), Some((0, 128)));
        for (line, want) in [
            ("/gamerule randomtickspeed 4096", true),
            ("/gamerule randomtickspeed 4097", false),
            ("/gamerule randomtickspeed -1", false),
            ("/gamerule spawnradius 128", true),
            ("/gamerule spawnradius 129", false),
            ("/gamerule spawnradius -1", false),
        ] {
            let r = mock.run(line);
            assert_eq!(r.success, want, "{} -> {:?}", line, r.messages);
        }
        let r = mock.run("/gamerule commandblocksenabled false");
        assert!(r.success);
        // 26 packets defaults + 9 Bedrock extras = all 35 Bedrock rules.
        assert_eq!(all_default_gamerules().len(), 35);
        // Locate: Bedrock syntax + names
        for line in ["/locate village", "/locate buriedtreasure",
                     "/locate temple", "/locate structure trial_chambers"] {
            let r = mock.run(line);
            assert!(r.success, "{} -> {:?}", line, r.messages);
        }
        let r = mock.run("/locate endcity");
        assert!(!r.success && r.messages[0].1.contains("the_end"), "{:?}", r.messages);
        // New Bedrock commands
        let r = mock.run("/daylock true");
        assert!(matches!(&r.effects[0], Effect::SetGameRule { rule, value }
            if rule == "dodaylightcycle" && *value == GameRuleValue::Bool(false)));
        let r = mock.run("/alwaysday false");
        assert!(r.success);
        let r = mock.run("/clearspawnpoint Bob");
        assert!(matches!(&r.effects[0], Effect::SetSpawnpoint { target: 2, .. }));
        mock.blocks.insert((1, 64, 1), "minecraft:stone".into());
        let r = mock.run("/testforblock 1 64 1 stone");
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run("/testforblock 1 64 1 dirt");
        assert!(!r.success);
        let r = mock.run("/replaceitem entity Alice slot.armor.head 0 diamond_helmet 1");
        assert!(matches!(&r.effects[0], Effect::SetItemSlot { target: 1, slot: SlotRef::Armor(0), stack: Some(st) } if st.name == "minecraft:diamond_helmet"), "{:?}", r.messages);
        let r = mock.run("/replaceitem entity Alice slot.hotbar 2 air 0");
        assert!(matches!(&r.effects[0], Effect::SetItemSlot { slot: SlotRef::Inventory(2), stack: None, .. }));
        let r = mock.run("/replaceitem block 0 64 0 slot.container 0 diamond 1");
        assert!(!r.success);
        let r = mock.run("/titleraw Alice title {\"rawtext\":[{\"text\":\"Hi\"}]}");
        assert!(matches!(&r.effects[0], Effect::Title { text, .. } if text.contains("Hi")), "{:?}", r.messages);
    }

    #[test]
    fn lane7_velors_command_direct() {
        use velors_command::args::{AdvCondition, Sort};
        let sel = parse_selector(
            "@e[type=!zombie,tag=a,tag=!b,name=Bob,gamemode=!creative,\
             team=red,distance=..10,level=3..,x_rotation=-90..0,\
             x=1,y=64,z=-2,dx=3,scores={kills=2..5,deaths=0},\
             sort=nearest,limit=4,predicate=foo:bar,\
             advancements={minecraft:story/root=true}]",
        )
        .to_velors();
        assert_eq!(sel.kind, 'e');
        assert!(sel.include_entities && sel.world_limited());
        assert_eq!(sel.types, vec![("minecraft:zombie".into(), true)]);
        assert_eq!(
            sel.tags,
            vec![("a".into(), false), ("b".into(), true)]
        );
        assert_eq!(sel.names, vec![("Bob".into(), false)]);
        assert_eq!(sel.gamemodes, vec![("creative".into(), true)]);
        assert_eq!(sel.teams, vec![("red".into(), false)]);
        assert_eq!(sel.distance, Some((None, Some(10.0))));
        assert_eq!(sel.level, Some((Some(3), None)));
        assert_eq!(sel.x_rotation, Some((Some(-90.0), Some(0.0))));
        assert_eq!(sel.pos, [Some(1.0), Some(64.0), Some(-2.0)]);
        assert_eq!(sel.delta, [Some(3.0), None, None]);
        assert_eq!(
            sel.scores,
            vec![
                ("kills".into(), (Some(2), Some(5))),
                ("deaths".into(), (Some(0), Some(0))),
            ]
        );
        assert_eq!(sel.sort, Sort::Nearest);
        assert_eq!(sel.limit, 4);
        assert!(!sel.single() && !sel.is_self());
        assert_eq!(sel.predicates, vec![("foo:bar".into(), false)]);
        assert_eq!(
            sel.advancements,
            vec![(
                "minecraft:story/root".into(),
                AdvCondition::Done(true)
            )]
        );
        // Player name / mod token / @initiator shapes.
        let named = parse_selector("Alice").to_velors();
        assert_eq!(named.player_name.as_deref(), Some("Alice"));
        let token = parse_selector("@initiator").to_velors();
        assert_eq!(token.token.as_deref(), Some("initiator"));
        // Upstream per-kind defaults + type=#tag + Bedrock m=1.
        let all = parse_selector("@a").to_velors();
        assert_eq!(all.limit, usize::MAX);
        assert_eq!(
            all.types,
            vec![("minecraft:player".into(), false)]
        );
        let near = parse_selector("@p").to_velors();
        assert_eq!((near.limit, near.sort), (1, Sort::Nearest));
        let tagged = parse_selector("@e[type=#undead,m=1]").to_velors();
        assert_eq!(
            tagged.types,
            vec![("#minecraft:undead".into(), false)]
        );
        assert_eq!(
            tagged.gamemodes,
            vec![("creative".into(), false)]
        );
        // Positive type= replaces the @a player default upstream.
        let zombies = parse_selector("@a[type=zombie]").to_velors();
        assert_eq!(
            zombies.types,
            vec![("minecraft:zombie".into(), false)]
        );
        // Bounds go through upstream read_*_bounds directly:
        // swapped/empty/trailing junk are errors, bare = exact range.
        assert_eq!(velors_command::args::bedrock_int_range("5..2"), None);
        assert_eq!(velors_command::args::bedrock_int_range(".."), None);
        assert_eq!(velors_command::args::bedrock_int_range("1..5junk"), None);
        let mut bounds_reader = velors_command::Reader::new("2.5");
        assert_eq!(
            velors_command::args::read_double_bounds(&mut bounds_reader),
            Ok((Some(2.5), Some(2.5)))
        );
        assert_eq!(bounds_reader.cursor, 3);
        assert!(int_range_contains((Some(1), None), 9));
        // Legacy range behaviour preserved in the upstream
        // range record: bare = +-0.5 window, junk = match-all,
        // swapped = match-none.
        assert_eq!(
            parse_selector("@e[distance=5]").to_velors().distance,
            Some((Some(4.5), Some(5.5)))
        );
        assert_eq!(parse_selector("@e[distance=junk]").to_velors().distance, None);
        assert_eq!(
            parse_selector("@e[distance=5..2]").to_velors().distance,
            Some((Some(1.0), Some(0.0)))
        );
        assert_eq!(
            parse_selector("@e[distance=..3]").to_velors().distance,
            Some((None, Some(3.0)))
        );
        assert_eq!(int_bounds_legacy("3"), Some((Some(3), Some(3))));
        assert_eq!(int_bounds_legacy("junk"), None);
        // Bedrock aliases fold into upstream range fields.
        let bedrock = parse_selector(
            "@e[rm=2,r=9,lm=1,l=5,rxm=-10,rx=10,rym=0,ry=90]",
        )
        .to_velors();
        assert_eq!(bedrock.distance, Some((Some(2.0), Some(9.0))));
        assert_eq!(bedrock.level, Some((Some(1), Some(5))));
        assert_eq!(
            bedrock.x_rotation,
            Some((Some(-10.0), Some(10.0)))
        );
        assert_eq!(bedrock.y_rotation, Some((Some(0.0), Some(90.0))));
        // Coordinates resolve through upstream Coord.
        assert_eq!(velors_command::args::bedrock_coord("~2.5", 10.0), Some(12.5));
        assert_eq!(velors_command::args::bedrock_coord("^", 10.0), Some(10.0));
        assert_eq!(velors_command::args::bedrock_coord("-3", 10.0), Some(-3.0));
        assert_eq!(velors_command::args::bedrock_coord("junk", 10.0), None);
        assert_eq!(velors_command::args::bedrock_coord("", 10.0), None);
        // Block args parse through upstream velors_command::block.
        let (name, states) =
            parse_block_arg("oak_log[axis=y]").unwrap();
        assert_eq!(name, "minecraft:oak_log");
        assert_eq!(
            states,
            vec![("pillar_axis".into(), "y".into())]
        );
        assert!(parse_block_arg("#logs").is_err());
        assert_eq!(
            parse_block_states_arg("[\"axis\"=\"y\"]", "minecraft:oak_log", &[])
                .unwrap(),
            vec![("pillar_axis".into(), "y".into())]
        );
        // Unknown/duplicate separate states and block NBT reject
        // instead of being dropped beside a claimed success.
        assert!(parse_block_states_arg("[bogus=y]", "minecraft:oak_log", &[]).is_err());
        assert!(parse_block_states_arg("[axis=w]", "minecraft:oak_log", &[]).is_err());
        assert!(parse_block_states_arg(
            "[axis=x]",
            "minecraft:oak_log",
            &[("pillar_axis".into(), "y".into())]
        )
        .is_err());
        assert!(parse_block_arg("minecraft:chest{Items:[]}").is_err());
        // Block args parse upstream against the Bedrock registry:
        // tag form, unknown property and invalid value all reject,
        // and any-case Bedrock tokens still parse.
        assert!(parse_block_arg("#logs[axis=y]").is_err());
        assert!(parse_block_arg("oak_log[bogus=y]").is_err());
        assert!(parse_block_arg("oak_log[axis=w]").is_err());
        assert_eq!(
            parse_block_arg("OAK_LOG[AXIS=Y]").unwrap().0,
            "minecraft:oak_log"
        );
        let item = velors_command::item::bedrock_item_input("diamond");
        assert_eq!(item.id, "minecraft:diamond");
        assert!(velors_command::item::bedrock_item_input("*").any);
        // Direct velors-core game mode / dimension.
        assert_eq!(gamemode_name(1), "creative");
        assert_eq!(gamemode_name(99), "survival");
        assert_eq!(
            velors_command::args::bedrock_gamemode("spectator").map(|mode| mode.id()),
            Some(3)
        );
        assert_eq!(
            velors_command::args::bedrock_gamemode("c").map(|mode| mode.id()),
            Some(1)
        );
        assert_eq!(
            velors_command::args::bedrock_gamemode("Creative").map(|mode| mode.id()),
            Some(1)
        );
        assert_eq!(parse_bedrock_dimension("minecraft:the_nether"), Some(1));
        assert_eq!(parse_bedrock_dimension("nether"), Some(1));
        assert_eq!(parse_bedrock_dimension("minecraft:custom_dim"), None);
        assert_eq!(bedrock_dimension_name_or_overworld(2), "the_end");
        // Adapter adoption keeps the overworld fallback and the
        // strict custom/foreign-namespace rejection.
        assert_eq!(bedrock_dimension_name_or_overworld(99), "overworld");
        assert_eq!(parse_bedrock_dimension(" 2 "), Some(2));
        assert_eq!(parse_bedrock_dimension("custom:the_nether"), None);
        assert_eq!(
            crate::velors_adapter::bedrock_dimension_id(
                velors_core::dimension::Dimension::End
            ),
            Some(2)
        );
    }

    #[test]
    fn merge_command_defs_dedups_and_preserves_plugin_permission() {
        fn def(
            name: &str,
            permission: u8,
            aliases: &[&str],
            overloads: usize,
        ) -> CommandDef {
            CommandDef {
                name: name.into(),
                description: format!("{} desc", name),
                permission,
                aliases: aliases.iter().map(|a| a.to_string()).collect(),
                overloads: vec![Vec::new(); overloads],
            }
        }
        // Built-in table as advertised without extras: exactly one
        // /plugins, op-gated, with the management overloads.
        let advertised = command_defs();
        let plugins: Vec<_> =
            advertised.iter().filter(|d| d.name == "plugins").collect();
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].permission, 1);
        assert_eq!(plugins[0].aliases, vec!["pl".to_string()]);
        assert_eq!(plugins[0].overloads.len(), 3);
        let mut seen = std::collections::HashSet::new();
        assert!(advertised.iter().all(|d| seen.insert(&d.name)));

        // Merge: the plugin manager's /plugins replaces the
        // built-in in place; a plugin /give cannot shadow the
        // built-in; plugin commands keep the permission level
        // plugins.rs encoded from their node default (everyone
        // -> 0, op/nobody -> 1, clamped to 4); later duplicates
        // and empty names are dropped; colliding aliases are
        // stripped.
        let merged = merge_command_defs(
            vec![
                def("plugins", 0, &["pl"], 1),
                def("give", 1, &[], 1),
                def("me", 0, &[], 1),
            ],
            vec![
                def("plugins", 1, &["pl"], 3),
                def("give", 0, &["g"], 1),
                def("hello", 0, &["hi"], 1),
                def("HELLO", 0, &[], 1),
                def("/Warp", 9, &[], 0),
                def("kit", 0, &["give", "pl", "kit", "k", "K"], 1),
                // op- and nobody-default nodes both encode as 1.
                def("oponly", 1, &[], 1),
                def("nobodycmd", 1, &[], 1),
                def("  ", 0, &[], 1),
                def("/", 0, &[], 1),
            ],
        );
        let names: Vec<&str> =
            merged.iter().map(|d| d.name.as_str()).collect();
        // Vanilla root order (me before give) owns the advertised
        // order; unranked plugin/Bedrock names keep arrival order
        // after the ranked ones.
        assert_eq!(
            names,
            vec![
                "me", "give", "plugins", "hello", "warp", "kit",
                "oponly", "nobodycmd",
            ]
        );
        let by_name = |n: &str| {
            merged.iter().find(|d| d.name == n).unwrap()
        };
        // Management def won over the built-in /plugins.
        assert_eq!(by_name("plugins").permission, 1);
        assert_eq!(by_name("plugins").overloads.len(), 3);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        // Built-in /give and public /me keep their own permission.
        assert_eq!(by_name("give").permission, 1);
        assert!(by_name("give").aliases.is_empty());
        assert_eq!(by_name("me").permission, 0);
        // Plugin commands: encoded level preserved (no floor),
        // first duplicate wins, empty overload list repaired,
        // aliases de-collided. Everyone-level commands stay at
        // 0 so non-operators see them in autocomplete...
        assert_eq!(by_name("hello").permission, 0);
        assert_eq!(by_name("hello").description, "hello desc");
        assert_eq!(by_name("hello").aliases, vec!["hi".to_string()]);
        assert_eq!(by_name("kit").permission, 0);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);
        // ...while op/nobody commands stay at 1, hidden from
        // non-operators, and out-of-range levels clamp to 4.
        assert_eq!(by_name("oponly").permission, 1);
        assert_eq!(by_name("nobodycmd").permission, 1);
        assert_eq!(by_name("warp").permission, 4);
        assert_eq!(by_name("warp").overloads.len(), 1);

        // The /plugins replacement never downgrades the
        // built-in's op gate, even if an extra def said 0.
        let downgrade = merge_command_defs(
            vec![def("plugins", 1, &["pl"], 1)],
            vec![def("plugins", 0, &["pl"], 3)],
        );
        assert_eq!(downgrade.len(), 1);
        assert_eq!(downgrade[0].permission, 1);
        assert_eq!(downgrade[0].overloads.len(), 3);
    }

    #[test]
    fn velors_record_selector_enforcement() {
        let mut mock = Mock::new();
        // Repeated args all hold (previously only the first
        // name=/type=/family= was checked).
        let r = mock.run("/kill @e[name=Alice,name=Bob]");
        assert!(r.effects.is_empty(), "{:?}", r.messages);
        let r = mock.run("/kill @e[type=!zombie,type=!player]");
        assert!(r.effects.is_empty(), "{:?}", r.messages);
        let r = mock.run("/kill @e[family=mob,family=!undead]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // type=#tag via the family table.
        let r = mock.run("/kill @e[type=#undead]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 3 }]);
        // gamemode= excludes non-players positively.
        let r = mock.run("/kill @e[gamemode=creative]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @e[m=!creative]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // Bedrock r=/rm= radius from the x/y/z origin.
        let r = mock.run("/kill @a[x=10.5,y=64,z=0.5,r=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[rm=6]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        // c=-1 is the furthest, even for @p (kind limit 1 must
        // not truncate to the nearest first).
        let r = mock.run("/kill @p[c=-1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[c=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        // Swapped score range matches nothing, junk matches all.
        let r = mock.run("/kill @a[scores={kills=5..2}]");
        assert!(r.effects.is_empty(), "{:?}", r.messages);
        let r = mock.run("/kill @a[distance=junk]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
    }

    #[test]
    fn selector_range_gap_fixes() {
        let mut mock = Mock::new();
        mock.snap.players[0].advancements = vec!["story/root".into()];
        mock.snap.scores = vec![("kills".into(), "Alice".into(), 3)];
        mock.snap.objectives = vec![Objective {
            name: "kills".into(),
            criteria: "dummy".into(),
            display: "kills".into(),
        }];
        // limit=0 / negative / c=0 match nothing (were unlimited).
        for line in [
            "/kill @a[limit=0]",
            "/kill @a[limit=-1]",
            "/kill @a[c=0]",
            // Repeated ranges intersect, either order.
            "/kill @a[distance=..5,distance=20..]",
            // Negative distance/level bounds: upstream error,
            // here match-none (level=-5.. matched everyone).
            "/kill @a[level=-5..]",
            "/kill @a[distance=-1..]",
            // Bare rotation is exact float bounds, not +-0.5.
            "/kill @a[x_rotation=0.4]",
            // Junk score range matches nothing (was dropped).
            "/kill @a[scores={kills=junk}]",
            // Positive nbt=/predicate= fail closed.
            "/kill @a[nbt={Health:20f}]",
            "/kill @a[predicate=foo:bar]",
            // Pool pre-filter: negated player type filters out.
            "/kill @a[type=!player]",
            // hasitem quantity/slot really checked.
            "/kill @a[hasitem={item=stone,quantity=11..}]",
            "/kill @a[hasitem={item=stone,location=slot.hotbar,slot=1}]",
        ] {
            let r = mock.run(line);
            assert!(r.effects.is_empty(), "{line}: {:?}", r.messages);
        }
        // Intersected distance keeps the nearer player only.
        let r = mock.run("/kill @a[distance=..20,distance=..5]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run("/kill @a[x_rotation=0]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // Float bounds keep upstream's swapped-range tolerance.
        let mut bounds_reader = velors_command::Reader::new("10..-10");
        assert_eq!(
            velors_command::args::read_float_bounds(&mut bounds_reader),
            Ok((Some(10.0), Some(-10.0)))
        );
        assert_eq!(bounds_reader.cursor, 7);
        // advancements= enforced (stored name unnormalised).
        let r = mock.run(
            "/kill @a[advancements={minecraft:story/root=true}]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run(
            "/kill @a[advancements={minecraft:story/root=false}]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run(
            "/kill @a[advancements={story/root={a=true,b=false}}]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        // Negated nbt= cannot be disproven and passes.
        let r = mock.run("/kill @a[nbt=!{Health:20f}]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // hasitem: Alice holds 10 stone in hotbar slot 0.
        let r = mock.run("/kill @a[hasitem={item=stone,quantity=2..}]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        // List form hasitem=[{...}] reaches the matcher whole.
        let r = mock.run(
            "/kill @a[hasitem=[{item=stone,quantity=2..}]]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }], "{:?}", r.messages);
        let r = mock.run(
            "/kill @a[hasitem={item=stone,location=slot.hotbar,slot=0}]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run("/kill @a[hasitem={item=diamond,quantity=0}]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // Volume delta without x measures from the executor.
        let r = mock.run("/kill @a[dx=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        // Negated/tag/family args filter the player pool.
        let r = mock.run("/kill @a[type=!zombie]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        let r = mock.run("/kill @a[family=mob]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        let r = mock.run("/kill @r[type=!zombie]");
        assert_eq!(r.effects.len(), 1, "{:?}", r.messages);
        // Name/UUID records match upstream parse_name_or_uuid.
        let named = parse_selector("Alice").to_velors();
        assert_eq!((named.kind, named.limit), ('\0', 1));
        let uuid =
            parse_selector("123e4567-e89b-12d3-a456-426614174000")
                .to_velors();
        assert!(uuid.uuid.is_some() && uuid.player_name.is_none());
        assert!(uuid.include_entities);
        // /random range through upstream read_int_bounds.
        assert!(mock.run("/random value 1..1").success);
        assert!(!mock.run("/random value 5..2").success);
        assert!(!mock.run("/random value ..").success);
        assert!(!mock.run("/random bogus 1..5").success);
        // execute if score ... matches <range>.
        let r = mock.run(
            "/execute if score Alice kills matches 2..5 run say hi",
        );
        assert!(r.success, "{:?}", r.messages);
        let r = mock.run(
            "/execute if score Alice kills matches 4.. run say hi",
        );
        assert!(!r.success, "{:?}", r.messages);
    }
    #[test]
    fn execute_bedrock_subcommands_and_forking() {
        let mut mock = Mock::new();
        // as <mob>: entity selector (not player-only) and the
        // operator's permission carries into run, the mob's
        // non-op status does not block the op command.
        let r = mock.run("/execute as @e[type=zombie] run kill @s");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects, vec![Effect::Kill { target: 3 }]);
        // as @a forks once per player.
        let r = mock.run("/execute as @a at @s run me hi");
        assert_eq!(
            r.effects,
            vec![
                Effect::Broadcast("* Alice hi".into()),
                Effect::Broadcast("* Bob hi".into()),
            ]
        );
        // A branch whose selector matches nobody drops out; the
        // other branch still runs (Bob is too far from the zombie).
        mock.snap.players[1].position = (20.5, 64.0, 0.5);
        let r = mock.run("/execute as @a at @e[type=zombie,r=6] run me hi");
        assert_eq!(
            r.effects,
            vec![Effect::Broadcast("* Alice hi".into())],
            "{:?}",
            r.messages
        );
        mock.snap.players[1].position = (10.5, 64.0, 0.5);
        // positioned relative to the at-context, not the sender.
        let r = mock.run("/execute at Bob positioned ~ ~1 ~ run tp @s ~ ~ ~");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { target: 1, position, .. }
                if *position == (10.5, 65.0, 0.5)),
            "{:?}",
            r.effects
        );
        // positioned as / align.
        let r = mock.run("/execute positioned as Bob run tp @s ~ ~ ~");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if *position == (10.5, 64.0, 0.5)),
            "{:?}",
            r.effects
        );
        let r = mock.run(
            "/execute positioned 0.7 64.9 0.2 align xz run tp @s ~ ~ ~",
        );
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if *position == (0.0, 64.9, 0.0)),
            "{:?}",
            r.effects
        );
        assert!(!mock.run("/execute align xx run say hi").success);
        assert!(!mock.run("/execute align q run say hi").success);
        // rotated / facing / anchored drive ^ local coordinates.
        let r = mock.run("/execute rotated -90 0 run tp @s ^ ^ ^2");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if *position == (2.5, 64.0, 0.5)),
            "{:?}",
            r.effects
        );
        mock.snap.players[1].yaw = 90.0; // Bob faces west
        let r = mock.run("/execute rotated as Bob run tp @s ^ ^ ^1");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if *position == (-0.5, 64.0, 0.5)),
            "{:?}",
            r.effects
        );
        let r = mock.run("/execute facing entity Bob feet run tp @s ^ ^ ^1");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if (position.0 - 1.5).abs() < 0.001
                    && (position.1 - 64.0).abs() < 0.001),
            "{:?}",
            r.effects
        );
        let r = mock.run("/execute facing 0.5 64 10.5 run tp @s ^ ^ ^1");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if (position.2 - 1.5).abs() < 0.001),
            "{:?}",
            r.effects
        );
        let r = mock.run("/execute anchored eyes run tp @s ^ ^ ^0");
        assert!(
            matches!(&r.effects[0], Effect::Teleport { position, .. }
                if (position.1 - 65.62).abs() < 0.001),
            "{:?}",
            r.effects
        );
        assert!(!mock.run("/execute anchored head run say hi").success);
        // Mixing ^ with ~ is invalid, like vanilla.
        assert!(!mock.run("/execute run tp @s ^ ~ ^1").success);
        // in <dimension>: coordinate scale + dimension context.
        let r = mock.run("/execute in nether run tp @s ~ ~ ~");
        assert!(
            matches!(&r.effects[0], Effect::ChangeDimension { dimension: 1, position, .. }
                if (position.0 - 0.0625).abs() < 0.0001
                    && (position.2 - 0.0625).abs() < 0.0001),
            "{:?}",
            r.effects
        );
        assert!(mock
            .run("/execute in the_end if dimension the_end run say hi")
            .success);
        assert!(!mock
            .run("/execute in the_end if dimension overworld run say hi")
            .success);
        // @e only sees the context dimension.
        assert!(!mock
            .run("/execute in nether if entity @e[type=zombie] run say hi")
            .success);
        assert!(mock
            .run("/execute if entity @e[type=zombie] run say hi")
            .success);
        // Terminal condition: no run needed, result is the test.
        let r = mock.run("/execute if entity @e[type=zombie]");
        assert!(r.success && r.messages[0].1.contains("Test passed"));
        assert!(!mock.run("/execute if entity @e[type=creeper]").success);
        assert!(!mock.run("/execute as Bob").success);
        // Java-only pieces are honest errors, not fakes.
        for line in [
            "/execute store result score Alice kills run say hi",
            "/execute summon zombie run say hi",
            "/execute on vehicle run say hi",
            "/execute if data entity @s run say hi",
            "/execute frobnicate run say hi",
        ] {
            assert!(!mock.run(line).success, "{}", line);
        }
        // if biome (Java) from the snapshot world.
        assert!(mock.run("/execute if biome ~ ~ ~ plains run say hi").success);
        assert!(!mock.run("/execute if biome ~ ~ ~ desert run say hi").success);
    }

    #[test]
    fn execute_conditions_block_blocks_score() {
        let mut mock = Mock::new();
        mock.snap.objectives = vec![
            Objective {
                name: "kills".into(),
                criteria: "dummy".into(),
                display: "kills".into(),
            },
            Objective {
                name: "deaths".into(),
                criteria: "dummy".into(),
                display: "deaths".into(),
            },
        ];
        mock.snap.scores = vec![
            ("kills".into(), "Alice".into(), 3),
            ("kills".into(), "Bob".into(), 1),
            ("deaths".into(), "Alice".into(), 3),
            ("kills".into(), "game_settings".into(), 3),
        ];
        // Per-context filtering: only Alice's branch survives.
        let r = mock.run(
            "/execute as @a if score @s kills matches 2.. run me hi",
        );
        assert_eq!(
            r.effects,
            vec![Effect::Broadcast("* Alice hi".into())],
            "{:?}",
            r.messages
        );
        // Score-vs-score (the vanilla comparison form).
        assert!(mock
            .run("/execute if score Alice kills > Bob kills run say yes")
            .success);
        assert!(!mock
            .run("/execute if score Alice kills < Bob kills run say yes")
            .success);
        assert!(mock
            .run("/execute as @a if score @s kills = @s deaths run me hi")
            .effects
            == vec![Effect::Broadcast("* Alice hi".into())]);
        // Fake-player holder; unset holder fails even matches 0;
        // unknown objective is an error.
        assert!(mock
            .run("/execute if score game_settings kills matches 3 run say yes")
            .success);
        assert!(!mock
            .run("/execute if score nobody kills matches 0 run say yes")
            .success);
        let r = mock.run("/execute if score Alice nope matches 1 run say yes");
        assert!(!r.success && r.messages[0].1.contains("Unknown objective"));
        assert!(!mock
            .run("/execute if score Alice kills matches junk run say yes")
            .success);
        // unless is the exact negation, per context.
        let r = mock.run(
            "/execute as @a unless score @s kills matches 2.. run me hi",
        );
        assert_eq!(r.effects, vec![Effect::Broadcast("* Bob hi".into())]);
        // if block with states (Java form and Bedrock token form);
        // unspecified states match anything.
        mock.blocks.insert((0, 64, 0), "minecraft:oak_log".into());
        mock.runtimes.insert(
            (0, 64, 0),
            block_runtime_for(
                "minecraft:oak_log",
                &[("pillar_axis".into(), "y".into())],
            ),
        );
        assert!(mock
            .run("/execute if block 0 64 0 oak_log run say yes")
            .success);
        assert!(mock
            .run("/execute if block 0 64 0 oak_log[axis=y] run say yes")
            .success);
        assert!(!mock
            .run("/execute if block 0 64 0 oak_log[axis=x] run say yes")
            .success);
        assert!(mock
            .run(
                "/execute if block 0 64 0 oak_log [\"pillar_axis\"=\"y\"] \
                 run say yes"
            )
            .success);
        // Relative block position resolves in the at-context:
        // Bob stands at x=10.5, the log is under Alice.
        assert!(!mock
            .run("/execute at Bob if block ~ ~-0 ~ oak_log run say yes")
            .success);
        // if blocks all/masked; destination corner = begin corner.
        mock.blocks.insert((0, 64, 0), "minecraft:stone".into());
        mock.blocks.insert((1, 64, 0), "minecraft:dirt".into());
        mock.blocks.insert((10, 64, 0), "minecraft:stone".into());
        mock.blocks.insert((11, 64, 0), "minecraft:dirt".into());
        mock.blocks.insert((12, 64, 0), "minecraft:stone".into());
        mock.runtimes.clear();
        assert!(mock
            .run("/execute if blocks 0 64 0 1 64 0 10 64 0 all run say yes")
            .success);
        // Source (2,64,0) is air, destination (12,64,0) is stone:
        // masked ignores it, all does not.
        assert!(mock
            .run("/execute if blocks 0 64 0 2 64 0 10 64 0 masked run say yes")
            .success);
        assert!(!mock
            .run("/execute if blocks 0 64 0 2 64 0 10 64 0 all run say yes")
            .success);
        assert!(!mock
            .run("/execute if blocks 0 64 0 1 64 0 10 64 0 bogus run say yes")
            .success);
    }

    #[test]
    fn recipe_give_take_validated_and_expanded() {
        let mut mock = Mock::new();
        // Recipe argument is required in the advertised def too.
        let def = command_def("recipe").unwrap();
        assert!(!def.4[0][2].2, "recipe param must not be optional");
        // Bare and namespaced ids both resolve to the canonical id.
        let r = mock.run("/recipe give Alice stick");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(
            r.effects,
            vec![Effect::Recipe {
                targets: vec![1],
                action: "give".into(),
                name: "minecraft:stick".into(),
            }]
        );
        let r = mock.run("/recipe give @a minecraft:crafting_table");
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(&r.effects[0], Effect::Recipe { targets, name, .. }
            if targets == &vec![1, 2] && name == "minecraft:crafting_table"));
        // Unknown recipe / missing / extra args / bad action /
        // non-player target are errors, nothing is stored.
        for line in [
            "/recipe give Alice not_a_recipe",
            "/recipe give Alice",
            "/recipe give Alice stick extra",
            "/recipe bogus Alice stick",
            "/recipe give @e[type=zombie] stick",
            "/execute as @e[type=zombie] run recipe give @s stick",
            "/recipe give Nobody stick",
        ] {
            let r = mock.run(line);
            assert!(!r.success && r.effects.is_empty(), "{} -> {:?}", line, r.messages);
        }
        // Already-known recipe: no change, no effect.
        mock.snap.players[0].recipes = vec!["minecraft:stick".into()];
        let r = mock.run("/recipe give Alice stick");
        assert!(r.success && r.effects.is_empty(), "{:?}", r.messages);
        assert!(r.messages[0].1.contains("Gave 0 recipe(s)"));
        // * expands to every known recipe id, never a literal "*".
        let mut known: Vec<String> = crate::crafting::recipes()
            .iter()
            .map(|r| r.id.clone())
            .collect();
        known.sort();
        known.dedup();
        let r = mock.run("/recipe give Bob *");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects.len(), known.len());
        assert!(r.effects.iter().all(|e| matches!(e,
            Effect::Recipe { name, targets, .. }
                if name != "*" && targets == &vec![2])));
        assert!(r.effects.iter().any(|e| matches!(e,
            Effect::Recipe { name, .. } if name == "minecraft:stick")));
        // take specific, including a legacy bare stored entry.
        mock.snap.players[0].recipes =
            vec!["stick".into(), "minecraft:torch".into()];
        let r = mock.run("/recipe take Alice stick");
        assert_eq!(
            r.effects,
            vec![Effect::Recipe {
                targets: vec![1],
                action: "take".into(),
                name: "stick".into(),
            }]
        );
        // take * clears known, bare, literal-* and unknown legacy
        // entries alike.
        mock.snap.players[0].recipes = vec![
            "minecraft:stick".into(),
            "*".into(),
            "crafting_table".into(),
            "unknown_thing".into(),
        ];
        let r = mock.run("/recipe take Alice *");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects.len(), 4);
        assert!(r.messages[0].1.contains("Took 4 recipe(s)"));
        // Taking what the player does not have changes nothing.
        mock.snap.players[0].recipes = Vec::new();
        let r = mock.run("/recipe take Alice stick");
        assert!(r.success && r.effects.is_empty());
        assert!(r.messages[0].1.contains("Took 0 recipe(s)"));
    }

    #[test]
    fn scoreboard_bedrock_random_test_and_honest_gaps() {
        let mut mock = Mock::new();
        mock.snap.objectives.push(Objective {
            name: "coins".into(),
            criteria: "dummy".into(),
            display: "coins".into(),
        });
        mock.snap.scores = vec![
            ("coins".into(), "Alice".into(), 7),
            ("coins".into(), "Bob".into(), 3),
        ];
        // players test: inclusive range, wildcard bounds,
        // omitted max = i32::MAX; failure is success=false.
        assert!(mock
            .run("/scoreboard players test Alice coins 7 7")
            .success);
        assert!(mock
            .run("/scoreboard players test Alice coins * *")
            .success);
        assert!(mock
            .run("/scoreboard players test Alice coins 7")
            .success);
        assert!(!mock
            .run("/scoreboard players test Alice coins 8 10")
            .success);
        // * holder = every tracked holder: Bob (3) fails 5.. .
        assert!(!mock
            .run("/scoreboard players test * coins 5 *")
            .success);
        assert!(mock
            .run("/scoreboard players test * coins 3 7")
            .success);
        // players random: inclusive range (min == max is exact),
        // real SetScore effects, swapped range rejected.
        let r = mock.run("/scoreboard players random Alice coins 5 5");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(
            r.effects,
            vec![Effect::Scoreboard(ScoreboardEffect::SetScore {
                objective: "coins".into(),
                holder: "Alice".into(),
                value: 5,
            })]
        );
        assert!(!mock
            .run("/scoreboard players random Alice coins 9 5")
            .success);
        // Honest gaps: untracked criteria and descending sort
        // are errors, never silent success; ascending is real.
        assert!(!mock
            .run("/scoreboard objectives add deaths deathcount")
            .success);
        assert!(mock
            .run("/scoreboard objectives add deaths dummy")
            .success);
        assert!(!mock
            .run("/scoreboard objectives setdisplay sidebar coins descending")
            .success);
        assert!(mock
            .run("/scoreboard objectives setdisplay sidebar coins ascending")
            .success);
        // Still partial overall: counts do not move.
        assert_eq!(
            implementation_status("scoreboard"),
            ImplementationStatus::Partial
        );
        assert_eq!(status_counts(), (44, 68, 5));
    }

    #[test]
    fn bedrock_bh171_commands_live_and_honest() {
        // Apply DataStorage/Forceload/Team effects the way
        // server.rs does, so save->load and add->list/modify
        // round-trip. Without the Team arm the mock drops
        // TeamEffect::Add (execute_command only clones the
        // snapshot, there is no write-back), so the next
        // command starts with no teams and modify fails
        // "Unknown team" — a harness bug, not production.
        fn apply(mock: &mut Mock, result: &CommandResult) {
            for effect in &result.effects {
                match effect {
                    Effect::DataStorage { storage_id, pairs, .. } => {
                        if let Some(entry) = mock
                            .snap
                            .storage_data
                            .iter_mut()
                            .find(|(id, _)| id == storage_id)
                        {
                            entry.1 = pairs.clone();
                        } else {
                            mock.snap
                                .storage_data
                                .push((storage_id.clone(), pairs.clone()));
                        }
                    }
                    Effect::Forceload { chunks, add } => {
                        for chunk in chunks {
                            if *add {
                                if !mock.snap.forceload_chunks.contains(chunk) {
                                    mock.snap.forceload_chunks.push(*chunk);
                                }
                            } else {
                                mock.snap
                                    .forceload_chunks
                                    .retain(|c| c != chunk);
                            }
                        }
                    }
                    Effect::Team(TeamEffect::Add { name, display }) => {
                        if !mock.snap.teams.iter().any(|t| &t.name == name) {
                            mock.snap.teams.push(Team {
                                name: name.clone(),
                                display: display.clone(),
                                members: Vec::new(),
                                prefix: String::new(),
                                suffix: String::new(),
                                color: "white".into(),
                                friendly_fire: true,
                            });
                        }
                    }
                    // Same write-back the server's Modify arm
                    // does, keyed by the canonical option names
                    // cmd_team emits; without it modify was
                    // only checked as an emitted effect, never
                    // as applied state.
                    Effect::Team(TeamEffect::Modify {
                        name,
                        option,
                        value,
                    }) => {
                        if let Some(team) =
                            mock.snap.teams.iter_mut().find(|t| &t.name == name)
                        {
                            match option.as_str() {
                                "displayName" => {
                                    team.display = value.clone()
                                }
                                "prefix" => team.prefix = value.clone(),
                                "suffix" => team.suffix = value.clone(),
                                "color" => team.color = value.clone(),
                                "friendlyFire" => {
                                    team.friendly_fire = value == "true"
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut mock = Mock::new();
        // tickingarea add/list/remove by name, live on Forceload.
        let r = mock.run("/tickingarea add 0 64 0 31 64 31 base true");
        assert!(r.success, "{:?}", r.messages);
        assert!(r.effects.iter().any(|e| matches!(e,
            Effect::Forceload { chunks, add: true } if chunks.len() == 4)));
        // Add's core effect is real; preload=true is disclosed
        // as stored-not-applied, never silently claimed.
        assert!(r.messages[0].1.contains("preload flag stored"));
        apply(&mut mock, &r);
        let r = mock.run("/tickingarea list");
        assert!(r.messages.iter().any(|(_, m)| m.contains("base: 4 chunk")));
        let r = mock.run("/tickingarea preload base");
        assert!(r.success && r.effects.is_empty());
        assert!(r.messages[0].1.contains("preload is true"));
        assert!(r.messages[0].1.contains("not applied yet"));
        // Preload set alone has no consumer: stored-not-applied
        // success:false, storage effect still carried (never
        // laundered through execute either).
        let r = mock.run("/tickingarea preload base false");
        assert!(
            !r.success
                && !r.messages[0].0
                && r.effects.len() == 1
                && matches!(&r.effects[0], Effect::DataStorage { .. })
                && r.messages[0].1.contains("stored in")
                && r.messages[0].1.contains("not applied yet")
                && r.messages[0].1.contains("preload"),
            "{:?}",
            r.messages
        );
        apply(&mut mock, &r);
        let r = mock.run("/tickingarea preload base");
        assert!(r.success && r.messages[0].1.contains("preload is false"));
        assert!(!mock
            .run("/execute run tickingarea preload base true")
            .success);
        let r = mock.run("/tickingarea add circle 0 64 0 9");
        assert!(!r.success); // radius cap
        let r = mock.run("/tickingarea remove base");
        assert!(r.success, "{:?}", r.messages);
        apply(&mut mock, &r);
        assert!(mock.snap.forceload_chunks.is_empty());
        // structure save/load/delete round-trip through storage.
        mock.blocks.insert((0, 64, 0), "minecraft:stone".into());
        mock.blocks.insert((1, 64, 0), "minecraft:dirt".into());
        let r = mock.run("/structure save hut 0 64 0 1 64 0 true memory true");
        assert!(r.success, "{:?}", r.messages);
        apply(&mut mock, &r);
        let r = mock.run("/structure list");
        assert!(r.messages[0].1.contains("hut"));
        let r = mock.run("/structure load hut 10 64 10 90_degrees none");
        assert!(r.success, "{:?}", r.messages);
        // 90-degree rotation: (0,0)->(0,0) stone, (1,0)->(0,1) dirt
        // in a 2x1 footprint (size_z=1).
        assert_eq!(mock.blocks[&(10, 64, 10)], "minecraft:stone");
        assert_eq!(mock.blocks[&(10, 64, 11)], "minecraft:dirt");
        let r = mock.run("/structure load missing 0 64 0");
        assert!(!r.success);
        let r = mock.run("/structure delete hut");
        assert!(r.success);
        apply(&mut mock, &r);
        assert!(!mock.run("/structure list").messages[0].1.contains("hut"));
        // testforblocks all/masked.
        let r = mock.run("/testforblocks 0 64 0 1 64 0 10 64 10");
        assert!(!r.success); // rotated copy differs in all mode
        let r = mock.run("/testforblocks 0 64 0 0 64 0 10 64 10 masked");
        assert!(r.success, "{:?}", r.messages);
        // allowlist/permission live stores; mobevent below.
        let r = mock.run("/allowlist add Carol");
        assert!(r.success && r.messages[0].1.contains("allowlist"));
        assert!(matches!(&r.effects[0], Effect::Whitelist { action, .. } if action == "add"));
        let r = mock.run("/permission Bob operator");
        assert_eq!(
            r.effects,
            vec![Effect::SetOp { name: "Bob".into(), op: true }]
        );
        let r = mock.run("/permission Bob visitor");
        assert!(!r.success && r.effects.is_empty());
        // Team modify must emit the canonical option names the
        // server match applies; lowercased displayname/
        // friendlyfire silently no-opped there.
        let r = mock.run("/team add red");
        assert!(r.success, "{:?}", r.messages);
        apply(&mut mock, &r);
        let r = mock.run("/team modify red friendlyfire false");
        assert!(
            r.success && r.effects.len() == 1,
            "messages={:?} effects={:?}",
            r.messages,
            r.effects
        );
        assert!(
            matches!(&r.effects[0], Effect::Team(TeamEffect::Modify { option, value, .. })
                if option == "friendlyFire" && value == "false"),
            "{:?}",
            r.effects
        );
        apply(&mut mock, &r);
        assert!(!mock.snap.teams[0].friendly_fire);
        let r = mock.run("/team modify red displayname Red Team");
        assert!(
            r.success && r.effects.len() == 1,
            "messages={:?} effects={:?}",
            r.messages,
            r.effects
        );
        assert!(
            matches!(&r.effects[0], Effect::Team(TeamEffect::Modify { option, .. })
                if option == "displayName"),
            "{:?}",
            r.effects
        );
        apply(&mut mock, &r);
        assert_eq!(mock.snap.teams[0].display, "Red Team");
        assert!(!mock.run("/team modify red friendlyfire maybe").success);
        // mobevent set is stored-not-applied (supervisor wave3
        // residual): the toggle persists but no spawner reads
        // it, so success:false + message flag false, storage
        // effect still carried. The query stays success:true.
        let r = mock.run("/mobevent minecraft:pillager_patrols_event false");
        assert!(
            !r.success
                && !r.messages[0].0
                && r.effects.len() == 1
                && matches!(
                    &r.effects[0],
                    Effect::DataStorage { storage_id, pairs, .. }
                        if storage_id == BEDROCK_COMMAND_STORAGE
                            && pairs.iter().any(|(k, v)| {
                                k == "mobevent:minecraft:pillager_patrols_event"
                                    && v == "false"
                            })
                )
                && r.messages[0].1.contains("stored in")
                && r.messages[0].1.contains("not applied yet")
                && r.messages[0].1.contains("mob spawner"),
            "{:?}",
            r.messages
        );
        apply(&mut mock, &r);
        let r = mock.run("/mobevent minecraft:pillager_patrols_event");
        assert!(
            r.success
                && r.messages[0].0
                && r.effects.is_empty()
                && r.messages[0].1.contains("is false")
                && r.messages[0].1.contains("not applied yet"),
            "{:?}",
            r.messages
        );
        let r = mock.run("/mobevent minecraft:bogus_event true");
        assert!(!r.success && r.effects.is_empty());
        let r = mock.run("/mobevent events_enabled maybe");
        assert!(!r.success && r.effects.is_empty());
        // music/toggledownfall on existing effects.
        let r = mock.run("/music play music.game Alice 0.5");
        assert!(matches!(&r.effects[0], Effect::PlaySound { sound, .. } if sound == "music.game"));
        let r = mock.run("/toggledownfall");
        assert!(matches!(&r.effects[0], Effect::SetWeather { weather, .. } if weather == "rain"));
        // Trailing junk must not toggle again / claim success.
        let r = mock.run("/toggledownfall junk");
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        // BH wave2 packet-only commands + mobevent set (13th
        // stored-not-applied row): honest partial. Syntax and
        // targets are validated and the state is stored, but no
        // packet/consumer applies it, so mutations must report
        // success: false (message flag false too) while still
        // carrying the storage effect — success:true was a lie
        // to CommandOutput/command blocks/execute chaining.
        for line in [
            "/camera Alice clear",
            "/camerashake add Alice 1 2 positional",
            "/fog Alice push minecraft:fog_default test",
            "/hud Alice hide hotbar",
            "/inputpermission set Alice movement disabled",
            "/dialogue open @e[type=zombie] Alice",
            "/event entity @e[type=zombie] minecraft:as_adult",
            "/playanimation @e[type=zombie] animation.zombie.walk",
            "/scriptevent test:ping hello",
            "/ability Alice mayfly true",
            "/changesetting allow-cheats true",
            "/setmaxplayers 10",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && !r.messages[0].0
                    && r.effects.len() == 1
                    && matches!(
                        &r.effects[0],
                        Effect::DataStorage { storage_id, .. }
                            if storage_id == BEDROCK_COMMAND_STORAGE
                    )
                    && r.messages[0].1.contains("stored in")
                    && r.messages[0].1.contains("not applied yet"),
                "{} -> {:?}",
                line,
                r.messages
            );
            apply(&mut mock, &r);
        }
        // Stored state round-trips: fog stack pop, queries answer
        // from storage, resets/stops clear what was stored.
        let r = mock.run("/fog Alice pop test");
        assert!(!r.success && r.effects.len() == 1, "{:?}", r.messages);
        apply(&mut mock, &r);
        assert!(!mock.run("/fog Alice pop test").success);
        let r = mock.run("/inputpermission query Alice movement");
        assert!(r.success && r.messages[0].1.contains("is disabled"));
        let r = mock.run("/ability Alice mayfly");
        assert!(r.success && r.messages[0].1.contains("is true"));
        let r = mock.run("/ability Bob mayfly");
        assert!(r.success && r.messages[0].1.contains("is true")); // creative default
        // Wandering-trader event is applied: set succeeds
        // with its storage effect, query says so.
        let r = mock.run("/mobevent minecraft:wandering_trader_event false");
        assert!(
            r.success
                && r.messages[0].0
                && r.effects.len() == 1
                && matches!(
                    &r.effects[0],
                    Effect::DataStorage { storage_id, pairs, .. }
                        if storage_id == BEDROCK_COMMAND_STORAGE
                            && pairs.iter().any(|(k, v)| {
                                k == "mobevent:minecraft:wandering_trader_event"
                                    && v == "false"
                            })
                ),
            "{:?}",
            r.messages
        );
        apply(&mut mock, &r);
        let r = mock.run("/mobevent minecraft:wandering_trader_event");
        assert!(
            r.success
                && r.effects.is_empty()
                && r.messages[0].1.contains("is false")
                && r.messages[0].1.contains("applied"),
            "{:?}",
            r.messages
        );
        let r = mock.run("/setmaxplayers 10");
        assert!(r.messages[0].1.contains("still 20"));
        // Queries above stay success:true (truthful stored-value
        // report); every mutation below is stored-not-applied.
        for line in [
            "/camera Alice set minecraft:free",
            "/camera Alice clear",
            "/hud Alice reset",
            "/camerashake stop Alice",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.len() == 1
                    && r.messages[0].1.contains("not applied yet"),
                "{} -> {:?}",
                line,
                r.messages
            );
            apply(&mut mock, &r);
        }
        // execute chaining must not launder it into success.
        assert!(!mock.run("/execute run camera Alice clear").success);
        assert!(!mock.run("/execute run mobevent events_enabled false").success);
        assert!(mock.run("/scriptevent test:ping again").messages[0]
            .1
            .contains("(#2)"));
        // Bad syntax/targets still error as syntax, not partial.
        assert!(!mock.run("/hud Alice hide bogus_element").success);
        assert!(!mock.run("/scriptevent nonamespaced").success);
        assert!(!mock.run("/camera Nobody clear").success);
        assert!(!mock.run("/camera Alice fade time -1 0 0 color 0 0 0").success);
        // Entity arguments resolve against all entities (the mock
        // zombie above reaches the stored reply), but a genuinely
        // absent entity is still "No targets", never masked as
        // partial or faked as success.
        for line in [
            "/dialogue open @e[type=creeper] Alice",
            "/event entity @e[type=creeper] minecraft:as_adult",
            "/playanimation @e[type=creeper] animation.creeper.swelling",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("No targets matched selector"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // BH175: components encode into item NBT, never silent;
        // spawnEvent/nameTag warn.
        let r = mock.run(
            "/give Alice diamond 1 0 {\"minecraft:item_lock\":{\"mode\":\"lock_in_slot\"}}",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(!r.messages.iter().any(|(_, m)| m.contains("not encoded")));
        assert!(
            r.effects.iter().any(|e| matches!(e,
                Effect::Give { stack, .. }
                    if stack.nbt.as_deref().is_some_and(|nbt| nbt
                        .windows(b"minecraft:item_lock".len())
                        .any(|w| w == b"minecraft:item_lock")))),
            "{:?}",
            r.effects
        );
        let r = mock.run("/give Alice diamond 1 0 {\"minecraft:bogus\":{}}");
        assert!(!r.success);
        let r = mock.run("/summon zombie 5 64 5 minecraft:as_adult Bob");
        assert!(r.success, "{:?}", r.messages);
        assert!(r.messages.iter().any(|(_, m)| m.contains("not applied")));
        let r = mock.run("/summon zombie Bob 5 64 5");
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(&r.effects[0], Effect::Summon { position, .. }
            if *position == (5.0, 64.0, 5.0)));
        let r = mock.run("/summon zombie 5 64");
        assert!(!r.success); // partial coordinates, not sender fallback
        // BH170: gamerule extra args error; Bedrock rules query.
        assert!(!mock.run("/gamerule pvp true extra").success);
        let r = mock.run("/gamerule showcoordinates");
        assert!(r.success, "{:?}", r.messages);
    }

    #[test]
    fn command_effects_production_audit() {
        // Stored pairs of the single DataStorage effect.
        fn stored(r: &CommandResult) -> Vec<(String, String)> {
            assert!(!r.success, "{:?}", r.messages);
            assert_eq!(r.effects.len(), 1, "{:?}", r.effects);
            match &r.effects[0] {
                Effect::DataStorage { pairs, .. } => pairs.clone(),
                other => panic!("expected DataStorage, got {:?}", other),
            }
        }
        fn get<'a>(
            pairs: &'a [(String, String)],
            key: &str,
        ) -> Option<&'a str> {
            pairs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        }
        // Apply the Whitelist effect the way server.rs does
        // (add inserts the lower-cased name); without it the
        // duplicate-add check below starts from the
        // pre-command snapshot every time -- a harness bug,
        // not production.
        fn apply_whitelist(mock: &mut Mock, result: &CommandResult) {
            for effect in &result.effects {
                if let Effect::Whitelist { action, name } = effect {
                    match action.as_str() {
                        "on" => mock.snap.whitelist_enabled = true,
                        "off" => mock.snap.whitelist_enabled = false,
                        "add" => {
                            if let Some(name) = name {
                                let key = name.to_lowercase();
                                if !mock.snap.whitelist.contains(&key) {
                                    mock.snap.whitelist.push(key);
                                }
                            }
                        }
                        "remove" => {
                            if let Some(name) = name {
                                let key = name.to_lowercase();
                                mock.snap.whitelist.retain(|n| *n != key);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut mock = Mock::new();
        // Packet-only records are lossless last actions, still
        // success:false (no packet is sent by this file).
        let pairs = stored(&mock.run("/camera Alice clear"));
        assert_eq!(get(&pairs, "camera:alice"), Some("action=clear"));
        let pairs = stored(&mock.run("/camera Alice remove_target"));
        assert_eq!(
            get(&pairs, "camera:alice"),
            Some("action=remove_target")
        );
        let pairs = stored(
            &mock.run("/camera Alice target_entity @e[type=zombie]"),
        );
        assert_eq!(
            get(&pairs, "camera:alice"),
            Some("action=target_entity;entities=3;tail=")
        );
        let pairs =
            stored(&mock.run("/camera Alice target_block ~ ~1 ~"));
        assert_eq!(
            get(&pairs, "camera:alice"),
            Some("action=target_block;block=0,65,0")
        );
        assert!(!mock.run("/camera Alice clear extra").success);
        // Camerashake stop carries the shake it stopped.
        mock.snap.storage_data = vec![(
            BEDROCK_COMMAND_STORAGE.to_string(),
            vec![(
                "camerashake:alice".to_string(),
                "action=add;intensity=1;seconds=2;type=positional"
                    .to_string(),
            )],
        )];
        let pairs = stored(&mock.run("/camerashake stop Alice"));
        assert_eq!(
            get(&pairs, "camerashake:alice"),
            Some(
                "action=stop;previous=action=add;intensity=1;seconds=2;type=positional"
            )
        );
        // Fog re-push moves the key to the end (push order).
        mock.snap.storage_data = vec![(
            BEDROCK_COMMAND_STORAGE.to_string(),
            vec![
                (
                    "fog:alice:a".to_string(),
                    "minecraft:fog_default".to_string(),
                ),
                (
                    "fog:alice:b".to_string(),
                    "minecraft:fog_ocean".to_string(),
                ),
            ],
        )];
        let pairs =
            stored(&mock.run("/fog Alice push minecraft:fog_default a"));
        let fog_keys: Vec<&str> = pairs
            .iter()
            .map(|(k, _)| k.as_str())
            .filter(|k| k.starts_with("fog:"))
            .collect();
        assert_eq!(fog_keys, vec!["fog:alice:b", "fog:alice:a"]);
        // HUD reset is recorded, not deleted/collapsed to show.
        let pairs = stored(&mock.run("/hud Alice reset hotbar"));
        assert_eq!(get(&pairs, "hud:alice:hotbar"), Some("reset"));
        mock.snap.storage_data = vec![(
            BEDROCK_COMMAND_STORAGE.to_string(),
            vec![("hud:alice:hotbar".to_string(), "hide".to_string())],
        )];
        let pairs = stored(&mock.run("/hud Alice reset"));
        assert_eq!(get(&pairs, "hud:alice:all"), Some("reset"));
        assert_eq!(get(&pairs, "hud:alice:hotbar"), None);
        // Playanimation fields are structured; extra args error.
        let pairs = stored(&mock.run(
            "/playanimation @e[type=zombie] animation.zombie.walk default 0.5",
        ));
        assert_eq!(
            get(&pairs, "playanimation:3"),
            Some(
                "animation=animation.zombie.walk;next_state=default;blend_out=0.5;stop=;controller="
            )
        );
        assert!(!mock
            .run("/playanimation @e[type=zombie] a b 1 c d e")
            .success);
        // No-op production arms must not claim success.
        for line in [
            "/debug start",
            "/timings on",
            "/timings off",
            "/timings reset",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // /random named sequences are live state: draw advances the
        // stream (write-back effect), reset restarts it.
        let drawn = mock.run("/random value 1..1000000 minecraft:seq");
        assert!(drawn.success, "{:?}", drawn.messages);
        assert!(drawn
            .effects
            .iter()
            .any(|e| matches!(e, Effect::RandomSequences(_))));
        let reset = mock.run("/random reset minecraft:seq");
        assert!(reset.success, "{:?}", reset.messages);
        assert!(reset
            .effects
            .iter()
            .any(|e| matches!(e, Effect::RandomSequences(_))));
        assert!(mock.run("/random reset * 7 false false").success);
        assert!(mock.run("/debug report").success);
        assert!(mock.run("/timings report").success);
        assert_eq!(
            implementation_status("random"),
            ImplementationStatus::Partial
        );
        // Attribute modifier: unknown operation errors instead
        // of a silent no-change success.
        assert!(!mock
            .run("/attribute Alice minecraft:movement_speed modifier add m 1 bogus_op")
            .success);
        // Item modify: custom_name alone is not applied; with
        // count, count applies and custom_name is disclosed.
        let r = mock.run(
            "/item modify entity Alice hotbar.0 custom_name x",
        );
        assert!(!r.success, "{:?}", r.messages);
        let r = mock.run(
            "/item modify entity Alice hotbar.0 count 3 custom_name x",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(r
            .messages
            .iter()
            .any(|(_, m)| m.contains("custom_name was not applied")));
        assert!(r.effects.iter().any(|e| matches!(
            e,
            Effect::ModifyItem { count: Some(3), .. }
        )));
        // Inline SNBT modifier: decoded by velors-command
        // codec, its set_count is the applied count; an
        // invalid inline modifier emits no effect.
        let r = mock.run(
            "/item modify entity Alice hotbar.0 {type:\"set_count\",count:7}",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(r.effects.iter().any(|e| matches!(
            e,
            Effect::ModifyItem { count: Some(7), .. }
        )));
        let r = mock.run(
            "/item modify entity Alice hotbar.0 {type:\"set_count\"}",
        );
        assert!(!r.success, "{:?}", r.messages);
        assert!(r.effects.is_empty(), "{:?}", r.effects);
        // Inline loot table: decoded by velors-command codec, its
        // item entries are the given stacks; an invalid inline
        // table emits no effect.
        let r = mock.run(
            "/loot give Alice loot {pools:[{entries:[{type:\"minecraft:item\",name:\"minecraft:diamond\",functions:[{type:\"set_count\",count:3}]}]}]}",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(r.effects.iter().any(|e| matches!(
            e,
            Effect::Give { stack, .. } if stack.count == 3
        )));
        let r = mock.run("/loot give Alice loot {pools:[]} junk");
        assert!(!r.success, "{:?}", r.messages);
        assert!(r.effects.is_empty(), "{:?}", r.effects);
        // Execute predicate / place feature: inline values are
        // codec-decoded before any effect; invalid values report
        // the codec error, valid ones the honest not-supported one.
        let r = mock.run(
            "/execute if predicate {type:\"minecraft:all_of\"} run say hi",
        );
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        assert!(
            r.messages.iter().any(|(_, m)| m.contains("Invalid predicate")),
            "{:?}",
            r.messages
        );
        let r = mock.run(
            "/execute if predicate {type:\"minecraft:random_chance\",chance:0.5} run say hi",
        );
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        assert!(
            r.messages
                .iter()
                .any(|(_, m)| m.contains("predicate evaluation is not supported")),
            "{:?}",
            r.messages
        );
        // (A bogus inline feature is already rejected by the
        // tree_world syntax gate, which codec-decodes it too.)
        let r = mock.run("/place feature {type:\"minecraft:bogus\"}");
        assert!(!r.success, "{:?}", r.messages);
        let r = mock.run("/place feature {type:\"minecraft:no_op\"}");
        assert!(!r.success, "{:?}", r.messages);
        assert!(
            r.messages
                .iter()
                .any(|(_, m)| m.contains("not materialised")),
            "{:?}",
            r.messages
        );
        // Advancement everything: grant errors (no catalog),
        // revoke expands to the stored names.
        assert!(!mock
            .run("/advancement grant Alice everything")
            .success);
        mock.snap.players[0].advancements =
            vec!["story/root".into(), "story/mine_stone".into()];
        let r = mock.run("/advancement revoke Alice everything");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects.len(), 2);
        assert!(r.effects.iter().all(|e| matches!(
            e,
            Effect::Advancement { name, .. } if name != "everything"
        )));
        // Data Health on a mob is not wired through SetHealth.
        let r = mock.run(
            "/data merge entity @e[type=zombie] {Health:5}",
        );
        assert!(!r.success, "{:?}", r.messages);
        // SNBT-parsed /data compounds: quoted commas survive,
        // malformed NBT errors instead of being split-scanned.
        let r = mock.run(
            "/data merge storage test:store {greeting:\"hi, there\",count:3}",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::DataStorage { pairs, .. }
                if pairs.contains(&("greeting".to_string(), "hi, there".to_string()))
                    && pairs.contains(&("count".to_string(), "3".to_string()))
        ));
        assert!(!mock
            .run("/data merge storage test:store {count:}")
            .success);
        // Modify shape: <path> set value <tag> parses the tag
        // through snbt (quoted comma survives, string stores
        // bare); an empty merge and an unwired from-source
        // error instead of storing literal command text.
        let r = mock.run(
            "/data modify storage test:store greeting set value \"hi, there\"",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::DataStorage { pairs, .. }
                if pairs == &vec![("greeting".to_string(), "hi, there".to_string())]
        ));
        assert!(!mock
            .run("/data merge storage test:store {}")
            .success);
        assert!(!mock
            .run("/data modify storage test:store x set from storage other:store y")
            .success);
        let r = mock.run(
            "/data modify entity @e[type=zombie] CustomName set value \"Bob, Jr.\"",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::DataEntity { field, value, .. }
                if field == "CustomName" && value.as_deref() == Some("Bob, Jr.")
        ));
        let r = mock.run(
            "/data merge entity @e[type=zombie] {CustomName:\"Bob, Jr.\"}",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(matches!(
            &r.effects[0],
            Effect::DataEntity { field, value, .. }
                if field == "CustomName" && value.as_deref() == Some("Bob, Jr.")
        ));
        // Bossbar color/style reach the server as bytes (its
        // Set arm parses u8; names silently no-opped).
        mock.snap.bossbars = vec![Bossbar {
            id: "bar".into(),
            name: "Bar".into(),
            value: 0,
            max: 100,
            color: 5,
            overlay: 0,
            visible: true,
            players: Vec::new(),
        }];
        let r = mock.run("/bossbar set bar color red");
        assert!(matches!(
            &r.effects[0],
            Effect::Bossbar(BossbarEffect::Set { option, value, .. })
                if option == "color" && value == "2"
        ));
        let r = mock.run("/bossbar set bar style notched_10");
        assert!(matches!(
            &r.effects[0],
            Effect::Bossbar(BossbarEffect::Set { option, value, .. })
                if option == "style" && value == "2"
        ));
        let r = mock.run("/bossbar set bar players Alice Bob");
        assert!(matches!(
            &r.effects[0],
            Effect::Bossbar(BossbarEffect::Set { option, value, .. })
                if option == "players" && value == "Alice,Bob"
        ));
        // Viewer tokens resolve or the set fails: a nonexistent
        // plain name and an empty selector beside a valid name
        // used to claim success with a bogus/dropped viewer;
        // duplicates collapse and names canonicalize.
        assert!(!mock.run("/bossbar set bar players Alice Nobody").success);
        assert!(!mock
            .run("/bossbar set bar players @a[name=Nobody] Alice")
            .success);
        let r = mock.run("/bossbar set bar players alice Alice Bob");
        assert!(matches!(
            &r.effects[0],
            Effect::Bossbar(BossbarEffect::Set { option, value, .. })
                if option == "players" && value == "Alice,Bob"
        ));
        assert!(!mock.run("/bossbar set bar visible maybe").success);
        // Team join/leave are player-only in production.
        mock.snap.teams = vec![Team {
            name: "red".into(),
            display: "Red".into(),
            members: Vec::new(),
            prefix: String::new(),
            suffix: String::new(),
            color: "white".into(),
            friendly_fire: true,
        }];
        assert!(!mock
            .run("/team join red @e[type=zombie]")
            .success);
        let r = mock.run("/team join red @a");
        assert!(r.success, "{:?}", r.messages);
        // Weather duration / particle count are disclosed as
        // not applied, not silently dropped or claimed.
        let r = mock.run("/weather rain 100");
        assert!(r.success && r.messages[0].1.contains("duration not applied"));
        assert!(!mock.run("/weather rain bogus").success);
        let r = mock.run("/particle minecraft:heart_particle ~ ~1 ~ 5");
        assert!(r.success && r.messages[0].1.contains("count not applied"));
        assert!(!mock
            .run("/particle minecraft:heart_particle ~ ~1 ~ bogus")
            .success);
        // Bedrock form <particle> <position> runs live with
        // one packet; a Molang variable tail (single- or
        // multi-token) and trailing junk after the legacy
        // count are honest errors with no effects, never a
        // silently dropped tail or a bad-count misparse.
        let r = mock.run("/particle minecraft:heart_particle ~ ~1 ~");
        assert!(
            r.success
                && matches!(&r.effects[0], Effect::Particle { count: 1, .. }),
            "{:?}",
            r.messages
        );
        for line in [
            "/particle minecraft:heart_particle ~ ~1 ~ variable.particle_random_1=0.5",
            "/particle minecraft:heart_particle ~ ~1 ~ variable.a=1 variable.b=2",
            "/particle minecraft:heart_particle ~ ~1 ~ 5 junk",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("Molang variables are not implemented"),
                "{}: {:?}",
                line,
                r.messages
            );
        }
        // Profiling start/unknown actions must not claim a
        // session or a report; stop/report disclose none ran.
        for line in [
            "/jfr start",
            "/perf start",
            "/jfr bogus",
            "/perf bogus",
            "/timings paste",
            "/timings merged",
            "/timings bogus",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        for line in ["/jfr stop", "/perf report", "/jfr", "/perf"] {
            let r = mock.run(line);
            assert!(
                r.success
                    && r.messages[0]
                        .1
                        .contains("no profiling session was running"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // Plugin counts are not in the snapshot: never invent 0.
        for line in [
            "/plugins",
            "/version someplugin",
            "/paper dumpplugins",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.messages[0].1.contains("not in")
                    && !r.messages[0].1.contains("Plugins (0)"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        let r = mock.run("/paper mobcaps");
        assert!(
            r.success && r.messages[0].1.contains("not exposed"),
            "{:?}",
            r.messages
        );
        // Whitelist reload wires through Effect::Reload (the
        // Whitelist arm has no reload case); duplicates fail.
        let r = mock.run("/whitelist reload");
        assert!(
            r.success && r.effects == vec![Effect::Reload],
            "{:?}",
            r.messages
        );
        let r = mock.run("/whitelist add Carol");
        assert!(r.success, "{:?}", r.messages);
        apply_whitelist(&mut mock, &r);
        assert!(!mock.run("/whitelist add Carol").success);
        assert!(!mock.run("/allowlist add Carol").success);
        // No-change admin/tag/schedule claims fail honestly.
        assert!(!mock.run("/op Alice").success); // already op
        assert!(!mock.run("/deop Bob").success); // not op
        assert!(!mock.run("/permission Alice operator").success);
        assert!(!mock.run("/permission Bob member").success);
        assert!(!mock.run("/banlist bogus").success);
        assert!(!mock.run("/schedule clear nosuchfn").success);
        assert!(mock.run("/tag Alice add foo").success);
        // Snapshot tags do not include the just-added tag, so
        // remove is the no-change form here.
        assert!(!mock.run("/tag Alice remove foo").success);
        // xp unknown action/type used to fall through to
        // add/points while claiming the typed words.
        assert!(!mock.run("/xp bogus Bob 5").success);
        assert!(!mock.run("/xp add Bob 5 bogus").success);
        // Bedrock /xp <amount>[L] [player] (Microsoft Learn;
        // plan-xp step 5) used to die as "Unknown xp
        // action: 100". Bob: level 16 (352) + 21 of the
        // 42 points to 17 = half a bar.
        mock.snap.players[1].xp_total = 373;
        let r = mock.run("/xp 100 Bob");
        assert_eq!(
            r.effects,
            vec![Effect::SetXp { target: 2, total: 473 }],
            "{:?}",
            r.messages
        );
        // No player = the executor (Alice, id 1, 0 XP).
        let r = mock.run("/xp 7");
        assert_eq!(r.effects, vec![Effect::SetXp { target: 1, total: 7 }]);
        // Level changes scale the bar progress instead of
        // discarding it: +1L -> 394 + half of 47 = 417,
        // -1L -> 315 + half of 37 = 333. The Java levels
        // form shares the same semantics.
        let r = mock.run("/xp 1L Bob");
        assert_eq!(
            r.effects,
            vec![Effect::SetXp { target: 2, total: 417 }],
            "{:?}",
            r.messages
        );
        let r = mock.run("/xp add Bob 1 levels");
        assert_eq!(r.effects, vec![Effect::SetXp { target: 2, total: 417 }]);
        let r = mock.run("/xp -1L Bob");
        assert_eq!(r.effects, vec![Effect::SetXp { target: 2, total: 333 }]);
        // Negative points fail in Bedrock; trailing junk
        // and out-of-i32 amounts apply nothing.
        let r = mock.run("/xp -5 Bob");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0].1.contains("negative experience points"),
            "{:?}",
            r.messages
        );
        let r = mock.run("/xp 5L Bob extra");
        assert!(!r.success && r.effects.is_empty());
        assert!(!mock.run("/xp 9999999999 Bob").success);
        // Totals cap at the level-24791 attribute maximum,
        // disclosed instead of overflowing the curve.
        let r = mock.run("/xp add Bob 9999999999 points");
        assert!(
            r.success && r.messages[0].1.contains("capped at"),
            "{:?}",
            r.messages
        );
        assert_eq!(
            r.effects,
            vec![Effect::SetXp {
                target: 2,
                total: packets::xp_total_for_level(24791)
            }]
        );
        mock.snap.players[1].xp_total = 0;
        // A non-player executor gets no phantom default
        // target from the Bedrock form.
        mock.snap.sender_id = 999;
        let r = mock.run("/xp 7");
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        mock.snap.sender_id = 1;
        // Attribute modifier value get must not report the
        // attribute value as the modifier amount.
        mock.snap.players[0].attr_modifiers = vec!["m1".into()];
        let r = mock.run(
            "/attribute Alice movement_speed modifier value get m1",
        );
        assert!(
            !r.success && r.messages[0].1.contains("not in the command snapshot"),
            "{:?}",
            r.messages
        );
        assert!(!mock
            .run("/attribute Alice movement_speed modifier value get nosuch")
            .success);
        assert!(!mock
            .run("/attribute Alice movement_speed get bogus")
            .success);
        // Playsound: unknown target must not fall back to the
        // sender; source/minimumVolume are disclosed, bad
        // volume/pitch fail instead of defaulting.
        assert!(!mock.run("/playsound random.pop master Nobody").success);
        assert!(!mock
            .run("/playsound random.pop master Bob ~ ~ ~ bogus")
            .success);
        let r = mock.run("/playsound random.pop master Bob ~ ~ ~ 1 1 0.5");
        assert!(
            r.success
                && r.messages[0].1.contains("source master not applied")
                && r.messages[0].1.contains("minimumVolume not applied"),
            "{:?}",
            r.messages
        );
        // Bedrock form (no Java source): player, position,
        // volume, pitch, minimumVolume all parse in the
        // advertised positions; minimumVolume alone is
        // disclosed as not applied, with no source note.
        let r = mock.run("/playsound random.pop Bob ~ ~ ~ 0.5 2 0.25");
        assert!(
            r.success
                && r.messages[0].1.contains("minimumVolume not applied")
                && !r.messages[0].1.contains("source"),
            "{:?}",
            r.messages
        );
        assert!(matches!(
            &r.effects[0],
            Effect::PlaySound { volume, pitch, .. }
                if *volume == 0.5 && *pitch == 2.0
        ));
        assert!(!mock
            .run("/playsound random.pop Bob ~ ~ ~ 1 1 bogus")
            .success);
        // Stopsound by source refuses (no source channel):
        // stopping by name alone would stop sounds outside
        // the named source. No-source form stays live.
        let r = mock.run("/stopsound Bob master random.pop");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0]
                    .1
                    .contains("Stopping by source master is not implemented"),
            "{:?}",
            r.messages
        );
        assert!(mock.run("/stopsound Bob random.pop").success);
        assert!(!mock.run("/stopsound Bob master a b").success);
        // Spreadplayers respectTeams is disclosed, bad values fail.
        assert!(!mock
            .run("/spreadplayers 0 0 1 10 maybe Alice")
            .success);
        let r = mock.run("/spreadplayers 0 0 1 10 true Alice");
        assert!(
            r.success && r.messages[0].1.contains("respectTeams not applied"),
            "{:?}",
            r.messages
        );
        // Ride counts only real link changes.
        assert!(!mock.run("/ride Alice dismount").success);
        assert!(!mock
            .run("/ride @e[type=zombie] mount @e[type=zombie]")
            .success);
        let r = mock.run("/ride Alice mount @e[type=zombie]");
        assert!(
            r.success && r.messages[0].1.contains("Mounted 1 entity"),
            "{:?}",
            r.messages
        );
        // Silent-fallback honesty: bogus/extra arguments used
        // to be ignored, clamped, or replaced by a default
        // while the reply claimed success.
        for line in [
            "/tp Alice 10 64 10 bogus",
            "/tp Alice 10 64 10 0 bogus",
            "/tp Alice 10 64 10 0 0 extra",
            "/time query bogus",
            "/time set day extra",
            "/clear Alice stone bogus",
            "/clear Alice stone 0 bogus",
            "/clear Alice stone 0 -2",
            "/say",
            "/me",
            "/help 999",
            "/help give extra",
            "/spawnpoint Alice 10 64",
            "/spawnpoint Alice bogus 64 10",
            "/setworldspawn 10 64",
            "/setworldspawn bogus 64 10",
            "/gamemode creative Alice extra",
            "/kill @e[type=zombie] extra",
            "/difficulty hard extra",
            "/daylock true extra",
            "/testfor @a extra",
            "/testforblock 7 64 7 air bogus",
            "/list extra",
            "/ban-ip Carol",
            "/pardon Carol extra",
            "/banlist players extra",
            "/op Carol extra",
            "/whitelist on Alice",
            "/whitelist add Carol extra",
            "/defaultgamemode survival extra",
            "/setidletimeout 5 extra",
            "/setblock 1 64 1 stone bogusmode",
            "/setblock 1 64 1 stone strict",
            "/fill 0 64 0 1 64 1 stone bogusmode",
            "/fill 0 64 0 1 64 1 stone strict",
            "/fill 0 64 0 1 64 1 stone keep dirt",
            "/clone 0 64 0 1 64 1 5 64 5 bogusmode",
            "/clone 0 64 0 1 64 1 5 64 5 filtered",
            "/clone 0 64 0 1 64 1 0 64 0",
            "/fillbiome 0 64 0 1 64 1 plains extra",
            "/locate village bogus",
            "/locate village true extra",
            "/place structure village 10 64",
            "/place structure village bogus 64 10",
            "/damage @e[type=zombie] -1",
            "/damage @e[type=zombie] NaN",
            "/effect give Bob speed 10 1 maybe",
            "/effect give Bob speed 10 999",
            "/effect give Bob speed -5",
            "/effect clear Bob speed extra",
            "/enchant Alice sharpness 1 extra",
            "/xp query Alice extra",
            "/title Bob clear extra",
            "/title Bob times 1 2",
            "/title Bob times -1 2 3",
            "/playsound random.pop master Bob ~ ~ bogus",
            "/playsound random.pop master Bob ~ ~ ~ 1 1 bogus",
            "/particle minecraft:heart_particle ~ ~ bogus",
            "/particle minecraft:heart_particle ~ ~1 ~ 0",
            "/tag Alice list extra",
            "/tag Alice add foo extra",
            "/random value 1..10 seq extra",
            "/spectate @e[type=zombie] extra",
            "/spreadplayers 0 0 1 10 false Alice extra",
            "/ride Alice dismount extra",
            "/transfer example.com 0 Alice",
            "/transfer example.com 19132 25565",
            "/seed junk",
            "/stop now",
            "/save-all bogus",
            "/jfr report extra",
            "/debug report extra",
            "/timings report extra",
            "/spark tps extra",
            "/paper version extra",
            "/datapack list a b",
            "/schedule clear foo extra",
            "/tick query extra",
            "/tick rate NaN",
            "/tick rate 0",
            "/tick freeze extra",
            "/tick step -1",
        ] {
            let r = mock.run(line);
            assert!(!r.success, "{} -> {:?}", line, r.messages);
        }
        // Scope/truth-changing unapplied pieces refuse with
        // no effect instead of succeeding wider than asked:
        // clear-by-data would clear every variant, and
        // testforblock-by-data would report an unchecked
        // match. The 0 (base) and -1 (any data) forms stay live.
        let r = mock.run("/clear Alice stone 3 1");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0]
                    .1
                    .contains("refusing to clear every variant"),
            "{:?}",
            r.messages
        );
        assert!(mock.run("/clear Alice stone -1 1").success);
        assert!(mock.run("/clear Alice stone 0 1").success);
        assert!(!mock.run("/clear Alice stone -2 1").success);
        let r = mock.run("/testforblock 7 64 7 air 3");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0]
                    .1
                    .contains("refusing to report a match that was not checked"),
            "{:?}",
            r.messages
        );
        assert!(mock.run("/testforblock 7 64 7 air -1").success);
        assert!(mock.run("/testforblock 7 64 7 air 0").success);
        assert!(!mock.run("/testforblock 7 64 7 air -2").success);
        let r = mock.run("/locate village true");
        assert!(
            r.success && r.messages[0].1.contains("useNewChunksOnly=true not applied"),
            "{:?}",
            r.messages
        );
        // Clone force may overlap; normal may not (above).
        mock.blocks.insert((0, 64, 0), "minecraft:stone".into());
        assert!(mock.run("/clone 0 64 0 1 64 1 0 64 0 force").success);
        // Valid forms still work.
        assert!(mock.run("/tp Alice 10 64 10 90 0").success);
        assert!(mock.run("/time query day").success);
        assert!(mock.run("/save-all flush").success);
        assert!(mock.run("/tick rate 20").success);
        // Next honesty batch: bogus actions/counts/namespaces
        // and trailing junk that used to be ignored, clamped,
        // or defaulted while the reply claimed success.
        mock.snap.objectives = vec![
            Objective {
                name: "coins".into(),
                criteria: "dummy".into(),
                display: "coins".into(),
            },
            Objective {
                name: "trig".into(),
                criteria: "trigger".into(),
                display: "trig".into(),
            },
        ];
        mock.snap.scores = vec![("coins".into(), "Alice".into(), 10)];
        mock.snap.players[0].trigger_enabled = vec!["trig".into()];
        for line in [
            "/trigger trig bogus 5",
            "/trigger trig add 5 extra",
            "/item replace entity Alice hotbar.0 with stone bogus",
            "/item replace entity Alice hotbar.0 with stone 0",
            "/item replace entity Alice hotbar.0 with stone -2",
            "/item replace entity Alice hotbar.0 with stone 1 extra",
            "/xp set Bob -5",
            "/replaceitem entity Alice slot.armor.head 3 diamond_helmet 1",
            "/replaceitem entity Alice slot.hotbar 0 stone -1",
            "/summon foo:zombie",
            "/particle foo:heart_particle",
            "/spectate @a",
            "/playsound random.pop master Bob ~ ~ ~ -1",
            "/playsound random.pop master Bob ~ ~ ~ 1 -1",
            "/attribute Alice movement_speed get 1 extra",
            "/attribute Alice movement_speed get NaN",
            "/attribute Alice movement_speed base set NaN",
            "/attribute Alice movement_speed base set 1 extra",
            "/attribute Alice movement_speed modifier add m 1 add_value extra",
            "/attribute Alice movement_speed modifier remove m extra",
            "/advancement grant Alice story/root extra",
            "/advancement grant Alice story/root",
            "/advancement revoke Alice nosuchadv",
            "/advancement test Alice everything",
            "/datapack list vanilla",
            "/loot give Alice junk loot minecraft:chests/buried_treasure",
            "/loot give Alice loot minecraft:chests/buried_treasure extra",
            "/scoreboard objectives list extra",
            "/scoreboard objectives remove coins extra",
            "/scoreboard objectives setdisplay sidebar coins ascending extra",
            "/scoreboard players list Alice extra",
            "/scoreboard players get Alice coins extra",
            "/scoreboard players set Alice coins 5 extra",
            "/scoreboard players random Alice coins 1 5 extra",
            "/scoreboard players operation Alice coins /= Bob coins extra",
            "/scoreboard players operation Alice coins /= Bob coins",
            "/team list red extra",
            "/team leave Alice extra",
            "/team remove red extra",
            "/team empty red extra",
            "/team join red Alice extra",
            "/team modify red color boguscolor",
            "/bossbar list extra",
            "/bossbar remove bar extra",
            "/bossbar get bar value extra",
            "/bossbar set bar value -1",
            "/bossbar set bar max 0",
            "/worldborder get extra",
            "/worldborder set NaN",
            "/worldborder set 100 extra",
            "/worldborder center 0 0 extra",
            "/worldborder damage amount -1",
            "/worldborder warning time -1",
            // Center NaN/inf and the vanilla caps: center
            // had no bound (1e30 stored; 29999985 rounded
            // inside the cap through f32), size had no
            // upper bound (add overflowed it to inf), and
            // damage/warning accepted f64/i64 magnitudes
            // past vanilla's float/int arguments. The
            // border is still the default here, so add 1
            // and add -59999968 leave 1..=59999968.
            "/worldborder center NaN 0",
            "/worldborder center 0 ~NaN",
            "/worldborder center Infinity 0",
            "/worldborder center 1e30 0",
            "/worldborder center 29999985 0",
            "/worldborder center 0 -29999985",
            "/worldborder set 59999969",
            "/worldborder set 1e308",
            "/worldborder set 0",
            "/worldborder set -5",
            "/worldborder add 1",
            "/worldborder add -59999968",
            "/worldborder add 59999969",
            "/worldborder damage amount NaN",
            "/worldborder damage amount 1e308",
            "/worldborder damage buffer 3.5e38",
            "/worldborder warning distance 2147483648",
            "/worldborder warning time 2147483648",
            "/forceload query bogus",
            "/forceload query 0 0 extra",
            "/forceload add 0 0 16",
            "/forceload bogus 0 0",
        ] {
            let r = mock.run(line);
            assert!(!r.success, "{} -> {:?}", line, r.messages);
        }
        // Valid forms still work, and disclosed clamps/skips
        // are in the reply instead of silent.
        assert!(mock.run("/trigger trig add 5").success);
        assert!(mock
            .run("/item replace entity Alice hotbar.0 with stone 3")
            .success);
        let r = mock.run("/xp add Bob -999999 points");
        assert!(
            r.success && r.messages[0].1.contains("floored at 0"),
            "{:?}",
            r.messages
        );
        let r = mock.run("/enchant @a sharpness 1");
        assert!(
            r.success
                && r.messages[0].1.contains("for 1 player(s)")
                && r.messages[0].1.contains("skipped"),
            "{:?}",
            r.messages
        );
        assert!(mock.run("/summon zombie").success);
        assert!(mock.run("/bossbar set bar value 7").success);
        assert!(mock.run("/worldborder set 100").success);
        // Vanilla boundary values still succeed.
        assert!(mock
            .run("/worldborder center 29999984 -29999984")
            .success);
        assert!(mock.run("/worldborder center 0 0").success);
        assert!(mock.run("/worldborder set 59999968").success);
        assert!(mock.run("/worldborder add -59999967").success);
        assert!(mock
            .run("/worldborder warning distance 2147483647")
            .success);
        assert!(mock.run("/forceload query").success);
        assert_eq!(status_counts(), (44, 68, 5));
        for name in [
            "clear",
            "setblock",
            "fill",
            "clone",
            "testforblock",
            "weather",
            "particle",
            "playsound",
            "stopsound",
            "spreadplayers",
            "forceload",
            "xp",
            "title",
        ] {
            assert_eq!(
                implementation_status(name),
                ImplementationStatus::Partial,
                "{}",
                name
            );
        }
    }

    #[test]
    fn trailing_junk_never_stores_or_applies() {
        // Audit cluster: trailing junk used to be silently
        // ignored by these Bedrock/admin commands -- live ones
        // applied and claimed success, packet-only ones stored
        // state (stored-not-applied) as if the syntax were
        // valid. Same rule as /toggledownfall and /locate:
        // junk is a usage error with no effects at all, so
        // nothing is stored, granted, played, or compared.
        let mut mock = Mock::new();
        for line in [
            "/permission Bob operator junk",
            "/mobevent events_enabled true junk",
            "/music play music.game Alice 0.5 1 loop junk",
            "/music play music.game Alice 0.5 -1",
            "/music stop Alice junk",
            "/music volume 0.5 junk",
            "/testforblocks 0 64 0 0 64 0 1 64 1 all junk",
            "/fog Alice push minecraft:fog_default test junk",
            "/fog Alice pop test junk",
            "/inputpermission set Alice movement disabled junk",
            "/inputpermission query Alice movement junk",
            "/dialogue open @e[type=zombie] Alice scene junk",
            "/dialogue change @e[type=zombie] scene Alice junk",
            "/event entity @e[type=zombie] minecraft:as_adult junk",
            "/ability Alice mayfly true junk",
            "/changesetting allow-cheats true junk",
            "/setmaxplayers 10 junk",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?} {:?}",
                line,
                r.messages,
                r.effects
            );
        }
        // Valid forms are unchanged: live ones still succeed,
        // packet-only mutations stay stored-not-applied
        // (success:false with exactly the storage effect),
        // and read-only queries stay success:true.
        assert!(mock.run("/permission Bob operator").success);
        assert!(mock.run("/music play music.game Alice 0.5 1 loop").success);
        assert!(mock
            .run("/testforblocks 0 64 0 0 64 0 1 64 1 all")
            .success);
        for line in [
            "/mobevent events_enabled true",
            "/fog Alice push minecraft:fog_default test",
            "/inputpermission set Alice movement disabled",
            "/dialogue open @e[type=zombie] Alice scene",
            "/event entity @e[type=zombie] minecraft:as_adult",
            "/ability Alice mayfly true",
            "/changesetting allow-cheats true",
            "/setmaxplayers 10",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.len() == 1
                    && r.messages[0].1.contains("not applied yet"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        assert!(mock.run("/mobevent events_enabled").success);
        assert!(mock.run("/inputpermission query Alice movement").success);
        assert!(mock.run("/ability Alice mayfly").success);
    }

    #[test]
    fn wired_prepared_command_slices() {
        // The prepared velors-gameplay command slices
        // (difficulty / daylock / setmaxplayers floor /
        // toggled_stored) dispatched live, local duplicates
        // deleted: each reply/effect below comes through them.
        let mut mock = Mock::new();
        // /difficulty: level + display name from the slice;
        // junk is refused and never stored as Hard (the old
        // local catch-all arm did exactly that).
        let r = mock.run("/difficulty hard");
        assert!(
            r.success
                && r.messages[0].1.contains("Hard")
                && matches!(&r.effects[0],
                    Effect::SetDifficulty { difficulty: 3 }),
            "{:?}",
            r.messages
        );
        let r = mock.run("/difficulty bogus");
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        let r = mock.run("/difficulty");
        assert!(
            r.success && r.messages[0].1 == "The difficulty is Hard",
            "{:?}",
            r.messages
        );
        // /daylock: lock stores the inverted gamerule, query
        // and set replies use the slice's on/off word.
        let r = mock.run("/daylock true");
        assert!(
            r.success
                && r.messages[0].1 == "Day lock has been turned on"
                && matches!(&r.effects[0], Effect::SetGameRule { rule, value }
                    if rule == "dodaylightcycle"
                        && *value == GameRuleValue::Bool(false)),
            "{:?}",
            r.messages
        );
        let r = mock.run("/daylock");
        assert!(
            r.success && r.messages[0].1 == "Day lock is on",
            "{:?}",
            r.messages
        );
        let r = mock.run("/alwaysday false");
        assert!(
            r.success
                && r.messages[0].1 == "Day lock has been turned off"
                && matches!(&r.effects[0], Effect::SetGameRule { value, .. }
                    if *value == GameRuleValue::Bool(true)),
            "{:?}",
            r.messages
        );
        let r = mock.run("/daylock");
        assert!(
            r.success && r.messages[0].1 == "Day lock is off",
            "{:?}",
            r.messages
        );
        // /setmaxplayers: the slice's floor refuses below 1
        // with its exact reply and stores nothing.
        let r = mock.run("/setmaxplayers 0");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0].1 == "maxPlayers must be at least 1",
            "{:?}",
            r.messages
        );
        // toggled_stored: thunder and an unrecognized stored
        // weather both count as precipitation -> clear; clear
        // -> rain.
        for (stored, want) in
            [("thunder", "clear"), ("snow", "clear"), ("clear", "rain")]
        {
            mock.snap.weather = stored.into();
            let r = mock.run("/toggledownfall");
            assert!(
                r.success
                    && matches!(&r.effects[0],
                        Effect::SetWeather { weather, .. } if weather == want),
                "{stored} -> {:?}",
                r.messages
            );
        }
    }

    #[test]
    fn packet_only_stored_state_is_finite_and_coherent() {
        // Audit cluster after trailing junk: packet-only
        // mutations store validated state for a future
        // integrator, so the stored record itself must be
        // carryable and self-consistent -- still
        // stored-not-applied (success:false), never a guessed
        // packet. Two holes: non-finite doubles passed
        // `n >= 0.0` and were stored verbatim (camera fade,
        // camerashake, playanimation blend), and hud
        // hide/show-all left stale per-element records
        // contradicting the all record (reset-all already
        // cleared them).
        let mut mock = Mock::new();
        for line in [
            "/camera Alice fade time Infinity 0 0 color 0 0 0",
            "/camera Alice fade time 1e999 0 0 color 0 0 0",
            "/camera Alice fade time 0 NaN 0 color 0 0 0",
            "/camerashake add Alice Infinity 2",
            "/camerashake add Alice 1 1e999",
            "/playanimation @e[type=zombie] animation.zombie.walk default Infinity",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?} {:?}",
                line,
                r.messages,
                r.effects
            );
        }
        // Finite forms are unchanged: stored-not-applied with
        // exactly the storage effect.
        for line in [
            "/camera Alice fade time 1 2 3 color 0 0 0",
            "/camerashake add Alice 1 2 positional",
            "/playanimation @e[type=zombie] animation.zombie.walk default 0.5",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.len() == 1
                    && r.messages[0].1.contains("not applied yet"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // Stored pairs of the single DataStorage effect.
        fn pairs(r: &CommandResult) -> Vec<(String, String)> {
            assert!(!r.success, "{:?}", r.messages);
            assert_eq!(r.effects.len(), 1, "{:?}", r.effects);
            match &r.effects[0] {
                Effect::DataStorage { pairs, .. } => pairs.clone(),
                other => panic!("expected DataStorage, got {:?}", other),
            }
        }
        fn get<'a>(
            pairs: &'a [(String, String)],
            key: &str,
        ) -> Option<&'a str> {
            pairs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        }
        // Apply DataStorage effects the way server.rs does
        // (wholesale replace, fed back in the next snapshot);
        // without it each run starts from the pre-command
        // snapshot and the stored fog/hud records vanish --
        // a harness bug, not production (same pattern as
        // bedrock_bh171_commands_live_and_honest's apply).
        fn apply(mock: &mut Mock, result: &CommandResult) {
            for effect in &result.effects {
                if let Effect::DataStorage {
                    storage_id,
                    pairs,
                    ..
                } = effect
                {
                    if let Some(entry) = mock
                        .snap
                        .storage_data
                        .iter_mut()
                        .find(|(id, _)| id == storage_id)
                    {
                        entry.1 = pairs.clone();
                    } else {
                        mock.snap
                            .storage_data
                            .push((storage_id.clone(), pairs.clone()));
                    }
                }
            }
        }
        // Per-element records, then hide-all: the all record
        // supersedes them, unrelated stored state survives.
        let r = mock.run("/fog Alice push minecraft:fog_default keep");
        apply(&mut mock, &r);
        let r = mock.run("/hud Alice show hotbar");
        apply(&mut mock, &r);
        let r = mock.run("/hud Alice show health");
        apply(&mut mock, &r);
        let r = mock.run("/hud Alice hide");
        let stored = pairs(&r);
        apply(&mut mock, &r);
        assert_eq!(get(&stored, "hud:alice:all"), Some("hide"));
        assert_eq!(get(&stored, "hud:alice:hotbar"), None);
        assert_eq!(get(&stored, "hud:alice:health"), None);
        assert_eq!(
            get(&stored, "fog:alice:keep"),
            Some("minecraft:fog_default")
        );
        // Show-all likewise; a later per-element record is
        // appended after the all record (pair order = recency
        // for the integrator), not merged into it.
        let r = mock.run("/hud Alice hide hotbar");
        apply(&mut mock, &r);
        let r = mock.run("/hud Alice show");
        let stored = pairs(&r);
        apply(&mut mock, &r);
        assert_eq!(get(&stored, "hud:alice:all"), Some("show"));
        assert_eq!(get(&stored, "hud:alice:hotbar"), None);
        let r = mock.run("/hud Alice hide hotbar");
        let stored = pairs(&r);
        apply(&mut mock, &r);
        assert_eq!(get(&stored, "hud:alice:all"), Some("show"));
        assert_eq!(get(&stored, "hud:alice:hotbar"), Some("hide"));
        let all_at = stored
            .iter()
            .position(|(k, _)| k == "hud:alice:all")
            .expect("all record present");
        let hotbar_at = stored
            .iter()
            .position(|(k, _)| k == "hud:alice:hotbar")
            .expect("hotbar record present");
        assert!(all_at < hotbar_at, "{:?}", stored);
        // Reset-all keeps its distinct recorded visibility.
        let stored = pairs(&mock.run("/hud Alice reset"));
        assert_eq!(get(&stored, "hud:alice:all"), Some("reset"));
        assert_eq!(get(&stored, "hud:alice:hotbar"), None);
    }

    #[test]
    fn non_finite_coordinates_and_biome_155() {
        // java_parse_double accepts NaN/Infinity and 1e999
        // overflows to inf, so coordinates used to resolve to
        // inf/NaN positions: /tp teleported there, /setblock
        // saturated the block cast to i32::MAX -- both
        // claiming success. A finite f64 past f32 range
        // (1e300) overflowed the same way. The ^local path
        // bypassed parse_coord entirely.
        assert_eq!(velors_command::args::bedrock_coord("Infinity", 0.0), None);
        assert_eq!(velors_command::args::bedrock_coord("NaN", 0.0), None);
        assert_eq!(velors_command::args::bedrock_coord("~1e999", 0.0), None);
        assert_eq!(velors_command::args::bedrock_coord("1e300", 0.0), None);
        assert_eq!(velors_command::args::bedrock_coord("~2.5", 10.0), Some(12.5));
        let mut mock = Mock::new();
        for line in [
            "/tp Alice Infinity 64 0",
            "/tp Alice 0 NaN 0",
            "/tp Alice ~1e999 64 0",
            "/tp Alice ^Infinity ^ ^",
            "/tp Alice ^ ^NaN ^",
            "/setblock Infinity 64 0 stone",
            "/setblock 1e300 64 0 stone",
            "/spawnpoint Alice Infinity 64 0",
            "/particle minecraft:heart_particle Infinity 64 0",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?} {:?}",
                line,
                r.messages,
                r.effects
            );
        }
        // Valid forms are unchanged.
        assert!(mock.run("/tp Alice 10 64 10").success);
        assert!(mock.run("/tp Alice ^ ^ ^2").success);
        assert!(mock.run("/setblock 1 64 1 stone").success);
        // Id 155 is `birch_forest_mutated` in the Bedrock
        // definition table BIOME_NAMES re-exports (the
        // advertised Biome enum carries that spelling);
        // the Java alias `old_growth_birch_forest` must
        // still resolve for /fillbiome + /locate biome
        // to the biome generation produces.
        assert!(BIOME_NAMES.contains(&(155, "birch_forest_mutated")));
        let r = mock.run("/fillbiome 0 64 0 0 64 0 old_growth_birch_forest");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(r.effects.len(), 1, "{:?}", r.effects);
        match &r.effects[0] {
            Effect::FillBiome { biome_id, .. } => {
                assert_eq!(*biome_id, 155)
            }
            other => panic!("expected FillBiome, got {:?}", other),
        }
        // Known biome, just absent from the mock world:
        // "could not find", never "unknown biome".
        let r = mock.run("/locate biome old_growth_birch_forest");
        assert!(
            !r.success
                && r.messages[0].1.contains("Could not find biome"),
            "{:?}",
            r.messages
        );
    }

    #[test]
    fn fillbiome_validates_name_id_against_registry_owner() {
        // Every accepted spelling must emit the biome_params
        // definition owner's canonical (id, Bedrock
        // definition name) pair -- including `biome_name`,
        // kept for the server audit log -- and
        // foreign/repeated namespaces or unknown names must
        // fail with no effect. Previously resolution ran
        // through the former Java-named table, so
        // `extreme_hills_mutated` emitted id 20 instead of
        // 131 and `hell`/`soulsand_valley` were unknown.
        let mut mock = Mock::new();
        for (input, want_id, want_name) in [
            ("plains", 1, "plains"),
            ("minecraft:plains", 1, "plains"),
            ("MINECRAFT:Plains", 1, "plains"),
            ("snowy_plains", 12, "ice_plains"),
            ("ice_plains", 12, "ice_plains"),
            ("minecraft:ice_plains", 12, "ice_plains"),
            ("extreme_hills", 3, "extreme_hills"),
            ("windswept_hills", 3, "extreme_hills"),
            ("jungle_edge", 23, "jungle_edge"),
            ("sparse_jungle", 23, "jungle_edge"),
            ("old_growth_birch_forest", 155, "birch_forest_mutated"),
            ("birch_forest_mutated", 155, "birch_forest_mutated"),
            ("nether_wastes", 8, "hell"),
            ("hell", 8, "hell"),
            ("minecraft:hell", 8, "hell"),
            ("soulsand_valley", 178, "soulsand_valley"),
            ("soul_sand_valley", 178, "soulsand_valley"),
            ("extreme_hills_mutated", 131, "extreme_hills_mutated"),
            ("windswept_gravelly_hills", 131, "extreme_hills_mutated"),
            ("extreme_hills_edge", 20, "extreme_hills_edge"),
            ("the_end", 9, "the_end"),
            ("redwood_taiga", 32, "mega_taiga"),
            ("minecraft:redwood_taiga", 32, "mega_taiga"),
        ] {
            let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {}", input));
            assert!(r.success, "{} -> {:?}", input, r.messages);
            assert_eq!(r.effects.len(), 1, "{} -> {:?}", input, r.effects);
            match &r.effects[0] {
                Effect::FillBiome {
                    biome_id,
                    biome_name,
                    ..
                } => {
                    assert_eq!((*biome_id, biome_name.as_str()), (want_id, want_name), "{}", input);
                    assert!(
                        crate::biome_params::BEDROCK_DEFINITION_BIOMES
                            .contains(&(*biome_id, biome_name.as_str())),
                        "{} emitted non-definition pair ({}, {})",
                        input,
                        biome_id,
                        biome_name
                    );
                }
                other => panic!("{}: expected FillBiome, got {:?}", input, other),
            }
        }
        for input in [
            "foo:plains",
            "minecraft:minecraft:plains",
            ":plains",
            "minecraft:",
            "plains:extra",
            "unknown_biome",
            "1",
        ] {
            let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {}", input));
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("Unknown biome"),
                "{} -> {:?} {:?}",
                input,
                r.messages,
                r.effects
            );
        }
    }

    #[test]
    fn biome_name_resolution_follows_biome_params_definition_table() {
        // The shared /fillbiome + /locate biome resolver is
        // exactly biome_params: every shipped definition
        // identifier (bare and one-prefix) resolves to its
        // own (id, name), and every Java alias resolves to
        // the same id under the Bedrock definition name.
        for (id, name) in crate::biome_params::BEDROCK_DEFINITION_BIOMES {
            assert_eq!(resolve_biome_name(name), Some((*id, *name)), "{name}");
            assert_eq!(
                resolve_biome_name(&format!("minecraft:{name}")),
                Some((*id, *name)),
                "minecraft:{name}"
            );
        }
        for (alias, id) in crate::biome_params::JAVA_BIOME_ALIASES {
            let canonical =
                crate::biome_params::bedrock_definition_name(*id)
                    .expect("alias targets a definition id");
            assert_eq!(
                resolve_biome_name(alias),
                Some((*id, canonical)),
                "{alias}"
            );
            assert_eq!(
                resolve_biome_name(&format!("minecraft:{alias}")),
                Some((*id, canonical)),
                "minecraft:{alias}"
            );
        }
        // The conflation this fixes, pinned: mutated is
        // 131 under both spellings, 20 is the edge biome
        // alone; the Bedrock nether spellings resolve.
        assert_eq!(
            resolve_biome_name("extreme_hills_mutated"),
            Some((131, "extreme_hills_mutated"))
        );
        assert_eq!(
            resolve_biome_name("windswept_gravelly_hills"),
            Some((131, "extreme_hills_mutated"))
        );
        assert_eq!(
            resolve_biome_name("extreme_hills_edge"),
            Some((20, "extreme_hills_edge"))
        );
        assert_eq!(resolve_biome_name("hell"), Some((8, "hell")));
        assert_eq!(resolve_biome_name("nether_wastes"), Some((8, "hell")));
        assert_eq!(
            resolve_biome_name("soulsand_valley"),
            Some((178, "soulsand_valley"))
        );
        assert_eq!(
            resolve_biome_name("soul_sand_valley"),
            Some((178, "soulsand_valley"))
        );
        assert_eq!(
            resolve_biome_name("MINECRAFT:Hell"),
            Some((8, "hell"))
        );
        // Legacy alias: old-growth pine 32, not spruce 160.
        assert_eq!(
            resolve_biome_name("redwood_taiga"),
            Some((32, "mega_taiga"))
        );
        assert_eq!(
            resolve_biome_name("minecraft:redwood_taiga"),
            Some((32, "mega_taiga"))
        );
        for raw in [
            "",
            "minecraft:",
            "foo:hell",
            "minecraft:minecraft:hell",
            "hell:extra",
            "unknown_biome",
        ] {
            assert_eq!(resolve_biome_name(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn locate_biome_resolves_biome_params_aliases_by_id() {
        let mut mock = Mock::new();
        // Production `biome_at` reports Bedrock definition
        // spellings (see cmd_locate) and the mock can
        // report either spelling, so cross-spelling
        // matches must work by resolved id, and replies
        // name the Bedrock definition.
        for (reported, query, canonical) in [
            ("nether_wastes", "hell", "hell"),
            ("hell", "nether_wastes", "hell"),
            ("soul_sand_valley", "soulsand_valley", "soulsand_valley"),
            ("soulsand_valley", "soul_sand_valley", "soulsand_valley"),
            ("snowy_plains", "ice_plains", "ice_plains"),
            ("extreme_hills_mutated", "windswept_gravelly_hills", "extreme_hills_mutated"),
            ("mega_taiga", "redwood_taiga", "mega_taiga"),
            // 155 both spellings, both reported directions:
            // definition `birch_forest_mutated` and Java
            // alias `old_growth_birch_forest` are one biome.
            ("birch_forest_mutated", "old_growth_birch_forest", "birch_forest_mutated"),
            ("old_growth_birch_forest", "birch_forest_mutated", "birch_forest_mutated"),
            ("old_growth_birch_forest", "minecraft:old_growth_birch_forest", "birch_forest_mutated"),
            // 32: legacy `redwood_taiga` reported or typed
            // is `mega_taiga`, never 160 mutated.
            ("redwood_taiga", "mega_taiga", "mega_taiga"),
            ("redwood_taiga", "minecraft:redwood_taiga", "mega_taiga"),
            // 131 reported under its Java alias matches the
            // definition spelling; 20 edge matches only
            // itself (non-conflation rows below).
            ("windswept_gravelly_hills", "extreme_hills_mutated", "extreme_hills_mutated"),
            ("extreme_hills_edge", "extreme_hills_edge", "extreme_hills_edge"),
            // A namespaced reported name resolves too.
            ("minecraft:hell", "nether_wastes", "hell"),
        ] {
            mock.biome = reported.into();
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(r.success, "{reported}/{query} -> {:?}", r.messages);
            assert!(
                r.messages[0]
                    .1
                    .contains(&format!("minecraft:{canonical}")),
                "{reported}/{query} -> {:?}",
                r.messages
            );
        }
        // Known biome, absent from the mock world (plains):
        // "could not find" under the canonical name, never
        // "unknown" -- including the spellings that used
        // to be rejected or conflated with 20.
        mock.biome = "plains".into();
        for (query, canonical) in [
            ("hell", "hell"),
            ("soulsand_valley", "soulsand_valley"),
            ("extreme_hills_mutated", "extreme_hills_mutated"),
            ("windswept_gravelly_hills", "extreme_hills_mutated"),
            ("extreme_hills_edge", "extreme_hills_edge"),
            ("redwood_taiga", "mega_taiga"),
        ] {
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(
                !r.success
                    && r.messages[0].1.contains(&format!(
                        "Could not find biome {canonical} nearby"
                    )),
                "{query} -> {:?}",
                r.messages
            );
        }
        for query in [
            "foo:plains",
            "minecraft:minecraft:plains",
            "unknown_biome",
        ] {
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(
                !r.success && r.messages[0].1.contains("Unknown biome"),
                "{query} -> {:?}",
                r.messages
            );
        }
    }

    #[test]
    fn locate_biome_redwood_hell_alias_vs_definition_pin() {
        // Alias-vs-definition pin for the two spellings
        // most easily conflated in `/locate biome`:
        // `hell` (8) and `mega_taiga` (32) are shipped
        // Bedrock definitions; `nether_wastes` and legacy
        // `redwood_taiga` are aliases only, never
        // definitions, and resolve to those ids/names --
        // `redwood_taiga` is 32, never 160
        // (`redwood_taiga_mutated`, itself a definition).
        let defs = crate::biome_params::BEDROCK_DEFINITION_BIOMES;
        let aliases = crate::biome_params::JAVA_BIOME_ALIASES;
        assert!(defs.contains(&(8, "hell")));
        assert!(defs.contains(&(32, "mega_taiga")));
        assert!(defs.contains(&(160, "redwood_taiga_mutated")));
        for alias_only in ["nether_wastes", "redwood_taiga"] {
            assert!(
                defs.iter().all(|(_, n)| *n != alias_only),
                "{alias_only} must not be a definition"
            );
        }
        assert!(aliases.contains(&("nether_wastes", 8)));
        assert!(aliases.contains(&("redwood_taiga", 32)));
        for definition_only in ["hell", "mega_taiga"] {
            assert!(
                aliases.iter().all(|(a, _)| *a != definition_only),
                "{definition_only} must not be an alias"
            );
        }
        for (query, want) in [
            ("hell", (8, "hell")),
            ("minecraft:hell", (8, "hell")),
            ("nether_wastes", (8, "hell")),
            ("minecraft:nether_wastes", (8, "hell")),
            ("mega_taiga", (32, "mega_taiga")),
            ("minecraft:mega_taiga", (32, "mega_taiga")),
            ("redwood_taiga", (32, "mega_taiga")),
            ("minecraft:redwood_taiga", (32, "mega_taiga")),
        ] {
            assert_eq!(resolve_biome_name(query), Some(want), "{query}");
        }
        assert_ne!(
            resolve_biome_name("redwood_taiga").unwrap().0,
            resolve_biome_name("redwood_taiga_mutated").unwrap().0
        );
        // Command level: either vocabulary on either side
        // (reported by `biome_at`, typed in the query)
        // locates by id and replies with the definition.
        let mut mock = Mock::new();
        for (reported, query, canonical) in [
            ("hell", "minecraft:nether_wastes", "hell"),
            ("nether_wastes", "minecraft:hell", "hell"),
            ("mega_taiga", "minecraft:redwood_taiga", "mega_taiga"),
            ("redwood_taiga", "minecraft:mega_taiga", "mega_taiga"),
        ] {
            mock.biome = reported.into();
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(r.success, "{reported}/{query} -> {:?}", r.messages);
            assert!(
                r.messages[0]
                    .1
                    .contains(&format!("minecraft:{canonical}")),
                "{reported}/{query} -> {:?}",
                r.messages
            );
        }
        // Neighbours must not satisfy either query.
        for (reported, query, canonical) in [
            ("redwood_taiga_mutated", "redwood_taiga", "mega_taiga"),
            ("soulsand_valley", "hell", "hell"),
        ] {
            mock.biome = reported.into();
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(
                !r.success
                    && r.messages[0].1.contains(&format!(
                        "Could not find biome {canonical} nearby"
                    )),
                "reported {reported}, query {query} -> {:?}",
                r.messages
            );
        }
    }

    #[test]
    fn fillbiome_redwood_hell_cross_vocab_pin() {
        // Cross-vocabulary pin at the `/fillbiome` command
        // level (the locate-side counterpart is
        // `locate_biome_redwood_hell_alias_vs_definition_pin`
        // above): the Bedrock definition spelling, the Java
        // spelling and -- for 32 -- the legacy spelling are
        // one biome, so every form (bare, one `minecraft:`
        // prefix, upper-cased) must emit the identical
        // canonical effect AND the identical canonical
        // success reply naming the Bedrock definition,
        // never echoing the typed alias. `hell`/`mega_taiga`
        // are the definitions; `nether_wastes`,
        // `old_growth_pine_taiga` and legacy
        // `redwood_taiga` are aliases only.
        let mut mock = Mock::new();
        for (input, want_id, canonical) in [
            ("hell", 8, "hell"),
            ("minecraft:hell", 8, "hell"),
            ("MINECRAFT:HELL", 8, "hell"),
            ("nether_wastes", 8, "hell"),
            ("minecraft:nether_wastes", 8, "hell"),
            ("MINECRAFT:NETHER_WASTES", 8, "hell"),
            ("mega_taiga", 32, "mega_taiga"),
            ("minecraft:mega_taiga", 32, "mega_taiga"),
            ("MINECRAFT:MEGA_TAIGA", 32, "mega_taiga"),
            ("old_growth_pine_taiga", 32, "mega_taiga"),
            ("minecraft:old_growth_pine_taiga", 32, "mega_taiga"),
            ("redwood_taiga", 32, "mega_taiga"),
            ("minecraft:redwood_taiga", 32, "mega_taiga"),
            ("MINECRAFT:REDWOOD_TAIGA", 32, "mega_taiga"),
        ] {
            // Reversed corners: lo/hi normalisation and the
            // 3x2x3 volume in the reply are vocabulary-
            // independent too.
            let r = mock.run(&format!("/fillbiome 2 65 1 0 64 -1 {input}"));
            assert!(r.success, "fillbiome {input} -> {:?}", r.messages);
            assert_eq!(
                r.messages[0].1,
                format!(
                    "Successfully filled 18 biome position(s) \
                     with minecraft:{canonical}"
                ),
                "fillbiome {input} reply must name the definition"
            );
            match &r.effects[..] {
                [Effect::FillBiome {
                    from,
                    to,
                    biome_id,
                    biome_name,
                    ..
                }] => {
                    assert_eq!(*from, (0, 64, -1), "fillbiome {input}");
                    assert_eq!(*to, (2, 65, 1), "fillbiome {input}");
                    assert_eq!(
                        (*biome_id, biome_name.as_str()),
                        (want_id, canonical),
                        "fillbiome {input}"
                    );
                }
                other => panic!("fillbiome {input}: {other:?}"),
            }
        }
        // Neighbours in the same vocabularies fill as
        // themselves, never as 8/32: mutated redwood (both
        // spellings) is 160, soulsand (both spellings)
        // is 178.
        for (input, want_id, canonical) in [
            ("redwood_taiga_mutated", 160, "redwood_taiga_mutated"),
            ("old_growth_spruce_taiga", 160, "redwood_taiga_mutated"),
            ("soulsand_valley", 178, "soulsand_valley"),
            ("soul_sand_valley", 178, "soulsand_valley"),
        ] {
            let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {input}"));
            assert!(r.success, "fillbiome {input} -> {:?}", r.messages);
            assert_eq!(
                r.messages[0].1,
                format!(
                    "Successfully filled 1 biome position(s) \
                     with minecraft:{canonical}"
                ),
                "fillbiome {input}"
            );
            match &r.effects[..] {
                [Effect::FillBiome {
                    biome_id,
                    biome_name,
                    ..
                }] => assert_eq!(
                    (*biome_id, biome_name.as_str()),
                    (want_id, canonical),
                    "fillbiome {input}"
                ),
                other => panic!("fillbiome {input}: {other:?}"),
            }
        }
        // A foreign or repeated namespace on either
        // vocabulary is unknown, not stripped, and emits
        // no effect.
        for input in [
            "foo:hell",
            "foo:nether_wastes",
            "foo:redwood_taiga",
            "minecraft:minecraft:hell",
            "minecraft:minecraft:redwood_taiga",
        ] {
            let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {input}"));
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("Unknown biome"),
                "fillbiome {input} -> {:?} {:?}",
                r.messages,
                r.effects
            );
        }
    }

    #[test]
    fn fillbiome_and_locate_share_resolver_for_all_definitions_and_aliases() {
        // Exhaustive at the command level, not just the
        // resolver fn: every one of the 87 shipped Bedrock
        // definitions and every Java/legacy alias spelling
        // (bare, `minecraft:`-prefixed, upper-cased) must
        // fill AND locate as the same canonical
        // `(id, definition name)` pair. This is the shared
        // `resolve_biome_name` contract both commands use;
        // a duplicate per-command alias match (the old
        // shape) would drift on exactly the spellings
        // pinned below: `redwood_taiga` = 32 `mega_taiga`
        // (not 160), `extreme_hills_mutated` /
        // `windswept_gravelly_hills` = 131 (not 20
        // `extreme_hills_edge`), `hell` = 8 and
        // `soulsand_valley` = 178 under both spellings.
        let defs = crate::biome_params::BEDROCK_DEFINITION_BIOMES;
        let aliases = crate::biome_params::JAVA_BIOME_ALIASES;
        assert_eq!(defs.len(), 87);
        assert_eq!(aliases.len(), 27);
        // Ids and definition names are unique, aliases
        // shadow no definition and target a real id, so
        // resolution order can never change the answer.
        for (i, (id, name)) in defs.iter().enumerate() {
            assert!(
                defs[..i].iter().all(|(o, n)| o != id && n != name),
                "duplicate definition ({id}, {name})"
            );
        }
        for (alias, id) in aliases {
            assert!(
                defs.iter().all(|(_, n)| n != alias),
                "alias {alias} shadows a definition"
            );
            assert!(
                defs.iter().any(|(d, _)| d == id),
                "alias {alias} targets missing id {id}"
            );
        }
        // (spelling, want_id, canonical definition name)
        let mut spellings: Vec<(&str, i32, &str)> =
            defs.iter().map(|(id, name)| (*name, *id, *name)).collect();
        for (alias, id) in aliases {
            let canonical =
                crate::biome_params::bedrock_definition_name(*id)
                    .expect("alias targets a definition id");
            spellings.push((alias, *id, canonical));
        }
        assert_eq!(spellings.len(), 87 + 27);
        let mut mock = Mock::new();
        for (spelling, want_id, canonical) in &spellings {
            for input in [
                spelling.to_string(),
                format!("minecraft:{spelling}"),
                format!("MINECRAFT:{}", spelling.to_uppercase()),
            ] {
                let r = mock.run(&format!(
                    "/fillbiome 0 64 0 0 64 0 {input}"
                ));
                assert!(r.success, "fillbiome {input} -> {:?}", r.messages);
                assert_eq!(r.effects.len(), 1, "fillbiome {input}");
                match &r.effects[0] {
                    Effect::FillBiome {
                        biome_id,
                        biome_name,
                        ..
                    } => assert_eq!(
                        (*biome_id, biome_name.as_str()),
                        (*want_id, *canonical),
                        "fillbiome {input}"
                    ),
                    other => panic!(
                        "fillbiome {input}: expected FillBiome, got {other:?}"
                    ),
                }
                // Same spelling locates the biome the mock
                // world reports under its definition name,
                // and the reply names that definition.
                mock.biome = (*canonical).into();
                let r = mock.run(&format!("/locate biome {input}"));
                assert!(r.success, "locate {input} -> {:?}", r.messages);
                assert!(
                    r.messages[0]
                        .1
                        .contains(&format!("minecraft:{canonical}")),
                    "locate {input} -> {:?}",
                    r.messages
                );
            }
        }
        // Non-conflation, by id: a neighbouring biome
        // present in the world must NOT satisfy the query
        // (131 vs 20, 32 vs 160, hell vs soulsand).
        for (reported, query, canonical) in [
            ("extreme_hills_mutated", "extreme_hills_edge", "extreme_hills_edge"),
            ("extreme_hills_edge", "extreme_hills_mutated", "extreme_hills_mutated"),
            ("extreme_hills_edge", "windswept_gravelly_hills", "extreme_hills_mutated"),
            ("redwood_taiga_mutated", "redwood_taiga", "mega_taiga"),
            ("mega_taiga", "redwood_taiga_mutated", "redwood_taiga_mutated"),
            ("hell", "soulsand_valley", "soulsand_valley"),
            ("soulsand_valley", "nether_wastes", "hell"),
        ] {
            mock.biome = reported.into();
            let r = mock.run(&format!("/locate biome {query}"));
            assert!(
                !r.success
                    && r.messages[0].1.contains(&format!(
                        "Could not find biome {canonical} nearby"
                    )),
                "reported {reported}, query {query} -> {:?}",
                r.messages
            );
        }
    }

    #[test]
    fn fillbiome_locate_spellings_pin_all_87_ids_literally() {
        // Independent literal pin (not derived from the
        // tables under test): if biome_params renumbers,
        // renames, drops or adds a definition/alias, this
        // fails even though the derived exhaustive test
        // above would still pass against itself.
        const EXPECTED_DEFS: &[(i32, &str)] = &[
            (0, "ocean"), (1, "plains"), (2, "desert"),
            (3, "extreme_hills"), (4, "forest"), (5, "taiga"),
            (6, "swampland"), (7, "river"), (8, "hell"),
            (9, "the_end"), (10, "legacy_frozen_ocean"), (11, "frozen_river"),
            (12, "ice_plains"), (13, "ice_mountains"), (14, "mushroom_island"),
            (15, "mushroom_island_shore"), (16, "beach"), (17, "desert_hills"),
            (18, "forest_hills"), (19, "taiga_hills"), (20, "extreme_hills_edge"),
            (21, "jungle"), (22, "jungle_hills"), (23, "jungle_edge"),
            (24, "deep_ocean"), (25, "stone_beach"), (26, "cold_beach"),
            (27, "birch_forest"), (28, "birch_forest_hills"), (29, "roofed_forest"),
            (30, "cold_taiga"), (31, "cold_taiga_hills"), (32, "mega_taiga"),
            (33, "mega_taiga_hills"), (34, "extreme_hills_plus_trees"), (35, "savanna"),
            (36, "savanna_plateau"), (37, "mesa"), (38, "mesa_plateau_stone"),
            (39, "mesa_plateau"), (40, "warm_ocean"), (41, "deep_warm_ocean"),
            (42, "lukewarm_ocean"), (43, "deep_lukewarm_ocean"), (44, "cold_ocean"),
            (45, "deep_cold_ocean"), (46, "frozen_ocean"), (47, "deep_frozen_ocean"),
            (48, "bamboo_jungle"), (49, "bamboo_jungle_hills"), (129, "sunflower_plains"),
            (130, "desert_mutated"), (131, "extreme_hills_mutated"), (132, "flower_forest"),
            (133, "taiga_mutated"), (134, "swampland_mutated"), (140, "ice_plains_spikes"),
            (149, "jungle_mutated"), (151, "jungle_edge_mutated"), (155, "birch_forest_mutated"),
            (156, "birch_forest_hills_mutated"), (157, "roofed_forest_mutated"), (158, "cold_taiga_mutated"),
            (160, "redwood_taiga_mutated"), (161, "redwood_taiga_hills_mutated"), (162, "extreme_hills_plus_trees_mutated"),
            (163, "savanna_mutated"), (164, "savanna_plateau_mutated"), (165, "mesa_bryce"),
            (166, "mesa_plateau_stone_mutated"), (167, "mesa_plateau_mutated"), (178, "soulsand_valley"),
            (179, "crimson_forest"), (180, "warped_forest"), (181, "basalt_deltas"),
            (182, "jagged_peaks"), (183, "frozen_peaks"), (184, "snowy_slopes"),
            (185, "grove"), (186, "meadow"), (187, "lush_caves"),
            (188, "dripstone_caves"), (189, "stony_peaks"), (190, "deep_dark"),
            (191, "mangrove_swamp"), (192, "cherry_grove"), (193, "pale_garden"),
        ];
        const EXPECTED_ALIASES: &[(&str, i32)] = &[
            ("windswept_hills", 3), ("swamp", 6), ("nether_wastes", 8),
            ("snowy_plains", 12), ("snowy_mountains", 13), ("mushroom_fields", 14),
            ("mushroom_field_shore", 15), ("sparse_jungle", 23), ("stony_shore", 25),
            ("snowy_beach", 26), ("dark_forest", 29), ("snowy_taiga", 30),
            ("snowy_taiga_hills", 31), ("old_growth_pine_taiga", 32), ("redwood_taiga", 32),
            ("old_growth_pine_hills", 33), ("windswept_forest", 34), ("badlands", 37),
            ("wooded_badlands", 38), ("badlands_plateau", 39), ("windswept_gravelly_hills", 131),
            ("ice_spikes", 140), ("old_growth_birch_forest", 155), ("old_growth_spruce_taiga", 160),
            ("windswept_savanna", 163), ("eroded_badlands", 165), ("soul_sand_valley", 178),
        ];
        assert_eq!(EXPECTED_DEFS.len(), 87);
        assert_eq!(
            crate::biome_params::BEDROCK_DEFINITION_BIOMES,
            EXPECTED_DEFS
        );
        assert_eq!(crate::biome_params::JAVA_BIOME_ALIASES, EXPECTED_ALIASES);
        assert_eq!(BIOME_NAMES, EXPECTED_DEFS);
        // Named conflations, explicitly unequal:
        // redwood 32 != mutated 160, hell 8 != soulsand
        // 178, mutated 131 != edge 20.
        assert_eq!(resolve_biome_name("redwood_taiga"), Some((32, "mega_taiga")));
        assert_ne!(resolve_biome_name("redwood_taiga").unwrap().0, 160);
        assert_eq!(
            resolve_biome_name("redwood_taiga_mutated"),
            Some((160, "redwood_taiga_mutated"))
        );
        assert_eq!(resolve_biome_name("hell"), Some((8, "hell")));
        assert_eq!(resolve_biome_name("nether_wastes"), Some((8, "hell")));
        assert_eq!(
            resolve_biome_name("soulsand_valley"),
            Some((178, "soulsand_valley"))
        );
        assert_eq!(
            resolve_biome_name("soul_sand_valley"),
            Some((178, "soulsand_valley"))
        );
        assert_ne!(
            resolve_biome_name("hell").unwrap().0,
            resolve_biome_name("soulsand_valley").unwrap().0
        );
        assert_eq!(
            resolve_biome_name("extreme_hills_mutated"),
            Some((131, "extreme_hills_mutated"))
        );
        assert_eq!(
            resolve_biome_name("windswept_gravelly_hills"),
            Some((131, "extreme_hills_mutated"))
        );
        assert_eq!(
            resolve_biome_name("extreme_hills_edge"),
            Some((20, "extreme_hills_edge"))
        );
        assert_ne!(resolve_biome_name("windswept_gravelly_hills").unwrap().0, 20);
        // Every one of the 114 literal spellings (87
        // definitions + 27 aliases) in all three accepted
        // forms -- bare, `minecraft:`-prefixed and
        // upper-cased `MINECRAFT:` -- fills with its
        // literal id/name AND locates its own biome under
        // the canonical definition name: 114 x 3 forms x
        // 2 commands, counted below so the pin cannot
        // silently shrink. Each spelling also does NOT
        // locate the next definition in the table (rotated
        // neighbour, bare form once per spelling to bound
        // the full ring scans), so locate matches by exact
        // id for all 87 ids and all 27 aliases. This is
        // the literal counterpart of the derived-table
        // exhaustive test above: it does not read
        // biome_params, so a renumber/rename/drop/add
        // there fails here even in the prefixed/upper
        // forms of either command.
        let canonical_of = |id: i32| {
            EXPECTED_DEFS
                .iter()
                .find(|(d, _)| *d == id)
                .map(|(_, n)| *n)
                .expect("literal alias target")
        };
        let mut spellings: Vec<(&str, i32, &str)> = EXPECTED_DEFS
            .iter()
            .map(|(id, name)| (*name, *id, *name))
            .collect();
        spellings.extend(
            EXPECTED_ALIASES
                .iter()
                .map(|(alias, id)| (*alias, *id, canonical_of(*id))),
        );
        assert_eq!(spellings.len(), 87 + 27);
        assert_eq!(spellings.len(), 114);
        for (i, (spelling, _, _)) in spellings.iter().enumerate() {
            assert!(
                spellings[..i].iter().all(|(o, _, _)| o != spelling),
                "duplicate spelling {spelling} in the 114"
            );
        }
        let mut mock = Mock::new();
        let mut checked = 0usize;
        for (spelling, want_id, canonical) in &spellings {
            for input in [
                spelling.to_string(),
                format!("minecraft:{spelling}"),
                format!("MINECRAFT:{}", spelling.to_uppercase()),
            ] {
                let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {input}"));
                assert!(r.success, "fillbiome {input} -> {:?}", r.messages);
                assert_eq!(
                    r.messages.len(),
                    1,
                    "fillbiome {input} -> {:?}",
                    r.messages
                );
                assert_eq!(
                    r.messages[0].1,
                    format!(
                        "Successfully filled 1 biome position(s) \
                         with minecraft:{canonical}"
                    ),
                    "fillbiome {input} reply"
                );
                match &r.effects[..] {
                    [Effect::FillBiome { biome_id, biome_name, .. }] => {
                        assert_eq!(
                            (*biome_id, biome_name.as_str()),
                            (*want_id, *canonical),
                            "fillbiome {input}"
                        );
                    }
                    other => panic!("fillbiome {input}: {other:?}"),
                }
                checked += 1;
                mock.biome = (*canonical).into();
                let r = mock.run(&format!("/locate biome {input}"));
                assert!(r.success, "locate {input} -> {:?}", r.messages);
                assert!(
                    r.effects.is_empty(),
                    "locate {input} -> {:?}",
                    r.effects
                );
                assert_eq!(
                    r.messages.len(),
                    1,
                    "locate {input} -> {:?}",
                    r.messages
                );
                assert_eq!(
                    r.messages[0].1,
                    format!(
                        "The nearest minecraft:{canonical} is at \
                         [8, 64, 8] (10 blocks away)"
                    ),
                    "locate {input} reply"
                );
                checked += 1;
            }
            let idx = EXPECTED_DEFS
                .iter()
                .position(|(d, _)| d == want_id)
                .expect("literal id in defs");
            mock.biome = EXPECTED_DEFS[(idx + 1) % EXPECTED_DEFS.len()].1.into();
            let r = mock.run(&format!("/locate biome {spelling}"));
            assert!(
                !r.success
                    && r.messages[0].1.contains(&format!(
                        "Could not find biome {canonical} nearby"
                    )),
                "locate {spelling} must not match neighbour {} -> {:?}",
                mock.biome,
                r.messages
            );
        }
        // 114 spellings x 3 forms x both commands.
        assert_eq!(checked, 114 * 3 * 2);
    }

    #[test]
    fn execute_biome_condition_shares_fillbiome_locate_resolver() {
        // `execute if/unless biome` used to string-compare
        // the typed spelling against the reported name, so
        // alias<->definition pairs never matched. Pin the
        // named conflations by resolved id, both directions.
        let mut mock = Mock::new();
        for (reported, query) in [
            ("extreme_hills_mutated", "windswept_gravelly_hills"),
            ("windswept_gravelly_hills", "extreme_hills_mutated"),
            ("mega_taiga", "redwood_taiga"),
            ("redwood_taiga", "minecraft:mega_taiga"),
            ("hell", "nether_wastes"),
            ("nether_wastes", "minecraft:hell"),
            ("soulsand_valley", "soul_sand_valley"),
            ("soul_sand_valley", "soulsand_valley"),
        ] {
            mock.biome = reported.into();
            assert!(
                mock.run(&format!(
                    "/execute if biome ~ ~ ~ {query} run say hi"
                ))
                .success,
                "reported {reported}, query {query}"
            );
            assert!(
                !mock
                    .run(&format!(
                        "/execute unless biome ~ ~ ~ {query} run say hi"
                    ))
                    .success,
                "unless reported {reported}, query {query}"
            );
        }
        // Non-conflation: 131 != 20, 32 != 160, hell != soulsand.
        for (reported, query) in [
            ("extreme_hills_edge", "windswept_gravelly_hills"),
            ("extreme_hills_mutated", "extreme_hills_edge"),
            ("redwood_taiga_mutated", "redwood_taiga"),
            ("hell", "soulsand_valley"),
            ("soulsand_valley", "nether_wastes"),
        ] {
            mock.biome = reported.into();
            assert!(
                !mock
                    .run(&format!(
                        "/execute if biome ~ ~ ~ {query} run say hi"
                    ))
                    .success,
                "reported {reported} must not match {query}"
            );
            assert!(
                mock.run(&format!(
                    "/execute unless biome ~ ~ ~ {query} run say hi"
                ))
                .success,
                "unless reported {reported}, query {query}"
            );
        }
        // Unknown / foreign-namespace spellings error in
        // both polarities, never silently pass `unless`.
        mock.biome = "plains".into();
        for query in ["unknown_biome", "foo:hell", "minecraft:minecraft:hell"] {
            for word in ["if", "unless"] {
                let r = mock.run(&format!(
                    "/execute {word} biome ~ ~ ~ {query} run say hi"
                ));
                assert!(
                    !r.success
                        && r.messages[0].1.contains("Unknown biome"),
                    "{word} {query} -> {:?}",
                    r.messages
                );
            }
        }
    }

    #[test]
    fn execute_biome_unknown_errors_both_polarities_every_position() {
        // Unknown biome is a hard error in BOTH polarities,
        // never a failed `if` / passed `unless`, wherever
        // the condition sits: bare terminal form (no
        // `run`), after an earlier condition already
        // emptied the context list (syntax is still
        // validated to the end), after `as @a` forking
        // (no partial Broadcast from any fork), and
        // chained after a passing known-biome condition.
        // Known-biome controls first: a known mismatch
        // flips with polarity, an unknown spelling does
        // not.
        let mut mock = Mock::new();
        mock.biome = "plains".into();
        let hi = vec![Effect::Broadcast("[Alice] hi".into())];
        let r = mock.run("/execute if biome ~ ~ ~ plains run say hi");
        assert!(r.success && r.effects == hi, "if plains -> {:?}", r.messages);
        let r = mock.run("/execute unless biome ~ ~ ~ plains run say hi");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0].1.contains("Test failed"),
            "unless plains -> {:?}",
            r.messages
        );
        let r = mock.run("/execute if biome ~ ~ ~ desert run say hi");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0].1.contains("Test failed"),
            "if desert -> {:?}",
            r.messages
        );
        let r = mock.run("/execute unless biome ~ ~ ~ desert run say hi");
        assert!(
            r.success && r.effects == hi,
            "unless desert -> {:?}",
            r.messages
        );
        for word in ["if", "unless"] {
            for line in [
                format!("/execute {word} biome ~ ~ ~ unknown_biome run say hi"),
                format!("/execute {word} biome ~ ~ ~ unknown_biome"),
                format!(
                    "/execute if entity @e[type=creeper] {word} biome \
                     ~ ~ ~ unknown_biome run say hi"
                ),
                format!(
                    "/execute as @a {word} biome ~ ~ ~ unknown_biome \
                     run say hi"
                ),
                format!(
                    "/execute if biome ~ ~ ~ plains {word} biome \
                     ~ ~ ~ minecraft:unknown_biome run say hi"
                ),
            ] {
                let r = mock.run(&line);
                assert!(
                    !r.success
                        && r.effects.is_empty()
                        && r.messages[0].1.contains("Unknown biome"),
                    "{line} -> {:?} {:?}",
                    r.messages,
                    r.effects
                );
            }
        }
    }

    #[test]
    fn fillbiome_locate_execute_share_one_biome_resolver_pin() {
        // One resolver, three commands: the same spelling
        // must fill, locate and satisfy `execute if biome`
        // as the same id, and must not match the conflated
        // neighbour in any of them. 131 (mutated / Java
        // windswept_gravelly_hills) is never 20 (edge);
        // redwood_taiga is 32 (mega_taiga), never 160
        // (redwood_taiga_mutated).
        assert_eq!(
            resolve_biome_name("windswept_gravelly_hills"),
            Some((131, "extreme_hills_mutated"))
        );
        assert_ne!(
            resolve_biome_name("windswept_gravelly_hills").unwrap().0,
            resolve_biome_name("extreme_hills_edge").unwrap().0
        );
        assert_eq!(
            resolve_biome_name("redwood_taiga"),
            Some((32, "mega_taiga"))
        );
        assert_ne!(
            resolve_biome_name("redwood_taiga").unwrap().0,
            resolve_biome_name("redwood_taiga_mutated").unwrap().0
        );
        let mut mock = Mock::new();
        for (spelling, want_id, canonical, neighbour) in [
            (
                "windswept_gravelly_hills",
                131,
                "extreme_hills_mutated",
                "extreme_hills_edge",
            ),
            (
                "minecraft:extreme_hills_mutated",
                131,
                "extreme_hills_mutated",
                "extreme_hills_edge",
            ),
            ("redwood_taiga", 32, "mega_taiga", "redwood_taiga_mutated"),
            (
                "minecraft:redwood_taiga",
                32,
                "mega_taiga",
                "redwood_taiga_mutated",
            ),
        ] {
            let r = mock.run(&format!("/fillbiome 0 64 0 0 64 0 {spelling}"));
            assert!(r.success, "fillbiome {spelling} -> {:?}", r.messages);
            match &r.effects[..] {
                [Effect::FillBiome { biome_id, biome_name, .. }] => {
                    assert_eq!(
                        (*biome_id, biome_name.as_str()),
                        (want_id, canonical),
                        "fillbiome {spelling}"
                    );
                }
                other => panic!("fillbiome {spelling}: {other:?}"),
            }
            mock.biome = canonical.into();
            let r = mock.run(&format!("/locate biome {spelling}"));
            assert!(r.success, "locate {spelling} -> {:?}", r.messages);
            assert!(
                mock.run(&format!(
                    "/execute if biome ~ ~ ~ {spelling} run say hi"
                ))
                .success,
                "execute if {spelling} at {canonical}"
            );
            assert!(
                !mock
                    .run(&format!(
                        "/execute unless biome ~ ~ ~ {spelling} run say hi"
                    ))
                    .success,
                "execute unless {spelling} at {canonical}"
            );
            // The conflated neighbour matches none of them.
            mock.biome = neighbour.into();
            let r = mock.run(&format!("/locate biome {spelling}"));
            assert!(
                !r.success
                    && r.messages[0]
                        .1
                        .contains(&format!("Could not find biome {canonical} nearby")),
                "locate {spelling} at {neighbour} -> {:?}",
                r.messages
            );
            assert!(
                !mock
                    .run(&format!(
                        "/execute if biome ~ ~ ~ {spelling} run say hi"
                    ))
                    .success,
                "execute if {spelling} at {neighbour}"
            );
            assert!(
                mock.run(&format!(
                    "/execute unless biome ~ ~ ~ {spelling} run say hi"
                ))
                .success,
                "execute unless {spelling} at {neighbour}"
            );
        }
        // Unknown spellings error in every command, and in
        // both execute polarities (never a silent `unless`
        // pass), with no effects emitted.
        mock.biome = "plains".into();
        for query in ["unknown_biome", "foo:plains", "minecraft:minecraft:plains"] {
            for line in [
                format!("/fillbiome 0 64 0 0 64 0 {query}"),
                format!("/locate biome {query}"),
                format!("/execute if biome ~ ~ ~ {query} run say hi"),
                format!("/execute unless biome ~ ~ ~ {query} run say hi"),
            ] {
                let r = mock.run(&line);
                assert!(
                    !r.success
                        && r.effects.is_empty()
                        && r.messages[0].1.contains("Unknown biome"),
                    "{line} -> {:?} {:?}",
                    r.messages,
                    r.effects
                );
            }
        }
    }

    #[test]
    fn execute_biome_resolver_all_definitions_aliases_unknown_polarity() {
        // Exhaustive execute-side counterpart of the
        // fillbiome/locate resolver pins above: every one
        // of the 87 shipped Bedrock definitions and every
        // one of the 27 Java/legacy aliases, typed bare,
        // `minecraft:`-prefixed and upper-cased, must
        // satisfy `execute if biome` at its own biome and
        // fail `execute unless biome` there (exactly one
        // Broadcast effect vs none); at the rotated
        // neighbouring definition both polarities flip.
        // The reported side resolves too: a world
        // reporting the alias spelling (or the prefixed
        // definition) matches a definition query. Unknown
        // spellings error in BOTH polarities, never a
        // silent `unless` pass, with no effects.
        let defs = crate::biome_params::BEDROCK_DEFINITION_BIOMES;
        let aliases = crate::biome_params::JAVA_BIOME_ALIASES;
        assert_eq!(defs.len(), 87);
        assert_eq!(aliases.len(), 27);
        let mut spellings: Vec<(&str, i32, &str)> =
            defs.iter().map(|(id, name)| (*name, *id, *name)).collect();
        for (alias, id) in aliases {
            let canonical =
                crate::biome_params::bedrock_definition_name(*id)
                    .expect("alias targets a definition id");
            spellings.push((alias, *id, canonical));
        }
        assert_eq!(spellings.len(), 87 + 27);
        let hi = || vec![Effect::Broadcast("[Alice] hi".into())];
        let mut mock = Mock::new();
        for (spelling, want_id, canonical) in &spellings {
            assert_eq!(
                resolve_biome_name(spelling),
                Some((*want_id, *canonical)),
                "resolver {spelling}"
            );
            let idx = defs
                .iter()
                .position(|(d, _)| d == want_id)
                .expect("spelling id in defs");
            let neighbour = defs[(idx + 1) % defs.len()].1;
            assert_ne!(neighbour, *canonical);
            for input in [
                spelling.to_string(),
                format!("minecraft:{spelling}"),
                format!("MINECRAFT:{}", spelling.to_uppercase()),
            ] {
                mock.biome = (*canonical).into();
                let r = mock.run(&format!(
                    "/execute if biome ~ ~ ~ {input} run say hi"
                ));
                assert!(r.success, "if {input} at {canonical} -> {:?}", r.messages);
                assert_eq!(r.effects, hi(), "if {input} at {canonical}");
                let r = mock.run(&format!(
                    "/execute unless biome ~ ~ ~ {input} run say hi"
                ));
                assert!(
                    !r.success
                        && r.effects.is_empty()
                        && r.messages[0].1.contains("Test failed"),
                    "unless {input} at {canonical} -> {:?} {:?}",
                    r.messages,
                    r.effects
                );
            }
            // Neighbouring definition: both polarities flip.
            mock.biome = neighbour.into();
            let r = mock.run(&format!(
                "/execute if biome ~ ~ ~ {spelling} run say hi"
            ));
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("Test failed"),
                "if {spelling} at neighbour {neighbour} -> {:?} {:?}",
                r.messages,
                r.effects
            );
            let r = mock.run(&format!(
                "/execute unless biome ~ ~ ~ {spelling} run say hi"
            ));
            assert!(
                r.success,
                "unless {spelling} at neighbour {neighbour} -> {:?}",
                r.messages
            );
            assert_eq!(r.effects, hi(), "unless {spelling} at {neighbour}");
            // Reported side: prefixed definition name still
            // resolves to the same id for a bare query.
            mock.biome = format!("minecraft:{canonical}");
            let r = mock.run(&format!(
                "/execute if biome ~ ~ ~ {spelling} run say hi"
            ));
            assert!(
                r.success && r.effects == hi(),
                "if {spelling} reported minecraft:{canonical} -> {:?}",
                r.messages
            );
            let r = mock.run(&format!(
                "/execute unless biome ~ ~ ~ {spelling} run say hi"
            ));
            assert!(
                !r.success && r.effects.is_empty(),
                "unless {spelling} reported minecraft:{canonical} -> {:?}",
                r.messages
            );
        }
        // Reported alias spelling matches its definition
        // query (and vice versa is covered above), in both
        // polarities, for every alias.
        for (alias, id) in aliases {
            let canonical =
                crate::biome_params::bedrock_definition_name(*id)
                    .expect("alias targets a definition id");
            mock.biome = (*alias).into();
            for query in [canonical.to_string(), format!("minecraft:{canonical}")] {
                let r = mock.run(&format!(
                    "/execute if biome ~ ~ ~ {query} run say hi"
                ));
                assert!(
                    r.success && r.effects == hi(),
                    "if {query} reported alias {alias} -> {:?}",
                    r.messages
                );
                let r = mock.run(&format!(
                    "/execute unless biome ~ ~ ~ {query} run say hi"
                ));
                assert!(
                    !r.success
                        && r.effects.is_empty()
                        && r.messages[0].1.contains("Test failed"),
                    "unless {query} reported alias {alias} -> {:?} {:?}",
                    r.messages,
                    r.effects
                );
            }
        }
        // Unknown / foreign / repeated-namespace spellings
        // error in both polarities, echoing the spelling,
        // with no effects -- never a silent `unless` pass.
        mock.biome = "plains".into();
        for query in [
            "unknown_biome",
            "minecraft:unknown_biome",
            "foo:plains",
            "minecraft:minecraft:plains",
            "plains_junk",
        ] {
            assert_eq!(resolve_biome_name(query), None, "resolver {query}");
            for word in ["if", "unless"] {
                let r = mock.run(&format!(
                    "/execute {word} biome ~ ~ ~ {query} run say hi"
                ));
                assert!(
                    !r.success
                        && r.effects.is_empty()
                        && r.messages[0]
                            .1
                            .contains(&format!("Unknown biome: {query}")),
                    "{word} {query} -> {:?} {:?}",
                    r.messages,
                    r.effects
                );
            }
        }
    }

    #[test]
    fn testforblocks_compares_block_states_not_just_names() {
        // Bedrock `all` = every block matches exactly;
        // `masked` only exempts source air. Same block name
        // with a different state (oak_log pillar_axis x vs y)
        // used to compare identical by name alone.
        let mut mock = Mock::new();
        let axis_x = [("pillar_axis".to_string(), "x".to_string())];
        let axis_y = [("pillar_axis".to_string(), "y".to_string())];
        let runtime_x =
            mock.set_block((0, 64, 0), 0, "minecraft:oak_log", &axis_x);
        let runtime_y =
            mock.set_block((10, 64, 10), 0, "minecraft:oak_log", &axis_y);
        assert_ne!(runtime_x, runtime_y);
        for line in [
            "/testforblocks 0 64 0 0 64 0 10 64 10 all",
            "/testforblocks 0 64 0 0 64 0 10 64 10 masked",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("not identical"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // Same name and same state still matches in both modes.
        mock.set_block((10, 64, 10), 0, "minecraft:oak_log", &axis_x);
        assert!(mock
            .run("/testforblocks 0 64 0 0 64 0 10 64 10 all")
            .success);
        assert!(mock
            .run("/testforblocks 0 64 0 0 64 0 10 64 10 masked")
            .success);
        // Masked source air still matches any destination.
        assert!(mock
            .run("/testforblocks 5 64 5 5 64 5 10 64 10 masked")
            .success);
    }
    #[test]
    fn testforblock_partial_states_match_any_unspecified_state() {
        // Bedrock block-state argument is a partial
        // predicate: only the specified states must match.
        // The lever is open and east-facing; querying only
        // open_bit=true used to fail because the exact
        // runtime comparison filled the unspecified
        // lever_direction with its default (down_east_west).
        let mut mock = Mock::new();
        let placed = [
            ("lever_direction".to_string(), "east".to_string()),
            ("open_bit".to_string(), "true".to_string()),
        ];
        mock.set_block((0, 64, 0), 0, "minecraft:lever", &placed);
        for line in [
            "/testforblock 0 64 0 lever [\"open_bit\"=true]",
            "/testforblock 0 64 0 lever [\"lever_direction\"=\"east\"]",
            "/testforblock 0 64 0 lever \
             [\"lever_direction\"=\"east\",\"open_bit\"=true]",
            "/testforblock 0 64 0 lever",
        ] {
            let r = mock.run(line);
            assert!(r.success, "{line} -> {:?}", r.messages);
        }
        // A specified state that differs still fails, even
        // when the other specified state matches.
        for line in [
            "/testforblock 0 64 0 lever [\"open_bit\"=false]",
            "/testforblock 0 64 0 lever [\"lever_direction\"=\"west\"]",
            "/testforblock 0 64 0 lever \
             [\"lever_direction\"=\"east\",\"open_bit\"=false]",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.messages[0].1.contains("different states"),
                "{line} -> {:?}",
                r.messages
            );
        }
    }

    #[test]
    fn bedrock_fill_clone_filter_states_and_no_strict_enum() {
        // `strict` is Java 1.21.5+ only; Bedrock FillMode /
        // setblock modes have no strict, so it must not be
        // advertised to the Bedrock client. A typed strict
        // stays an honest error, never replace.
        for name in ["FillMode", "SetblockMode"] {
            let values = COMMAND_ENUMS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| *v)
                .unwrap_or(&[]);
            assert!(!values.contains(&"strict"), "{} {:?}", name, values);
        }
        let mut mock = Mock::new();
        for line in [
            "/setblock 1 64 1 stone strict",
            "/fill 0 64 0 1 64 1 stone strict",
            "/setblock 1 64 1 stone [\"pillar_axis\"=\"x\"] strict",
            "/fill 0 64 0 1 64 1 stone [\"pillar_axis\"=\"x\"] strict",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.messages[0].1.contains("Java-only"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // `strict` outside the mode position is an unknown
        // block/filter, never the Java-only mode reply.
        for line in [
            "/setblock 1 64 1 strict",
            "/fill 0 64 0 1 64 1 stone replace strict",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && !r.messages[0].1.contains("Java-only"),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        // Bedrock separate [states] after the fill filter
        // block: only the pillar_axis=x log is replaced.
        let axis_x = [("pillar_axis".to_string(), "x".to_string())];
        let axis_y = [("pillar_axis".to_string(), "y".to_string())];
        mock.set_block((0, 64, 0), 0, "minecraft:oak_log", &axis_x);
        mock.set_block((1, 64, 0), 0, "minecraft:oak_log", &axis_y);
        mock.set_block((2, 64, 0), 0, "minecraft:stone", &[]);
        let r = mock.run(
            "/fill 0 64 0 2 64 0 dirt replace oak_log \
             [\"pillar_axis\"=\"x\"]",
        );
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(0, 64, 0)], "minecraft:dirt");
        assert_eq!(mock.blocks[&(1, 64, 0)], "minecraft:oak_log");
        assert_eq!(mock.blocks[&(2, 64, 0)], "minecraft:stone");
        // Bedrock clone order `filtered <cloneMode> <block>
        // [states]`: only the axis=y log clones.
        let r = mock.run(
            "/clone 0 64 0 2 64 0 10 64 0 filtered normal \
             oak_log [\"pillar_axis\"=\"y\"]",
        );
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(11, 64, 0)], "minecraft:oak_log");
        assert!(!mock.blocks.contains_key(&(10, 64, 0)));
        assert!(!mock.blocks.contains_key(&(12, 64, 0)));
        // Java order still parses; duplicate clone mode and
        // a missing filter block still fail.
        assert!(mock
            .run("/clone 0 64 0 2 64 0 20 64 0 filtered oak_log")
            .success);
        assert!(!mock
            .run("/clone 0 64 0 2 64 0 30 64 0 normal filtered move oak_log")
            .success);
        assert!(!mock
            .run("/clone 0 64 0 2 64 0 30 64 0 filtered normal")
            .success);
    }

    #[test]
    fn selector_non_finite_bounds_fail_closed() {
        // java_parse_double accepts NaN/Infinity and 1e999
        // overflows to inf, but the upstream range reader
        // only admits [0-9.-]: a non-finite range bound read
        // as legacy junk and matched everyone
        // (distance=NaN..5, distance=..Infinity), r=Infinity
        // widened the radius to everyone, and NaN volume
        // bounds compared false on both sides (x=NaN,dx=5
        // matched everyone, dx=NaN half the world). Numeric
        // non-finite selector bounds now match nothing;
        // plain junk keeps the documented legacy match-all.
        let mut mock = Mock::new();
        for line in [
            "/kill @a[distance=NaN]",
            "/kill @a[distance=NaN..5]",
            "/kill @a[distance=..Infinity]",
            "/kill @a[distance=1e999..]",
            "/kill @a[r=Infinity]",
            "/kill @a[r=Infinity,r=5]",
            "/kill @a[rm=-Infinity]",
            "/kill @a[x_rotation=..Infinity]",
            "/kill @a[x_rotation=1e999..]",
            "/kill @a[y_rotation=NaN..90]",
            "/kill @a[rx=Infinity]",
            "/kill @a[rym=-Infinity]",
            "/kill @a[x=NaN,dx=5]",
            "/kill @a[dx=NaN]",
            "/kill @a[dx=Infinity]",
            "/kill @a[x=-Infinity,dx=Infinity]",
            "/kill @a[x=1e300,c=1]",
        ] {
            let r = mock.run(line);
            assert!(
                r.effects.is_empty(),
                "{} -> {:?} {:?}",
                line,
                r.messages,
                r.effects
            );
        }
        // A huge digit string overflows the bound to inf
        // through the upstream reader itself.
        let huge = format!("/kill @a[distance=..{}]", "9".repeat(400));
        assert!(mock.run(&huge).effects.is_empty());
        // Finite forms and legacy junk are unchanged.
        let r = mock.run("/kill @a[distance=..5]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        let r = mock.run("/kill @a[x=10.5,r=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }]);
        let r = mock.run("/kill @a[dx=1]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }]);
        assert_eq!(mock.run("/kill @a[x_rotation=0]").effects.len(), 2);
        assert_eq!(mock.run("/kill @a[distance=junk]").effects.len(), 2);
        assert_eq!(mock.run("/kill @a[x_rotation=junk]").effects.len(), 2);
        assert_eq!(status_counts(), (44, 68, 5));
        assert_eq!(PACKET_ONLY_COMMANDS.len(), 13);
    }

    #[test]
    fn bedrock_damage_int_cause_and_entity_damager() {
        // Microsoft Learn "damage Command": int amount,
        // DamageCause enum (default none), and the
        // <cause> entity <damager> overload. Float amounts
        // and junk causes used to apply; the entity form
        // was a usage error.
        let mut mock = Mock::new();
        for line in [
            "/damage @e[type=zombie] 2.5",
            "/damage @e[type=zombie] -1",
            "/damage @e[type=zombie] 2147483648",
            "/damage @e[type=zombie] 2 boguscause",
            "/damage @e[type=zombie] 2 fall entity",
            "/damage @e[type=zombie] 2 fall by Alice",
            "/damage @e[type=zombie] 2 fall entity @a",
            "/damage @e[type=zombie] 2 fall entity Nobody",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success && r.effects.is_empty(),
                "{} -> {:?}",
                line,
                r.messages
            );
        }
        let r = mock.run("/damage @e[type=zombie] 2");
        assert!(r.success, "{:?}", r.messages);
        match &r.effects[0] {
            Effect::Damage { amount, cause, .. } => {
                assert_eq!(*amount, 2.0);
                assert_eq!(cause, "none");
            }
            other => panic!("expected Damage, got {:?}", other),
        }
        let r = mock.run("/damage Alice 3 entity_attack entity Bob");
        assert!(
            r.success && r.messages[0].1.contains("not attributed yet"),
            "{:?}",
            r.messages
        );
        match &r.effects[0] {
            Effect::Damage { amount, cause, .. } => {
                assert_eq!(*amount, 3.0);
                assert_eq!(cause, "entity_attack");
            }
            other => panic!("expected Damage, got {:?}", other),
        }
        assert_eq!(
            implementation_status("damage"),
            ImplementationStatus::Partial
        );
        assert_eq!(status_counts(), (44, 68, 5));
    }

    #[test]
    fn enchant_sweeping_edge_not_claimable_on_bedrock() {
        // plan-1999: sweeping_edge is Java-only with no
        // Bedrock enchantment id. It must be absent from
        // both the autocomplete enum and the command table,
        // so /enchant cannot report a fake success (and emit
        // an EnchantHeld effect) for it. Gameplay's own
        // guards for grandfathered data are untouched.
        let advertised = COMMAND_ENUMS
            .iter()
            .find(|(n, _)| *n == "Enchantment")
            .map(|(_, v)| *v)
            .unwrap_or(&[]);
        assert!(
            !advertised.contains(&"sweeping_edge"),
            "{:?}",
            advertised
        );
        assert!(
            !ENCHANTMENTS.iter().any(|(n, _)| *n == "sweeping_edge"),
            "{:?}",
            ENCHANTMENTS
        );
        // The two command-side lists stay set-equal: every
        // advertised name is claimable and vice versa.
        assert_eq!(advertised.len(), ENCHANTMENTS.len());
        for name in advertised {
            assert!(
                ENCHANTMENTS.iter().any(|(n, _)| n == name),
                "{} advertised but not in ENCHANTMENTS",
                name
            );
        }
        let mut mock = Mock::new();
        for line in [
            "/enchant Alice sweeping_edge",
            "/enchant Alice sweeping_edge 3",
            "/enchant Alice minecraft:sweeping_edge 1",
            "/enchant @a sweeping_edge 1",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("Unknown enchantment"),
                "{} -> {:?} {:?}",
                line,
                r.messages,
                r.effects
            );
        }
        // A real Bedrock enchantment still succeeds.
        let r = mock.run("/enchant Alice sharpness 5");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(
            r.effects,
            vec![Effect::EnchantHeld {
                target: 1,
                enchantment: "sharpness".to_string(),
                level: 5,
            }]
        );
    }

    #[test]
    fn nearest_random_selectors_honour_explicit_count() {
        // F30: selector_filter truncates by the velors record
        // limit (1 by default for @p/@n/@r, replaced by an
        // explicit c=/limit=), but resolve_targets_rng then
        // re-truncated @p/@n to one and re-picked one random
        // entry for @r, so @p[c=2] still targeted one player.
        let mut mock = Mock::new();
        mock.snap
            .players
            .push(EntityRef::new_player(4, "Carol", (20.5, 64.0, 0.5)));
        let sender = mock.snap.players[0].clone();
        let ids_of = |token: &str| {
            resolve_targets(&mock.snap, &sender, Some(token))
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        // Bare forms keep the default limit of one.
        assert_eq!(ids_of("@p"), vec![1]);
        assert_eq!(ids_of("@n"), vec![1]);
        assert_eq!(ids_of("@r").len(), 1);
        // Explicit counts widen @p both ways and via limit=.
        assert_eq!(ids_of("@p[c=2]"), vec![1, 2]);
        assert_eq!(ids_of("@p[c=-2]"), vec![4, 2]);
        assert_eq!(ids_of("@p[limit=2]"), vec![1, 2]);
        // @n pool includes entities (zombie id 3 at x=5.5).
        assert_eq!(ids_of("@n[c=2]"), vec![1, 3]);
        assert_eq!(ids_of("@n[limit=2]"), vec![1, 3]);
        // @r[c=2] takes the deterministic c= branch (nearest 2).
        assert_eq!(ids_of("@r[c=2]"), vec![1, 2]);
        // Zero counts still match none, never revived to one.
        assert!(ids_of("@p[c=0]").is_empty());
        assert!(ids_of("@p[limit=0]").is_empty());
        assert!(ids_of("@r[c=0]").is_empty());
    }

    #[test]
    fn extreme_region_volume_saturates_instead_of_overflowing_cap() {
        // Relative corners ~4e9 apart on every axis: the i64
        // product (fill/fillbiome/testforblocks) and the i32
        // span subtraction (clone/structure/execute blocks)
        // used to overflow -- panic in debug, wrap past the
        // 32768 cap into a near-endless loop in release.
        assert_eq!(region_volume((0, 64, 0), (2, 64, 2)), 9);
        assert_eq!(region_volume((2, 64, 2), (0, 64, 0)), 9);
        assert_eq!(
            region_volume(
                (i32::MIN, i32::MIN, i32::MIN),
                (i32::MAX, i32::MAX, i32::MAX)
            ),
            i64::MAX
        );
        let lo = "~-2000000000 ~-2000000000 ~-2000000000";
        let hi = "~2000000000 ~2000000000 ~2000000000";
        let mut mock = Mock::new();
        for line in [
            format!("/fill {lo} {hi} stone"),
            format!("/clone {lo} {hi} 0 64 0"),
            format!("/fillbiome {lo} {hi} plains"),
            format!("/testforblocks {lo} {hi} 0 64 0"),
            format!("/structure save huge {lo} {hi}"),
            format!("/execute if blocks {lo} {hi} 0 64 0 all run say yes"),
        ] {
            let r = mock.run(&line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages.iter().any(|(_, m)| {
                        m.contains("Too many blocks")
                            || m.contains("too large")
                    }),
                "{line} -> {:?} {:?}",
                r.messages,
                r.effects
            );
        }
        // A normal region still fills.
        assert!(mock.run("/fill 0 64 0 1 64 1 stone").success);
    }

    #[test]
    fn shifted_destination_overflow_rejected_before_any_write() {
        // The source region is tiny (passes the volume cap),
        // but shifting it onto i32::MAX pushes its tail past
        // the i32 block range: clone's overlap/destination
        // arithmetic, testforblocks' target and execute-blocks'
        // offset all overflowed i32 (debug panic; release wrap
        // to i32::MIN, where clone then wrote). ~2147483647
        // from the sender saturates the block cast to i32::MAX.
        assert_eq!(
            shifted_region_bounds(
                (i32::MAX, 64, 0),
                (0, 64, 0),
                (0, 64, 0),
                (0, 64, 0)
            ),
            Some(((i32::MAX, 64, 0), (i32::MAX, 64, 0)))
        );
        assert_eq!(
            shifted_region_bounds(
                (i32::MAX, 64, 0),
                (0, 64, 0),
                (0, 64, 0),
                (1, 64, 0)
            ),
            None
        );
        // Origin is the far corner: shifting onto i32::MIN
        // underflows the near end the same way.
        assert_eq!(
            shifted_region_bounds(
                (i32::MIN, 64, 0),
                (1, 64, 0),
                (0, 64, 0),
                (1, 64, 0)
            ),
            None
        );
        let mut mock = Mock::new();
        for line in [
            "/clone 0 64 0 1 64 0 ~2147483647 64 0",
            "/clone 0 64 0 1 64 0 ~2147483647 64 0 force",
            "/clone 0 64 0 1 64 0 ~2147483647 64 0 move",
            "/testforblocks 0 64 0 1 64 0 ~2147483647 64 0",
            "/execute if blocks 0 64 0 1 64 0 ~2147483647 64 0 all run say yes",
        ] {
            let r = mock.run(line);
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages
                        .iter()
                        .any(|(_, m)| m.contains("out of range")),
                "{line} -> {:?} {:?}",
                r.messages,
                r.effects
            );
        }
        // Nothing was written at the wrapped position either.
        assert!(mock.blocks.is_empty(), "{:?}", mock.blocks);
        // A single block exactly on the edge still clones.
        let r = mock.run("/clone 0 64 0 0 64 0 ~2147483647 64 0");
        assert!(r.success, "{:?}", r.messages);
        assert!(mock.blocks.contains_key(&(i32::MAX, 64, 0)));
    }

    #[test]
    fn selector_hasitem_and_family_across_candidates() {
        // Alice holds stone + diamond, Bob only diamond, the
        // zombie neither: every hasitem group must hold per
        // candidate (groups are parsed once for the scan now,
        // so pin that they are not shared/mutated across
        // candidates), and repeated family= args must all hold.
        let mut mock = Mock::new();
        mock.snap.players[0].inventory[1] =
            Some(ItemStack::new("minecraft:diamond", 2, 0));
        mock.snap.players[1].inventory[0] =
            Some(ItemStack::new("minecraft:diamond", 3, 0));
        let r = mock.run(
            "/kill @a[hasitem=[{item=stone,quantity=2..},{item=diamond}]]",
        );
        assert_eq!(r.effects, vec![Effect::Kill { target: 1 }], "{:?}", r.messages);
        let r = mock.run("/kill @a[hasitem={item=diamond,quantity=3..}]");
        assert_eq!(r.effects, vec![Effect::Kill { target: 2 }], "{:?}", r.messages);
        let r = mock.run("/kill @a[family=mob,family=!monster]");
        assert_eq!(r.effects.len(), 2, "{:?}", r.messages);
        // Zombie is monster+undead, players are not monsters.
        let r = mock.run("/kill @e[family=monster,family=!undead]");
        assert!(r.effects.is_empty(), "{:?} {:?}", r.messages, r.effects);
    }

    #[test]
    fn random_extreme_bounds_do_not_overflow() {
        // Full i64 span: the 2^64 span used to truncate to a
        // zero u64 modulus and panic; every draw is in range
        // by construction, so this only has to return.
        let mut rng = Rng(0x5eed);
        for _ in 0..64 {
            let _ = rng.range_i64(i64::MIN, i64::MAX);
        }
        // Span wider than i64 (offset cast used to wrap and
        // overflow the addition in debug builds).
        for _ in 0..64 {
            let v = rng.range_i64(-5, i64::MAX);
            assert!(v >= -5, "{v}");
            let v = rng.range_i64(i64::MIN, 5);
            assert!(v <= 5, "{v}");
        }
        // Ordinary ranges keep their exact bounds.
        for _ in 0..64 {
            let v = rng.range_i64(3, 7);
            assert!((3..=7).contains(&v), "{v}");
        }
        assert_eq!(rng.range_i64(7, 7), 7);
        // Bare-number form at i64::MIN errors instead of
        // overflowing `v - 1` / rolling a wrapped range.
        let mut mock = Mock::new();
        let r = mock.run("/random value -9223372036854775808");
        assert!(!r.success, "{:?}", r.messages);
        assert!(r.effects.is_empty(), "{:?}", r.effects);
        // The neighbouring bare forms still behave: 1 rolls
        // only 0, 0 and negatives are range errors.
        assert!(mock.run("/random value 1").success);
        assert!(!mock.run("/random value 0").success);
        assert!(!mock.run("/random value -1").success);
    }

    #[test]
    fn selector_ref_filter_preserves_sort_ties_and_limit() {
        // selector_filter now scans references and clones only
        // the survivors after sort+limit (cloning the whole
        // pool, inventory vectors included, per selector token
        // was the cost), with the distance key computed once
        // per survivor instead of twice per comparison. Pin
        // the exact ordering that refactor must not change:
        // Bob (id 2, x=10.5) and Carol (id 4, x=-9.5) are
        // equidistant from Alice (id 1, x=0.5), Dave (id 5) is
        // furthest, the zombie (id 3) is in the @e pool only.
        let mut mock = Mock::new();
        mock.snap
            .players
            .push(EntityRef::new_player(4, "Carol", (-9.5, 64.0, 0.5)));
        mock.snap
            .players
            .push(EntityRef::new_player(5, "Dave", (20.5, 64.0, 0.5)));
        let sender = mock.snap.players[0].clone();
        let ids_of = |token: &str| {
            resolve_targets(&mock.snap, &sender, Some(token))
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        // Nearest: ties keep pool order (Bob before Carol).
        assert_eq!(ids_of("@p[c=3]"), vec![1, 2, 4]);
        assert_eq!(ids_of("@a[sort=nearest,limit=3]"), vec![1, 2, 4]);
        // Furthest: ties still keep pool order.
        assert_eq!(ids_of("@a[sort=furthest,limit=3]"), vec![5, 2, 4]);
        // c<0 sorts ascending then reverses, so ties flip.
        assert_eq!(ids_of("@p[c=-3]"), vec![5, 4, 2]);
        // Limit truncates after sorting, never before.
        assert_eq!(ids_of("@p[c=1]"), vec![1]);
        assert!(ids_of("@p[c=0]").is_empty());
        // @e pool still reaches entities; survivors are owned
        // clones, so mutating one cannot touch the snapshot.
        let mut zombies =
            resolve_entities(&mock.snap, &sender, "@e[type=zombie]");
        assert_eq!(
            zombies.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![3]
        );
        zombies[0].name = "mutated".into();
        assert_eq!(mock.snap.entities[0].name, "zombie");
    }

    #[test]
    fn selector_lazy_family_and_name_lookup_preserves_matches() {
        // selector_filter now computes `entity_families` and
        // the candidate name only when the selector actually
        // carries `type=#tag` / `family=` resp. `name=` (a
        // plain @e/@a scan paid the wide family string match
        // for every candidate). Pin every flag combination:
        // neither, each alone, and both together must match
        // exactly what the unconditional computation matched.
        let mock = Mock::new();
        let sender = mock.snap.players[0].clone();
        let entity_ids = |token: &str| {
            resolve_entities(&mock.snap, &sender, token)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        let player_ids = |token: &str| {
            resolve_targets(&mock.snap, &sender, Some(token))
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        // Neither flag: plain pools and a non-# type= (the
        // @a default type is minecraft:player, also non-#).
        assert_eq!(entity_ids("@e"), vec![1, 2, 3]);
        assert_eq!(player_ids("@a"), vec![1, 2]);
        assert_eq!(entity_ids("@e[type=zombie]"), vec![3]);
        // Families only, via type=#tag and via family=.
        assert_eq!(entity_ids("@e[type=#undead]"), vec![3]);
        assert_eq!(entity_ids("@e[family=monster]"), vec![3]);
        assert_eq!(player_ids("@a[family=mob]"), vec![1, 2]);
        // Name only.
        assert_eq!(entity_ids("@e[name=Alice]"), vec![1]);
        assert_eq!(entity_ids("@e[name=Bob]"), vec![2]);
        // Both flags together still intersect.
        assert_eq!(entity_ids("@e[name=Alice,family=mob]"), vec![1]);
        assert!(entity_ids("@e[name=Alice,type=#undead]").is_empty());
        assert_eq!(entity_ids("@e[name=Bob,family=!monster]"), vec![2]);
    }

    #[test]
    fn selector_argument_names_are_case_insensitive() {
        // Argument names are vocabulary like the @-kind: an
        // uppercase `TYPE=`/`FAMILY=` used to be stored
        // verbatim, every lookup missed it, and the filter
        // silently matched everyone (`/kill @e[TYPE=zombie]`
        // killed all). Values keep their case (name=/tag=);
        // `family=` values are vocabulary and fold in
        // `selector_filter` (pinned below).
        let sel = parse_selector(
            "@E[TYPE=zombie,NAME=Alice,FAMILY=monster,tag=KeepCase]",
        );
        assert_eq!(sel.kind, "@e");
        assert_eq!(sel.arg("type"), Some("zombie"));
        assert_eq!(sel.arg("name"), Some("Alice"));
        assert_eq!(sel.arg("family"), Some("monster"));
        assert_eq!(sel.arg("tag"), Some("KeepCase"));
        // Production effect: the filters actually apply.
        let mock = Mock::new();
        let sender = mock.snap.players[0].clone();
        let entity_ids = |token: &str| {
            resolve_entities(&mock.snap, &sender, token)
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(entity_ids("@e[TYPE=zombie]"), vec![3]);
        assert_eq!(entity_ids("@e[FAMILY=monster]"), vec![3]);
        assert_eq!(entity_ids("@e[NAME=Alice]"), vec![1]);
        // Family values fold too: the positive form used to
        // match nothing and the negated form failed to
        // exclude the zombie (id 3), so a negated kill still
        // killed monsters. Lowercase behaviour is unchanged
        // (pinned by the lazy-family test above).
        assert_eq!(entity_ids("@e[family=Monster]"), vec![3]);
        assert_eq!(entity_ids("@e[family=!MONSTER]"), vec![1, 2]);
        assert_eq!(
            entity_ids("@e[family=MOB,family=!Undead]"),
            vec![1, 2]
        );
    }

    #[test]
    fn chunk_rectangle_caps_reject_before_materialising() {
        // 0..=160000 blocks is 10001 chunks per axis
        // (100020001 chunks): both commands must reject by
        // count, not after building that rectangle.
        let mut mock = Mock::new();
        let r = mock.run("/tickingarea add 0 64 0 160000 64 160000");
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        assert!(
            r.messages[0].1.contains("100020001 chunks (max 100)"),
            "{:?}",
            r.messages
        );
        let r = mock.run("/forceload add 0 0 160000 160000");
        assert!(!r.success && r.effects.is_empty(), "{:?}", r.messages);
        assert!(
            r.messages[0].1.contains("Too many chunks (max 256"),
            "{:?}",
            r.messages
        );
        assert!(mock.snap.forceload_chunks.is_empty());
    }

    #[test]
    fn structure_load_rejects_corrupt_storage_and_edge_overflow() {
        // The stored encoding is reachable through
        // `/data modify storage velors:commands
        // structure:<name> set value "..."`, so load must not
        // trust it: a crafted size overflowed size.0*size.2,
        // a run count of i64::MAX looped near-endlessly for a
        // 1-block volume, a crafted entity coord overflowed
        // the mirror subtraction, and a valid 2-wide structure
        // loaded onto i32::MAX overflowed origin+tx (writing
        // at the wrapped opposite edge in release builds).
        let mut mock = Mock::new();
        let inject = |mock: &mut Mock, value: &str| {
            mock.snap.storage_data = vec![(
                BEDROCK_COMMAND_STORAGE.to_string(),
                vec![("structure:evil".to_string(), value.to_string())],
            )];
        };
        for value in [
            // Volume far past the save cap; size.0*size.2
            // alone overflowed i64 in the placement loop.
            "v1;size=9223372036854775807,1,9223372036854775807;palette=minecraft:stone;runs=0:1;entities=",
            // Runs summing past the volume: near-endless loop.
            "v1;size=1,1,1;palette=minecraft:stone;runs=0:9223372036854775807;entities=",
            // Non-positive run count and out-of-range palette.
            "v1;size=1,1,1;palette=minecraft:stone;runs=0:-1;entities=",
            "v1;size=1,1,1;palette=minecraft:stone;runs=5:1;entities=",
        ] {
            inject(&mut mock, value);
            let r = mock.run("/structure load evil 0 64 0");
            assert!(
                !r.success
                    && r.effects.is_empty()
                    && r.messages[0].1.contains("is corrupt"),
                "{value} -> {:?} {:?}",
                r.messages,
                r.effects
            );
        }
        assert!(mock.blocks.is_empty(), "{:?}", mock.blocks);
        // Crafted entity coord: skipped, no summon, no overflow
        // in the mirror transform; the valid block still loads.
        inject(
            &mut mock,
            "v1;size=1,1,1;palette=minecraft:stone;runs=0:1;entities=minecraft:zombie@-1e30,0.00,0.00",
        );
        let r = mock.run(
            "/structure load evil 0 64 0 0_degrees x block_by_block 0 true true",
        );
        assert!(r.success, "{:?}", r.messages);
        assert!(
            !r.effects
                .iter()
                .any(|e| matches!(e, Effect::Summon { .. })),
            "{:?}",
            r.effects
        );
        assert_eq!(mock.blocks[&(0, 64, 0)], "minecraft:stone");
        mock.blocks.clear();
        // Valid 2-wide structure onto i32::MAX: rejected before
        // any write (nothing at the wrapped i32::MIN either).
        inject(
            &mut mock,
            "v1;size=2,1,1;palette=minecraft:stone;runs=0:2;entities=",
        );
        let r = mock.run("/structure load evil ~2147483647 64 0");
        assert!(
            !r.success
                && r.effects.is_empty()
                && r.messages[0].1.contains("out of range"),
            "{:?} {:?}",
            r.messages,
            r.effects
        );
        assert!(mock.blocks.is_empty(), "{:?}", mock.blocks);
        // Rotated 90 degrees the footprint is 1 wide x 2 deep,
        // so the same edge origin fits and places both blocks.
        let r = mock.run(
            "/structure load evil ~2147483647 64 0 90_degrees none",
        );
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(i32::MAX, 64, 0)], "minecraft:stone");
        assert_eq!(mock.blocks[&(i32::MAX, 64, 1)], "minecraft:stone");
        // Ordinary load is unchanged.
        mock.blocks.clear();
        let r = mock.run("/structure load evil 10 64 10");
        assert!(r.success, "{:?}", r.messages);
        assert_eq!(mock.blocks[&(10, 64, 10)], "minecraft:stone");
        assert_eq!(mock.blocks[&(11, 64, 10)], "minecraft:stone");
        assert_eq!(status_counts(), (44, 68, 5));
        assert_eq!(PACKET_ONLY_COMMANDS.len(), 13);
    }
}
