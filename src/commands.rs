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
//! Implementation status mirrors Python's COMMAND_STATUS exactly:
//! 52 full, 31 partial, 4 unsupported (datapack/function/publish/
//! return — honest errors, like Python).

use crate::inventory::{self, Inventory, SlotRef};
use crate::packets::{
    self, AvailableCommandsDef, BlockPos, CommandDef, CommandParam, CommandParamKind,
    GameRuleValue, ItemStack, Vec3,
};
use crate::registry::{registry, StateValue};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Static command definitions (generated verbatim from server.py)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// Raw ARG_* type value (see packets::ARG_*).
    Type(u32),
    Enum(&'static str),
    SoftEnum(&'static str),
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

// ---- generated verbatim from server.py COMMAND_DEFS (87) ----
pub static COMMAND_DEFS: &[StaticCommandDef] = &[
    ("gamemode", "Sets a player's game mode", 1, &["gm"], &[&[("gameMode", ParamKind::Enum("GameMode"), false), ("player", ParamKind::Type(8), true)]]),
    ("give", "Gives an item to a player", 1, &[], &[&[("player", ParamKind::Type(8), false), ("itemName", ParamKind::SoftEnum("Item"), false), ("amount", ParamKind::Type(1), true), ("data", ParamKind::Type(1), true)]]),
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
    ("damage", "Applies damage to entities", 1, &[], &[&[("target", ParamKind::Type(8), false), ("amount", ParamKind::Type(3), false), ("damageType", ParamKind::Type(56), true)]]),
    ("data", "Gets, merges, modifies or removes entity/block data", 1, &[], &[&[("action", ParamKind::Enum("DataAction"), false), ("target", ParamKind::Enum("DataTarget"), false), ("path", ParamKind::Type(68), true)]]),
    ("datapack", "Controls loaded data packs", 1, &[], &[&[("action", ParamKind::Enum("DatapackAction"), false), ("name", ParamKind::Type(56), true)]]),
    ("debug", "Starts or stops a debug profiling session", 1, &[], &[&[("action", ParamKind::Enum("DebugAction"), false)]]),
    ("defaultgamemode", "Sets the default game mode", 1, &[], &[&[("gameMode", ParamKind::Enum("GameMode"), false)]]),
    ("deop", "Revokes operator status", 1, &[], &[&[("player", ParamKind::SoftEnum("Player"), false)]]),
    ("effect", "Adds or removes status effects", 1, &[], &[&[("action", ParamKind::Enum("EffectAction"), false), ("player", ParamKind::Type(8), false), ("effect", ParamKind::Enum("Effect"), true), ("seconds", ParamKind::Type(1), true), ("amplifier", ParamKind::Type(1), true), ("hideParticles", ParamKind::Enum("Boolean"), true)]]),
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
    ("particle", "Creates particles", 1, &[], &[&[("name", ParamKind::SoftEnum("Particle"), false), ("pos", ParamKind::Type(65), true), ("count", ParamKind::Type(1), true)]]),
    ("perf", "Captures performance metrics", 1, &[], &[&[("action", ParamKind::Enum("DebugAction"), false)]]),
    ("place", "Places a structure or feature", 1, &[], &[&[("type", ParamKind::Enum("PlaceType"), false), ("name", ParamKind::Type(56), false), ("pos", ParamKind::Type(64), true)]]),
    ("playsound", "Plays a sound", 1, &[], &[&[("sound", ParamKind::SoftEnum("Sound"), false), ("source", ParamKind::Type(56), true), ("player", ParamKind::Type(8), true), ("pos", ParamKind::Type(65), true), ("volume", ParamKind::Type(3), true), ("pitch", ParamKind::Type(3), true)]]),
    ("publish", "Opens a singleplayer world to LAN", 1, &[], &[&[]]),
    ("random", "Rolls a random number", 0, &[], &[&[("action", ParamKind::Enum("RandomAction"), false), ("range", ParamKind::Type(56), true)]]),
    ("recipe", "Gives or takes crafting recipes", 1, &[], &[&[("action", ParamKind::Enum("RecipeAction"), false), ("player", ParamKind::Type(8), false), ("recipe", ParamKind::Type(56), true)]]),
    ("reload", "Reloads server configuration and plugins", 1, &["rl"], &[&[]]),
    ("return", "Returns a value from a function", 1, &[], &[&[("value", ParamKind::Type(1), true)]]),
    ("ride", "Makes entities ride other entities", 1, &[], &[&[("target", ParamKind::Type(8), false), ("action", ParamKind::Enum("RideAction"), false), ("vehicle", ParamKind::Type(8), true)]]),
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
    ("stopsound", "Stops a sound", 1, &[], &[&[("player", ParamKind::Type(8), false), ("source", ParamKind::Type(56), true), ("sound", ParamKind::SoftEnum("Sound"), true)]]),
    ("summon", "Summons an entity", 1, &[], &[&[("entity", ParamKind::SoftEnum("Entity"), false), ("pos", ParamKind::Type(65), true)]]),
    ("tag", "Controls entity tags", 1, &[], &[&[("target", ParamKind::Type(8), false), ("action", ParamKind::Enum("TagAction"), false), ("name", ParamKind::Type(56), true)]]),
    ("team", "Manages teams", 1, &[], &[&[("action", ParamKind::Enum("TeamAction"), false), ("team", ParamKind::Type(56), true), ("args", ParamKind::Type(68), true)]]),
    ("teammsg", "Sends a message to your team", 0, &["tm"], &[&[("message", ParamKind::Type(68), false)]]),
    ("tellraw", "Sends a JSON text message to players", 1, &[], &[&[("player", ParamKind::Type(8), false), ("message", ParamKind::Type(68), false)]]),
    ("tick", "Controls the tick rate", 1, &[], &[&[("action", ParamKind::Enum("TickAction"), false), ("value", ParamKind::Type(56), true)]]),
    ("title", "Manages screen titles", 1, &[], &[&[("player", ParamKind::Type(8), false), ("action", ParamKind::Enum("TitleAction"), false), ("text", ParamKind::Type(68), true)]]),
    ("transfer", "Transfers a player to another server", 1, &[], &[&[("address", ParamKind::Type(56), false), ("port", ParamKind::Type(1), true), ("player", ParamKind::Type(8), true)]]),
    ("trigger", "Sets a trigger scoreboard objective", 0, &[], &[&[("objective", ParamKind::Type(56), false), ("action", ParamKind::Enum("TriggerAction"), true), ("value", ParamKind::Type(1), true)]]),
    ("whitelist", "Manages the server whitelist", 1, &[], &[&[("action", ParamKind::Enum("WhitelistAction"), false), ("player", ParamKind::SoftEnum("Player"), true)]]),
    ("worldborder", "Manages the world border", 1, &[], &[&[("action", ParamKind::Enum("WorldborderAction"), false), ("value", ParamKind::Type(68), true)]]),
    ("xp", "Adds or removes experience", 1, &["experience"], &[&[("action", ParamKind::Enum("XpAction"), false), ("player", ParamKind::Type(8), false), ("amount", ParamKind::Type(1), true), ("type", ParamKind::Enum("XpType"), true)]]),
    ("plugins", "Lists the plugins running on the server", 0, &["pl"], &[&[]]),
    ("version", "Displays server version information", 0, &["ver", "about"], &[&[("plugin", ParamKind::Type(56), true)]]),
    ("restart", "Restarts the server", 1, &[], &[&[]]),
    ("timings", "Manages performance profiling reports", 1, &[], &[&[("action", ParamKind::Enum("TimingsAction"), true)]]),
    ("tps", "Displays server ticks per second", 1, &[], &[&[]]),
    ("mspt", "Displays milliseconds per tick", 1, &[], &[&[]]),
    ("spark", "Performance profiler", 1, &[], &[&[("action", ParamKind::Enum("SparkAction"), true), ("args", ParamKind::Type(68), true)]]),
    ("paper", "Paper server commands", 1, &[], &[&[("action", ParamKind::Enum("PaperAction"), false), ("args", ParamKind::Type(68), true)]]),
];

pub static COMMAND_ENUMS: &[(&str, &[&str])] = &[
    ("GameMode", &["survival", "creative", "adventure", "spectator", "0", "1", "2", "3", "s", "c", "a"]),
    ("TimeAction", &["set", "add"]),
    ("TimeSet", &["set"]),
    ("TimeSpec", &["day", "night", "noon", "midnight", "sunrise", "sunset"]),
    ("TimeQuery", &["query"]),
    ("TimeQueryType", &["daytime", "gametime", "day"]),
    ("Weather", &["clear", "rain", "thunder"]),
    ("Difficulty", &["peaceful", "easy", "normal", "hard", "0", "1", "2", "3"]),
    ("GameRule", &["commandblockoutput", "dodaylightcycle", "doentitydrops", "dofiretick", "doimmediaterespawn", "doinsomnia", "domobloot", "domobspawning", "dotiledrops", "doweathercycle", "drowningdamage", "falldamage", "firedamage", "freezedamage", "keepinventory", "maxcommandchainlength", "mobgriefing", "naturalregeneration", "pvp", "randomtickspeed", "respawnblocksexplode", "sendcommandfeedback", "showcoordinates", "showdeathmessages", "spawnradius", "tntexplodes"]),
    ("Boolean", &["true", "false"]),
    ("Effect", &["absorption", "bad_omen", "blindness", "conduit_power", "darkness", "fatal_poison", "fire_resistance", "haste", "health_boost", "hero_of_the_village", "hunger", "instant_damage", "instant_health", "invisibility", "jump_boost", "levitation", "mining_fatigue", "nausea", "night_vision", "poison", "regeneration", "resistance", "saturation", "slow_falling", "slowness", "speed", "strength", "water_breathing", "weakness", "wither"]),
    ("EffectAction", &["give", "clear"]),
    ("Enchantment", &["aqua_affinity", "bane_of_arthropods", "blast_protection", "breach", "channeling", "curse_of_binding", "curse_of_vanishing", "density", "depth_strider", "efficiency", "feather_falling", "fire_aspect", "fire_protection", "flame", "fortune", "frost_walker", "impaling", "infinity", "knockback", "looting", "loyalty", "luck_of_the_sea", "lure", "mending", "multishot", "piercing", "power", "projectile_protection", "protection", "punch", "quick_charge", "respiration", "riptide", "sharpness", "silk_touch", "smite", "soul_speed", "sweeping_edge", "swift_sneak", "thorns", "unbreaking", "wind_burst"]),
    ("Attribute", &["armor", "armor_toughness", "attack_damage", "attack_speed", "block_break_speed", "follow_range", "gravity", "jump_strength", "knockback_resistance", "luck", "max_health", "movement_speed", "safe_fall_distance", "scale"]),
    ("AttributeAction", &["get", "base", "modifier"]),
    ("AdvancementAction", &["grant", "revoke", "test"]),
    ("BanlistType", &["players", "ips"]),
    ("BossbarAction", &["add", "remove", "list", "get", "set"]),
    ("CloneMode", &["replace", "masked", "filtered", "force", "move", "normal"]),
    ("DataAction", &["get", "merge", "modify", "remove"]),
    ("DataTarget", &["entity", "block", "storage"]),
    ("DatapackAction", &["list", "enable", "disable"]),
    ("DebugAction", &["start", "stop", "report"]),
    ("FillMode", &["replace", "destroy", "keep", "hollow", "outline", "strict"]),
    ("SetblockMode", &["replace", "destroy", "keep", "strict"]),
    ("ForceloadAction", &["add", "remove", "query"]),
    ("ItemAction", &["replace", "modify"]),
    ("LocateType", &["structure", "biome", "poi"]),
    ("Dimension", &["overworld", "nether", "the_end", "minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"]),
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
    ("TriggerAction", &["add", "set"]),
    ("WhitelistAction", &["on", "off", "add", "remove", "list", "reload"]),
    ("WorldborderAction", &["set", "add", "center", "damage", "warning", "get"]),
    ("XpAction", &["add", "set", "query"]),
    ("XpType", &["levels", "points"]),
    ("TimingsAction", &["on", "off", "paste", "report", "reset", "merged"]),
    ("SparkAction", &["tps", "healthreport", "profiler", "gc", "heapdump"]),
    ("PaperAction", &["version", "reload", "chunkinfo", "entity", "dumpitem", "dumpplugins", "mobcaps", "playermobcaps", "fixlight", "holderinfo", "debug", "heap", "syncloadinfo", "dumplisteners"]),
];

pub static COMMAND_STATUS: &[(&str, &str)] = &[
    ("advancement", "partial: grant/revoke/test stored per player; no criteria engine or advancement UI"),
    ("attribute", "partial: base get/set + modifiers stored and applied for movement/max-health/attack/knockback/follow-range"),
    ("bossbar", "partial: real BossEvent packets; bar is not tied to a living boss entity"),
    ("data", "partial: get entity/block/storage, merge/modify/remove on storage and player fields; no full NBT tree"),
    ("datapack", "unsupported: this server has no datapack loader; only the built-in pack exists"),
    ("debug", "partial: real tick-time profiling report; no Java debug profiler"),
    ("enchant", "partial: enchantments stored on the item and applied where this server simulates them; client tooltip NBT is not encoded"),
    ("execute", "partial: as/at/positioned/in/if/unless/run subset"),
    ("dimension", "travel to overworld/nether/the_end (portal rules for coordinates); added for dimension testing"),
    ("function", "unsupported: no datapack functions exist to run"),
    ("item", "partial: replace/modify entity slots; block containers are not implemented"),
    ("jfr", "partial: tick-time report; no Java Flight Recorder"),
    ("loot", "partial: built-in loot tables only, not datapack tables"),
    ("perf", "partial: tick-time report; no Java perf profiler"),
    ("place", "partial: structure/feature placement from the generator; template/jigsaw unsupported"),
    ("publish", "unsupported: this is already a dedicated server"),
    ("recipe", "partial: give/take stored per player; no crafting UI"),
    ("reload", "full: re-reads server.properties + whitelist/ops/bans, rescans pack folders, flushes chunk cache"),
    ("restart", "partial: saves, then re-executes the server process; under Pydroid this may need a manual restart"),
    ("return", "unsupported outside a datapack function"),
    ("ride", "partial: real SetActorLink packets; no vehicle physics"),
    ("save-all", "partial: JSON snapshot of edits/rules/bans/ops next to server.py; not a vanilla world folder"),
    ("schedule", "partial: schedule clear works; scheduling datapack functions is unsupported (none exist)"),
    ("scoreboard", "partial: objectives/players/display with real scoreboard packets; criteria are dummy/trigger only"),
    ("spectate", "partial: spectator mode + teleport to target; no true first-person spectating"),
    ("summon", "partial: 30 mobs with full AI; other types gravity only"),
    ("team", "partial: teams/membership/prefix stored; no friendly-fire or collision rules"),
    ("tick", "partial: rate/freeze/step/sprint/query on the tick loop"),
    ("timings", "partial: real tick timings; deprecated in Paper too"),
    ("spark", "partial: tps/healthreport/gc from real measurements; no sampling profiler"),
    ("paper", "partial: version/reload/chunkinfo/entity/dumpitem/dumpplugins/mobcaps from real server state; JVM-only subcommands report honestly"),
    ("fillbiome", "partial: biome overrides stored and sent in chunks; terrain/decoration do not regenerate"),
    ("locate", "partial: structure/biome search over the generator; poi unsupported"),
    ("worldborder", "partial: size/center/damage/warning enforced by damage ticks; no border wall rendering"),
    ("transfer", "partial: real Transfer packet to another server"),
];
pub static SUMMONABLE_ENTITIES: &[&str] = &["zombie", "husk", "drowned", "skeleton", "stray", "wither_skeleton", "zombified_piglin", "magma_cube", "creeper", "spider", "enderman", "pig", "cow", "sheep", "chicken", "horse", "wolf", "cat", "villager", "iron_golem", "snow_golem", "slime", "magma_cube", "blaze", "ghast", "witch", "pillager", "vindicator", "evoker", "ravager", "warden", "ender_dragon", "wither", "bat", "bee", "fox", "frog", "goat", "llama", "panda", "polar_bear", "rabbit", "turtle", "squid", "cod", "salmon", "piglin", "hoglin", "shulker", "silverfish", "endermite", "dolphin", "axolotl", "allay", "armadillo", "camel", "sniffer", "breeze", "bogged", "armadillo", "tnt", "arrow", "snowball", "egg", "ender_pearl", "experience_orb", "item", "falling_block", "armor_stand", "boat", "minecart", "fireball", "small_fireball", "trident", "fishing_hook", "lightning_bolt", "area_effect_cloud", "marker", "interaction", "text_display", "block_display", "item_display"];
pub static COMMON_SOUNDS: &[&str] = &["random.levelup", "random.orb", "random.pop", "random.click", "random.explode", "random.anvil_land", "random.bow", "random.eat", "random.drink", "random.door_open", "random.door_close", "random.chestopen", "random.chestclosed", "random.fizz", "random.splash", "mob.zombie.say", "mob.skeleton.say", "mob.creeper.say", "mob.pig.say", "mob.cow.say", "mob.cat.meow", "mob.wolf.bark", "note.harp", "note.bd", "note.snare", "note.hat", "note.bass", "ambient.weather.thunder", "ambient.weather.rain", "fire.fire", "liquid.water", "entity.player.levelup", "entity.experience_orb.pickup", "block.anvil.land", "ui.button.click"];
pub static COMMON_PARTICLES: &[&str] = &["minecraft:basic_flame_particle", "minecraft:basic_smoke_particle", "minecraft:heart_particle", "minecraft:critical_hit_emitter", "minecraft:explosion_particle", "minecraft:water_splash_particle", "minecraft:lava_particle", "minecraft:portal_particle", "minecraft:endrod", "minecraft:villager_happy", "minecraft:villager_angry", "minecraft:note_particle", "minecraft:enchanting_table_particle", "minecraft:mob_portal", "minecraft:totem_particle", "minecraft:soul_particle", "minecraft:sonic_explosion", "minecraft:falling_border_dust_particle"];
pub static ENCHANTMENTS: &[(&str, i32)] = &[("protection",4), ("fire_protection",4), ("feather_falling",4), ("blast_protection",4), ("projectile_protection",4), ("thorns",3), ("respiration",3), ("depth_strider",3), ("aqua_affinity",1), ("sharpness",5), ("smite",5), ("bane_of_arthropods",5), ("knockback",2), ("fire_aspect",2), ("looting",3), ("sweeping_edge",3), ("efficiency",5), ("silk_touch",1), ("unbreaking",3), ("fortune",3), ("power",5), ("punch",2), ("flame",1), ("infinity",1), ("luck_of_the_sea",3), ("lure",3), ("frost_walker",2), ("mending",1), ("curse_of_binding",1), ("curse_of_vanishing",1), ("impaling",5), ("riptide",3), ("loyalty",3), ("channeling",1), ("multishot",1), ("quick_charge",3), ("piercing",4), ("soul_speed",3), ("swift_sneak",3), ("wind_burst",3), ("density",5), ("breach",4)];
pub static ATTRIBUTE_NAMES: &[(&str, &str)] = &[("max_health","minecraft:health"), ("movement_speed","minecraft:movement"), ("attack_damage","minecraft:attack_damage"), ("knockback_resistance","minecraft:knockback_resistance"), ("follow_range","minecraft:follow_range"), ("armor","minecraft:armor"), ("armor_toughness","minecraft:armor_toughness"), ("attack_speed","minecraft:attack_speed"), ("luck","minecraft:luck"), ("scale","minecraft:scale"), ("gravity","minecraft:gravity"), ("jump_strength","minecraft:jump_strength"), ("block_break_speed","minecraft:block_break_speed"), ("safe_fall_distance","minecraft:safe_fall_distance")];
pub static STRUCTURE_ALIASES: &[(&str, &str)] = &[("village","village"), ("village_plains","village"), ("village_desert","village"), ("village_savanna","village"), ("village_snowy","village"), ("village_taiga","village"), ("desert_pyramid","desert_temple"), ("desert_temple","desert_temple"), ("jungle_pyramid","jungle_temple"), ("jungle_temple","jungle_temple"), ("pillager_outpost","pillager_outpost"), ("outpost","pillager_outpost"), ("mansion","woodland_mansion"), ("woodland_mansion","woodland_mansion"), ("monument","ocean_monument"), ("ocean_monument","ocean_monument"), ("ocean_ruin","ocean_ruin"), ("ocean_ruin_warm","ocean_ruin"), ("ocean_ruin_cold","ocean_ruin"), ("shipwreck","shipwreck"), ("igloo","igloo"), ("swamp_hut","witch_hut"), ("witch_hut","witch_hut"), ("ruined_portal","ruined_portal"), ("ancient_city","ancient_city"), ("trail_ruins","trail_ruins"), ("mineshaft","mineshaft"), ("stronghold","stronghold"), ("fossil","fossil"), ("fortress","nether_fortress"), ("nether_fortress","nether_fortress"), ("bastion_remnant","bastion_remnant"), ("bastion","bastion_remnant"), ("end_city","end_city"), ("buried_treasure","buried_treasure"), ("trial_chambers","trial_chambers"), ("trial_chamber","trial_chambers")];
pub static EFFECT_ALIASES: &[(&str, &str)] = &[("jump","jump_boost"), ("fatigue","mining_fatigue"), ("healing","instant_health"), ("harming","instant_damage"), ("confusion","nausea"), ("regen","regeneration"), ("damage_resistance","resistance"), ("village_hero","hero_of_the_village")];
pub static BIOME_NAMES: &[(i32, &str)] = &[(0,"ocean"), (1,"plains"), (2,"desert"), (3,"windswept_hills"), (4,"forest"), (5,"taiga"), (6,"swamp"), (7,"river"), (11,"frozen_river"), (12,"snowy_plains"), (13,"snowy_mountains"), (14,"mushroom_fields"), (16,"beach"), (17,"desert_hills"), (18,"forest_hills"), (19,"taiga_hills"), (20,"windswept_gravelly_hills"), (21,"jungle"), (22,"jungle_hills"), (23,"sparse_jungle"), (24,"deep_ocean"), (25,"stony_shore"), (26,"snowy_beach"), (27,"birch_forest"), (28,"birch_forest_hills"), (29,"dark_forest"), (30,"snowy_taiga"), (31,"snowy_taiga_hills"), (32,"old_growth_pine_taiga"), (33,"old_growth_pine_hills"), (34,"windswept_forest"), (35,"savanna"), (36,"savanna_plateau"), (37,"badlands"), (38,"wooded_badlands"), (39,"badlands_plateau"), (40,"warm_ocean"), (41,"deep_warm_ocean"), (42,"lukewarm_ocean"), (43,"deep_lukewarm_ocean"), (44,"cold_ocean"), (45,"deep_cold_ocean"), (46,"frozen_ocean"), (47,"deep_frozen_ocean"), (48,"bamboo_jungle"), (49,"bamboo_jungle_hills"), (129,"sunflower_plains"), (132,"flower_forest"), (140,"ice_spikes"), (160,"old_growth_spruce_taiga"), (163,"windswept_savanna"), (165,"eroded_badlands"), (182,"jagged_peaks"), (183,"frozen_peaks"), (184,"snowy_slopes"), (185,"grove"), (186,"meadow"), (187,"lush_caves"), (188,"dripstone_caves"), (189,"stony_peaks"), (190,"deep_dark"), (191,"mangrove_swamp"), (192,"cherry_grove"), (193,"pale_garden"), (8,"nether_wastes"), (9,"the_end"), (178,"soul_sand_valley"), (179,"crimson_forest"), (180,"warped_forest"), (181,"basalt_deltas")];

/// Look up a command definition by canonical name.
pub fn command_def(name: &str) -> Option<&'static StaticCommandDef> {
    COMMAND_DEFS.iter().find(|d| d.0 == name)
}

/// Alias -> canonical name (Python execute_command aliases).
pub fn canonical_command_name(raw: &str) -> &str {
    match raw {
        "teleport" => "tp",
        "gm" => "gamemode",
        "?" => "help",
        "experience" => "xp",
        "tell" | "w" => "msg",
        "tm" => "teammsg",
        "ver" | "about" => "version",
        "pl" => "plugins",
        "rl" => "reload",
        other => other,
    }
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
    match command_status(name) {
        None => ImplementationStatus::Full,
        Some(s) if s.starts_with("unsupported") => ImplementationStatus::Unsupported,
        Some(_) => ImplementationStatus::Partial,
    }
}

/// (full, partial, unsupported) counts over all 87 commands.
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

/// packets::CommandDef list for AvailableCommands.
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

/// Full AvailableCommands payload data (Python available_commands_packet
/// inputs): enums + soft enums (Item/Player/Block/Entity/Biome/Sound/
/// Particle) + the 87 command defs.
pub fn available_commands_def(player_names: &[String]) -> AvailableCommandsDef {
    available_commands_def_with(player_names, Vec::new())
}

/// AvailableCommands plus extra (plugin) command definitions.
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
    let mut entity_names: Vec<String> = SUMMONABLE_ENTITIES
        .iter()
        .map(|e| format!("minecraft:{}", e))
        .collect();
    entity_names.push("minecraft:player".into());
    let mut biome_names: Vec<String> = BIOME_NAMES
        .iter()
        .map(|(_, n)| format!("minecraft:{}", n))
        .collect();
    biome_names.sort();
    biome_names.dedup();
    AvailableCommandsDef {
        enums: COMMAND_ENUMS
            .iter()
            .map(|(n, vs)| (n.to_string(), vs.iter().map(|v| v.to_string()).collect()))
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
        commands: {
            let mut cmds = command_defs();
            cmds.extend(extra_commands);
            cmds
        },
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
            op: true,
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
    match name {
        "max_health" => 20.0,
        "movement_speed" => 0.1,
        "attack_damage" => 1.0,
        "knockback_resistance" => 0.0,
        "follow_range" => 16.0,
        "armor" => 0.0,
        "armor_toughness" => 0.0,
        "attack_speed" => 4.0,
        "luck" => 0.0,
        "scale" => 1.0,
        "gravity" => 0.08,
        "jump_strength" => 0.42,
        "block_break_speed" => 1.0,
        "safe_fall_distance" => 3.0,
        _ => 0.0,
    }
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

#[derive(Clone, Debug, PartialEq)]
pub struct WorldBorder {
    pub size: f64,
    pub center: (f64, f64),
    pub damage_amount: f64,
    pub damage_buffer: f64,
    pub warning_distance: i64,
    pub warning_time: i64,
}

impl Default for WorldBorder {
    fn default() -> Self {
        Self {
            size: 59_999_968.0,
            center: (0.0, 0.0),
            damage_amount: 0.2,
            damage_buffer: 5.0,
            warning_distance: 5,
            warning_time: 15,
        }
    }
}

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
            gamerules: packets::default_gamerules(),
            world_spawn: (8.5, 4.0, 8.5),
            default_gamemode: 0,
            max_players: 20,
            port: 19132,
            software_version: "velors".into(),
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
        }
    }
}

impl ContextSnapshot {
    pub fn sender(&self) -> Option<&EntityRef> {
        self.players
            .iter()
            .chain(self.entities.iter())
            .find(|e| e.id == self.sender_id)
            .or_else(|| self.players.first())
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
    RandomReset { sequence: String },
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
}

/// Python `_parse_selector`, with top-level comma splitting so
/// scores={...} values survive.
pub fn parse_selector(token: &str) -> Selector {
    if !token.contains('[') {
        return Selector {
            kind: token.to_lowercase(),
            args: Vec::new(),
        };
    }
    let kind = token.split('[').next().unwrap_or("").to_lowercase();
    let inner = token[token.find('[').unwrap() + 1..].trim_end_matches(']');
    let mut args = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    let mut pieces = Vec::new();
    for ch in inner.chars() {
        match ch {
            '{' | '[' => {
                depth += 1;
                current.push(ch);
            }
            '}' | ']' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => pieces.push(std::mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    for piece in pieces {
        if let Some((key, value)) = piece.split_once('=') {
            args.push((
                key.trim().to_string(),
                value.trim().trim_matches('"').to_string(),
            ));
        }
    }
    Selector { kind, args }
}

/// Python `_parse_coord`: absolute, ~relative, ^local (treated as
/// relative, like Python).
pub fn parse_coord(token: &str, base: f32) -> Option<f32> {
    if let Some(rest) = token.strip_prefix('~') {
        if rest.is_empty() {
            Some(base)
        } else {
            rest.parse::<f32>().ok().map(|v| base + v)
        }
    } else if let Some(rest) = token.strip_prefix('^') {
        if rest.is_empty() {
            Some(base)
        } else {
            rest.parse::<f32>().ok().map(|v| base + v)
        }
    } else {
        token.parse::<f32>().ok()
    }
}

/// Python `_parse_block_arg`: 'minecraft:stone' / 'oak_log[axis=y]'
/// -> (name, states) with Java->Bedrock state-name mapping.
pub fn parse_block_arg(token: &str) -> Result<(String, Vec<(String, String)>), String> {
    let (mut name, mut states) = (token.to_string(), Vec::new());
    if let Some((n, rest)) = token.split_once('[') {
        name = n.to_string();
        let inner = rest.trim_end_matches(']');
        for piece in inner.split(',') {
            if let Some((key, value)) = piece.split_once('=') {
                let key = match key.trim().trim_matches('"') {
                    "axis" => "pillar_axis",
                    "half" => "vertical_half",
                    "facing" => "minecraft:cardinal_direction",
                    other => other,
                };
                states.push((key.to_string(),
                             value.trim().trim_matches('"').to_string()));
            }
        }
    }
    if !name.contains(':') {
        name = format!("minecraft:{}", name);
    }
    if !registry().blocks.contains_key(&name) {
        return Err(format!("Unknown block: {}", token));
    }
    Ok((name, states))
}

/// Bedrock block-state argument: `["minecraft:cardinal_direction"
/// ="east","open_bit"=true]` as its own command token
/// (072-wave2-D: setblock/fill ignored it, so repeater/comparator/
/// piston always decoded with default south/down states).
pub fn parse_block_states_arg(token: &str)
    -> Vec<(String, String)>
{
    let inner = token.trim().trim_start_matches('[')
        .trim_end_matches(']');
    let mut out = Vec::new();
    for piece in inner.split(',') {
        if let Some((key, value)) = piece.split_once('=') {
            let key = key.trim().trim_matches('"');
            let key = match key {
                "axis" => "pillar_axis",
                "half" => "vertical_half",
                "facing" => "minecraft:cardinal_direction",
                other => other,
            };
            out.push((key.to_string(),
                      value.trim().trim_matches('"').to_string()));
        }
    }
    out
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
                _ => match v.parse::<i64>() {
                    Ok(i) => StateValue::Int(i),
                    Err(_) => StateValue::Str(v.clone()),
                },
            };
            if let Some(d) = def {
                if let Some(i) = d.state_keys.iter()
                    .position(|x| *x == key)
                {
                    match (&d.states[d.default_index][i], &value) {
                        (StateValue::Int(_), StateValue::Str(sv)) => {
                            let dir = match sv.as_str() {
                                "down" => Some(0),
                                "up" => Some(1),
                                "north" => Some(2),
                                "south" => Some(3),
                                "west" => Some(4),
                                "east" => Some(5),
                                _ => None,
                            };
                            if let Some(dir) = dir {
                                value = StateValue::Int(dir);
                            }
                        }
                        (StateValue::Str(_), StateValue::Int(iv)) => {
                            let dir = match iv {
                                0 => Some("down"),
                                1 => Some("up"),
                                2 => Some("north"),
                                3 => Some("south"),
                                4 => Some("west"),
                                5 => Some("east"),
                                _ => None,
                            };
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

/// Python `parse_dimension`.
pub fn parse_dimension(text: &str) -> Option<i32> {
    match text.trim().to_lowercase().as_str() {
        "overworld" | "minecraft:overworld" | "0" => Some(0),
        "nether" | "the_nether" | "minecraft:the_nether" | "1" => Some(1),
        "end" | "the_end" | "minecraft:the_end" | "2" => Some(2),
        _ => None,
    }
}

pub fn dimension_name(dim: i32) -> &'static str {
    match dim {
        1 => "nether",
        2 => "the_end",
        _ => "overworld",
    }
}

pub fn gamemode_name(mode: i32) -> &'static str {
    match mode {
        0 => "survival",
        1 => "creative",
        2 => "adventure",
        3 => "spectator",
        _ => "survival",
    }
}

pub fn parse_gamemode(text: &str) -> Option<i32> {
    match text.to_lowercase().as_str() {
        "survival" | "0" | "s" => Some(0),
        "creative" | "1" | "c" => Some(1),
        "adventure" | "2" | "a" => Some(2),
        "spectator" | "3" => Some(3),
        _ => None,
    }
}

/// Python `_json_text`: Java JSON text component -> plain text.
/// (Small hand parser: "text" fields + "extra" arrays, like Python.)
pub fn json_text(raw: &str) -> String {
    let raw = raw.trim();
    if !raw.starts_with('{') && !raw.starts_with('[') {
        return raw.trim_matches('"').to_string();
    }
    // Extract every "text":"..." value in order; Python renders
    // node.text + extra recursively, which for typical components is
    // exactly the text fields in document order.
    let mut out = String::new();
    let bytes: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i + 6 < bytes.len() {
        if bytes[i..].starts_with(&['"', 't', 'e', 'x', 't', '"']) {
            let mut j = i + 6;
            while j < bytes.len() && (bytes[j].is_whitespace() || bytes[j] == ':') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == '"' {
                j += 1;
                let mut value = String::new();
                while j < bytes.len() && bytes[j] != '"' {
                    if bytes[j] == '\\' && j + 1 < bytes.len() {
                        j += 1;
                        value.push(match bytes[j] {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                    } else {
                        value.push(bytes[j]);
                    }
                    j += 1;
                }
                out.push_str(&value);
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if out.is_empty() {
        raw.to_string()
    } else {
        out
    }
}

/// Python %g formatting.
pub fn fmt_g(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e16 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.6}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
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
        let span = (hi as i128 - lo as i128 + 1) as u64;
        lo + (self.next_u64() % span) as i64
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

fn range_match(spec: &str, value: f64) -> bool {
    if let Some(hi) = spec.strip_prefix("..") {
        hi.parse::<f64>().map(|hi| value <= hi).unwrap_or(true)
    } else if let Some(lo) = spec.strip_suffix("..") {
        lo.parse::<f64>().map(|lo| value >= lo).unwrap_or(true)
    } else if let Some((lo, hi)) = spec.split_once("..") {
        match (lo.parse::<f64>(), hi.parse::<f64>()) {
            (Ok(lo), Ok(hi)) => lo <= value && value <= hi,
            _ => true,
        }
    } else {
        spec.parse::<f64>()
            .map(|v| (value - v).abs() <= 0.5)
            .unwrap_or(true)
    }
}

fn selector_filter(
    snap: &ContextSnapshot,
    sender_pos: Vec3,
    candidates: Vec<EntityRef>,
    sel: &Selector,
    rng: &mut Rng,
) -> Vec<EntityRef> {
    let mut out: Vec<EntityRef> = Vec::new();
    for cand in candidates {
        if let Some(name) = sel.arg("name") {
            let cand_name = if cand.is_player {
                cand.name.clone()
            } else {
                cand.custom_name.clone().unwrap_or_else(|| {
                    cand.kind.rsplit(':').next().unwrap_or("").to_string()
                })
            };
            if let Some(want) = name.strip_prefix('!') {
                if cand_name.eq_ignore_ascii_case(want) {
                    continue;
                }
            } else if !cand_name.eq_ignore_ascii_case(name) {
                continue;
            }
        }
        if let Some(tag) = sel.arg("tag") {
            if let Some(want) = tag.strip_prefix('!') {
                if cand.tags.iter().any(|t| t == want) {
                    continue;
                }
            } else if !cand.tags.iter().any(|t| t == tag) {
                continue;
            }
        }
        if let Some(team) = sel.arg("team") {
            if team.is_empty() {
                if cand.team.is_some() {
                    continue;
                }
            } else if let Some(want) = team.strip_prefix('!') {
                if cand.team.as_deref() == Some(want) {
                    continue;
                }
            } else if cand.team.as_deref() != Some(team) {
                continue;
            }
        }
        if let Some(gm) = sel.arg("gamemode") {
            if cand.is_player {
                let (neg, gm) = match gm.strip_prefix('!') {
                    Some(rest) => (true, rest),
                    None => (false, gm),
                };
                if let Some(want) = parse_gamemode(gm) {
                    if (cand.gamemode == want) == neg {
                        continue;
                    }
                }
            }
        }
        if let Some(spec) = sel.arg("distance") {
            let dist = dist2(cand.position, sender_pos).sqrt() as f64;
            if !range_match(spec, dist) {
                continue;
            }
        }
        if let Some(spec) = sel.arg("level") {
            let (level, _) = packets::xp_level_and_progress(cand.xp_total);
            if !range_match(spec, level as f64) {
                continue;
            }
        }
        if let Some(scores) = sel.arg("scores") {
            // scores={objective=range,...}
            let inner = scores.trim_start_matches('{').trim_end_matches('}');
            let mut ok = true;
            for piece in inner.split(',') {
                if let Some((obj, range)) = piece.split_once('=') {
                    let value = snap.score(obj.trim(), &cand.name) as f64;
                    if !range_match(range.trim(), value) {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
        }
        // x/y/z + dx/dy/dz volume
        let mut volume_ok = true;
        for (axis, key, dkey) in [
            (cand.position.0, "x", "dx"),
            (cand.position.1, "y", "dy"),
            (cand.position.2, "z", "dz"),
        ] {
            if let (Some(origin), Some(delta)) = (sel.arg(key), sel.arg(dkey)) {
                if let (Ok(o), Ok(d)) = (origin.parse::<f32>(), delta.parse::<f32>()) {
                    let (lo, hi) = if d >= 0.0 { (o, o + d) } else { (o + d, o) };
                    if axis < lo || axis > hi {
                        volume_ok = false;
                    }
                }
            }
        }
        if !volume_ok {
            continue;
        }
        out.push(cand);
    }
    match sel.arg("sort").unwrap_or("arbitrary") {
        "nearest" => out.sort_by(|a, b| {
            dist2(a.position, sender_pos)
                .partial_cmp(&dist2(b.position, sender_pos))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        "furthest" => out.sort_by(|a, b| {
            dist2(b.position, sender_pos)
                .partial_cmp(&dist2(a.position, sender_pos))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        "random" => rng.shuffle(&mut out),
        _ => {}
    }
    if let Some(limit) = sel.arg("limit") {
        if let Ok(limit) = limit.parse::<usize>() {
            out.truncate(limit);
        }
    }
    out
}

/// Resolve @s/@p/@a/@r/@e[...] or a player name to players
/// (Python resolve_targets).
pub fn resolve_targets(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    token: Option<&str>,
) -> Vec<EntityRef> {
    let mut rng = Rng(snap.random_seed ^ 0x7a9e);
    resolve_targets_rng(snap, sender, token, &mut rng)
}

fn resolve_targets_rng(
    snap: &ContextSnapshot,
    sender: &EntityRef,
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
            "@s" => selector_filter(snap, sender.position, vec![sender.clone()], &sel, rng),
            "@p" => {
                let mut sel = sel;
                if sel.arg("sort").is_none() {
                    sel.args.push(("sort".into(), "nearest".into()));
                }
                let mut out =
                    selector_filter(snap, sender.position, snap.players.clone(), &sel, rng);
                out.truncate(1);
                out
            }
            "@r" => {
                let pool =
                    selector_filter(snap, sender.position, snap.players.clone(), &sel, rng);
                if pool.is_empty() {
                    Vec::new()
                } else {
                    vec![pool[(rng.next_u64() % pool.len() as u64) as usize].clone()]
                }
            }
            "@a" | "@e" => {
                let type_filter = sel.arg("type").unwrap_or("").to_lowercase();
                if matches!(type_filter.as_str(), "" | "player" | "minecraft:player") {
                    selector_filter(snap, sender.position, snap.players.clone(), &sel, rng)
                } else {
                    Vec::new() // entity types: use resolve_entities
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
    resolve_entities_rng(snap, sender, token, &mut rng)
}

fn resolve_entities_rng(
    snap: &ContextSnapshot,
    sender: &EntityRef,
    token: &str,
    rng: &mut Rng,
) -> Vec<EntityRef> {
    if token.starts_with('@') {
        let sel = parse_selector(token);
        if sel.kind == "@e" {
            let type_filter = sel.arg("type").unwrap_or("").to_lowercase();
            let pool: Vec<EntityRef> = if let Some(excluded) = type_filter.strip_prefix('!') {
                let excluded_kind = format!("minecraft:{}", excluded);
                snap.players
                    .iter()
                    .cloned()
                    .chain(
                        snap.entities
                            .iter()
                            .filter(|e| e.kind != excluded_kind && e.kind != excluded)
                            .cloned(),
                    )
                    .collect()
            } else if matches!(type_filter.as_str(), "" | "player" | "minecraft:player") {
                let mut pool = snap.players.clone();
                if type_filter.is_empty() {
                    pool.extend(snap.entities.iter().cloned());
                }
                pool
            } else {
                let want = if type_filter.contains(':') {
                    type_filter.clone()
                } else {
                    format!("minecraft:{}", type_filter)
                };
                snap.entities
                    .iter()
                    .filter(|e| e.kind == want)
                    .cloned()
                    .collect()
            };
            return selector_filter(snap, sender.position, pool, &sel, rng);
        }
    }
    resolve_targets_rng(snap, sender, Some(token), rng)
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
    };
    let sender_id = exec.snap.sender_id;
    exec.run(ctx, command_line, sender_id, None, None, 0)
}

struct Exec {
    snap: ContextSnapshot,
    rng: Rng,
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
            .or_else(|| self.snap.sender().cloned())
            .unwrap_or_else(|| EntityRef::new_player(sender_id, "Player", (0.0, 0.0, 0.0)));
        if let Some(pos) = at_pos {
            sender.position = pos;
        }
        sender
    }

    fn run(
        &mut self,
        ctx: &mut dyn CommandContext,
        command_line: &str,
        sender_id: u64,
        at_pos: Option<Vec3>,
        dim_override: Option<i32>,
        depth: u32,
    ) -> CommandResult {
        let line = command_line.trim().trim_start_matches('/').trim();
        if line.is_empty() {
            return CommandResult::err("Unknown command. Type /help");
        }
        let parts = tokenize_command(line);
        let raw_name = parts[0].to_lowercase();
        let raw_name = if let Some((namespace, rest)) = raw_name.split_once(':') {
            if !matches!(namespace, "bukkit" | "minecraft" | "paper" | "spigot") {
                return CommandResult::err(format!("Unknown command: {}", parts[0]));
            }
            rest.to_string()
        } else {
            raw_name
        };
        let name = canonical_command_name(&raw_name).to_string();
        let def = match command_def(&name) {
            Some(d) => d,
            None => {
                return CommandResult::err(format!(
                    "Unknown command: {}. Type /help",
                    parts[0]
                ))
            }
        };
        let sender = self.sender(sender_id, at_pos);
        if def.2 >= 1 && !sender.op {
            return CommandResult::err("You do not have permission to use this command");
        }
        if depth > 8 {
            return CommandResult::err("Command recursion too deep");
        }
        let args: Vec<String> = parts[1..].to_vec();
        let dim = dim_override.unwrap_or(sender.dimension);
        self.dispatch(ctx, &name, &args, line, &sender, dim, dim_override, depth)
    }

    // -- helpers -----------------------------------------------------------

    fn targets(&mut self, sender: &EntityRef, token: Option<&str>) -> Vec<EntityRef> {
        resolve_targets_rng(&self.snap, sender, token, &mut self.rng)
    }
    fn entities(&mut self, sender: &EntityRef, token: &str) -> Vec<EntityRef> {
        resolve_entities_rng(&self.snap, sender, token, &mut self.rng)
    }
    fn pos_args(
        &self,
        sender: &EntityRef,
        args: &[String],
        index: usize,
        integer: bool,
    ) -> Option<Vec3> {
        if args.len() < index + 3 {
            return None;
        }
        let base = [sender.position.0, sender.position.1, sender.position.2];
        let mut coords = [0f32; 3];
        for i in 0..3 {
            coords[i] = parse_coord(&args[index + i], base[i])?;
            if integer {
                coords[i] = coords[i].floor();
            }
        }
        Some((coords[0], coords[1], coords[2]))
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
fn entity_word(n: usize) -> &'static str {
    if n == 1 {
        "entity"
    } else {
        "entities"
    }
}

#[derive(Clone, Copy)]
struct Call<'a> {
    args: &'a [String],
    line: &'a str,
    sender: &'a EntityRef,
    dim: i32,
    dim_override: Option<i32>,
    depth: u32,
}

impl Exec {
    fn dispatch(
        &mut self,
        ctx: &mut dyn CommandContext,
        name: &str,
        args: &[String],
        line: &str,
        sender: &EntityRef,
        dim: i32,
        dim_override: Option<i32>,
        depth: u32,
    ) -> CommandResult {
        let c = Call {
            args,
            line,
            sender,
            dim,
            dim_override,
            depth,
        };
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
            "fillbiome" => self.cmd_fillbiome(ctx, &c),
            "locate" => self.cmd_locate(ctx, &c),
            "place" => self.cmd_place(ctx, &c),
            "summon" => self.cmd_summon(ctx, &c),
            "damage" => self.cmd_damage(ctx, &c),
            "effect" => self.cmd_effect(ctx, &c),
            "enchant" => self.cmd_enchant(ctx, &c),
            "xp" => self.cmd_xp(ctx, &c),
            "attribute" => self.cmd_attribute(ctx, &c),
            "item" => self.cmd_item(ctx, &c),
            "loot" => self.cmd_loot(ctx, &c),
            "msg" => self.cmd_msg(ctx, &c),
            "teammsg" => self.cmd_teammsg(ctx, &c),
            "tellraw" => self.cmd_tellraw(ctx, &c),
            "title" => self.cmd_title(ctx, &c),
            "playsound" => self.cmd_playsound(ctx, &c),
            "stopsound" => self.cmd_stopsound(ctx, &c),
            "particle" => self.cmd_particle(ctx, &c),
            "tag" => self.cmd_tag(ctx, &c),
            "random" => self.cmd_random(ctx, &c),
            "spectate" => self.cmd_spectate(ctx, &c),
            "spreadplayers" => self.cmd_spreadplayers(ctx, &c),
            "ride" => self.cmd_ride(ctx, &c),
            "transfer" => self.cmd_transfer(ctx, &c),
            "scoreboard" => self.cmd_scoreboard(ctx, &c),
            "trigger" => self.cmd_trigger(ctx, &c),
            "team" => self.cmd_team(ctx, &c),
            "bossbar" => self.cmd_bossbar(ctx, &c),
            "worldborder" => self.cmd_worldborder(ctx, &c),
            "forceload" => self.cmd_forceload(ctx, &c),
            "execute" => self.cmd_execute(ctx, &c),
            "data" => self.cmd_data(ctx, &c),
            "advancement" => self.cmd_advancement(ctx, &c),
            "recipe" => self.cmd_recipe(ctx, &c),
            "datapack" => self.cmd_datapack(ctx, &c),
            "function" => err(
                "Functions are not supported: no datapack functions exist on this server",
            ),
            "schedule" => self.cmd_schedule(ctx, &c),
            "return" => err(
                "/return only works inside a datapack function; none exist on this server",
            ),
            "publish" => err(format!(
                "This is already a dedicated server; /publish (singleplayer LAN) \
                 does not apply. Players can join on UDP port {}",
                self.snap.port
            )),
            "debug" => self.cmd_debug(ctx, &c),
            "jfr" => ok(format!(
                "Java Flight Recorder does not exist in this server; tick report \
                 instead: TPS {:.1}, MSPT {:.2}ms",
                self.snap.tps, self.snap.mspt
            )),
            "perf" => ok(format!(
                "Perf report: TPS {:.1}, MSPT {:.2}ms, {} player(s), {} summoned {}, \
                 {} item {}",
                self.snap.tps,
                self.snap.mspt,
                self.snap.players.len(),
                self.snap.entities.len(),
                entity_word(self.snap.entities.len()),
                self.snap.item_entity_count,
                entity_word(self.snap.item_entity_count)
            )),
            "tick" => self.cmd_tick(ctx, &c),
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
            "reload" => ok_fx(
                "Reloading server.properties...",
                vec![Effect::Reload],
            ),
            "plugins" => ok(
                "Plugins (0): none. This is a Rust server; Bukkit plugins cannot run on it",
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
        if c.args.is_empty() {
            return err("Usage: /gamemode <mode> [player]");
        }
        let mode = match parse_gamemode(&c.args[0]) {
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
        if c.args.len() < 2 {
            return err("Usage: /give <player> <item> [amount] [data]");
        }
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No targets matched selector");
        }
        let item_name = match inventory::resolve_item_name(&c.args[1]) {
            Some(n) => n,
            None => return err(format!("Unknown item: {}", c.args[1])),
        };
        let amount: i32 = match c.args.get(2) {
            Some(a) => match a.parse() {
                Ok(v) => v,
                Err(_) => return err("Amount must be a number"),
            },
            None => 1,
        };
        let data: u32 = c.args.get(3).and_then(|a| a.parse().ok()).unwrap_or(0);
        if amount <= 0 {
            return err("Amount must be positive");
        }
        let mut messages = Vec::new();
        let mut effects = Vec::new();
        for target in &targets {
            let stack = ItemStack::new(&item_name, amount, data);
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
                effects.push(Effect::DropItem {
                    stack: ItemStack::new(&item_name, leftover, data),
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
        if c.args.is_empty() {
            return err("Usage: /tp <victim> <destination>");
        }
        // /tp x y z
        if c.args.len() == 3
            && c.args
                .iter()
                .all(|a| a.chars().next().map(|ch| "~^-0123456789.".contains(ch)).unwrap_or(false))
        {
            let pos = match self.pos_args(c.sender, c.args, 0, false) {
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
            let pos = match self.pos_args(&victims[0], c.args, 1, false) {
                Some(p) => p,
                None => return err("Usage: /tp <victim> <destination>"),
            };
            let yaw = c.args.get(4).and_then(|a| a.parse::<f32>().ok());
            let pitch = c.args.get(5).and_then(|a| a.parse::<f32>().ok());
            let effects = victims
                .iter()
                .map(|v| self.teleport_effect(v, pos, c.dim_override, yaw, pitch))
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
        err("Usage: /tp <victim> <destination>")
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
        if c.args.is_empty() {
            return err("Usage: /dimension <overworld|nether|the_end> [player]");
        }
        let dim = match parse_dimension(&c.args[0]) {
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
                    format!("{} is already in {}", target.name, dimension_name(dim)),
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
                format!("Sent {} to {}", target.name, dimension_name(dim)),
            ));
        }
        CommandResult {
            success: true,
            messages,
            effects,
        }
    }

    fn cmd_time(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /time <set|add|query> ...");
        }
        let action = c.args[0].to_lowercase();
        let specs: HashMap<&str, i64> = [
            ("day", 1000),
            ("noon", 6000),
            ("sunset", 12000),
            ("night", 13000),
            ("midnight", 18000),
            ("sunrise", 23000),
        ]
        .into_iter()
        .collect();
        match action.as_str() {
            "set" if c.args.len() > 1 => {
                let value = match specs.get(c.args[1].to_lowercase().as_str()) {
                    Some(v) => *v,
                    None => match c.args[1].parse::<i64>() {
                        Ok(v) => v,
                        Err(_) => return err("Time must be a number"),
                    },
                };
                self.snap.time_of_day = value.rem_euclid(24000);
            }
            "add" if c.args.len() > 1 => {
                let value: i64 = match c.args[1].parse() {
                    Ok(v) => v,
                    Err(_) => return err("Time must be a number"),
                };
                self.snap.time_of_day = (self.snap.time_of_day + value).rem_euclid(24000);
            }
            "query" => {
                let query = c
                    .args
                    .get(1)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| "daytime".into());
                let value = match query.as_str() {
                    "daytime" => self.snap.time_of_day,
                    "gametime" => self.snap.total_ticks,
                    _ => self.snap.total_ticks / 24000,
                };
                return ok(format!("The time is {}", value));
            }
            _ => return err("Usage: /time <set|add|query> ..."),
        }
        ok_fx(
            format!("Set the time to {}", self.snap.time_of_day),
            vec![Effect::SetTime {
                time_of_day: self.snap.time_of_day,
            }],
        )
    }

    fn cmd_weather(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let weather = c.args.first().map(|s| s.to_lowercase()).unwrap_or_default();
        if !matches!(weather.as_str(), "clear" | "rain" | "thunder") {
            return err("Usage: /weather <clear|rain|thunder>");
        }
        let duration = c.args.get(1).and_then(|a| a.parse::<i64>().ok());
        self.snap.weather = weather.clone();
        ok_fx(
            format!("Changing to {} weather", weather),
            vec![Effect::SetWeather { weather, duration }],
        )
    }

    fn cmd_kill(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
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
        let max_count: i32 = c
            .args
            .get(3)
            .and_then(|a| a.parse().ok())
            .unwrap_or(-1);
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
        const PER_PAGE: usize = 12;
        if let Some(first) = c.args.first() {
            if !first.chars().all(|ch| ch.is_ascii_digit()) {
                let mut name = first.to_lowercase();
                name = name.trim_start_matches('/').to_string();
                if let Some((_, rest)) = name.split_once(':') {
                    name = rest.to_string();
                }
                name = canonical_command_name(&name).to_string();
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
                                if def.2 >= 1 { "operator" } else { "everyone" }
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
        let pages = (COMMAND_DEFS.len() + PER_PAGE - 1) / PER_PAGE;
        let page = c
            .args
            .first()
            .and_then(|a| a.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, pages);
        let mut messages = vec![(
            true,
            format!(
                "--- Help: page {} of {} ({} commands, PaperMC set) ---",
                page,
                pages,
                COMMAND_DEFS.len()
            ),
        )];
        for def in &COMMAND_DEFS[(page - 1) * PER_PAGE..(page * PER_PAGE).min(COMMAND_DEFS.len())]
        {
            let marker = if command_status(def.0).is_some() {
                " (partial)"
            } else {
                ""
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
        if rest.len() >= 3 {
            if let Some(p) = self.pos_args(c.sender, rest, 0, false) {
                pos = p;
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
                    "Set {}'s spawn point to {}, {}, {}",
                    target.name, pos.0 as i32, pos.1 as i32, pos.2 as i32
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
        let pos = if c.args.len() >= 3 {
            self.pos_args(c.sender, c.args, 0, false)
                .unwrap_or(c.sender.position)
        } else {
            c.sender.position
        };
        self.snap.world_spawn = pos;
        ok_fx(
            format!(
                "Set the world spawn point to {}, {}, {}",
                pos.0 as i32, pos.1 as i32, pos.2 as i32
            ),
            vec![Effect::SetWorldSpawn { position: pos }],
        )
    }

    fn cmd_difficulty(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let level = match c.args.first().map(|s| s.to_lowercase()).as_deref() {
            Some("peaceful") | Some("0") => 0,
            Some("easy") | Some("1") => 1,
            Some("normal") | Some("2") => 2,
            Some("hard") | Some("3") => 3,
            _ => return err("Usage: /difficulty <peaceful|easy|normal|hard>"),
        };
        self.snap.difficulty = level;
        ok_fx(
            format!(
                "Set game difficulty to {}",
                ["Peaceful", "Easy", "Normal", "Hard"][level as usize]
            ),
            vec![Effect::SetDifficulty { difficulty: level }],
        )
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
        let rule = c.args[0].to_lowercase();
        let current = match self.snap.gamerules.iter().find(|(k, _)| *k == rule) {
            Some((_, v)) => v.clone(),
            None => return err(format!("Unknown game rule: {}", c.args[0])),
        };
        if c.args.len() == 1 {
            return ok(format!("{} = {}", rule, shown(&current)));
        }
        let raw = c.args[1].to_lowercase();
        let value = match current {
            GameRuleValue::Bool(_) => match raw.as_str() {
                "true" => GameRuleValue::Bool(true),
                "false" => GameRuleValue::Bool(false),
                _ => return err(format!("Invalid value for {}: {}", rule, c.args[1])),
            },
            GameRuleValue::Int(_) => match raw.parse::<i64>() {
                Ok(v) => GameRuleValue::Int(v),
                Err(_) => return err(format!("Invalid value for {}: {}", rule, c.args[1])),
            },
        };
        if let Some(entry) = self.snap.gamerules.iter_mut().find(|(k, _)| *k == rule) {
            entry.1 = value.clone();
        }
        ok_fx(
            format!("Game rule {} has been updated to {}", rule, shown(&value)),
            vec![Effect::SetGameRule { rule, value }],
        )
    }

    fn cmd_list(&mut self, _ctx: &mut dyn CommandContext, _c: &Call) -> CommandResult {
        let names: Vec<&str> = self.snap.players.iter().map(|p| p.name.as_str()).collect();
        ok(format!(
            "There are {}/{} players online: {}",
            names.len(),
            self.snap.max_players,
            names.join(", ")
        ))
    }
}

impl Exec {
    // -- admin: ban / kick / whitelist / op --------------------------------

    fn cmd_ban(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /ban <player> [reason]");
        }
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
        if c.args.is_empty() {
            return err("Usage: /ban-ip <address> [reason]");
        }
        let mut address = c.args[0].clone();
        if let Some(target) = self.online_by_name(&address) {
            if let Some(ip) = &target.ip {
                address = ip.clone();
            }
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
        if c.args.is_empty() {
            return err("Usage: /pardon <player>");
        }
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
        if c.args.is_empty() {
            return err("Usage: /pardon-ip <address>");
        }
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
        if c.args.is_empty() {
            return err("Usage: /kick <player> [reason]");
        }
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
        if c.args.is_empty() {
            return err(if grant {
                "Usage: /op <player>"
            } else {
                "Usage: /deop <player>"
            });
        }
        let key = c.args[0].to_lowercase();
        if grant {
            if !self.snap.ops.contains(&key) {
                self.snap.ops.push(key);
            }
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
        if c.args.is_empty() {
            return err("Usage: /whitelist <on|off|add|remove|list|reload> [player]");
        }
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
                if c.args.len() < 2 {
                    return err("Usage: /whitelist add <player>");
                }
                let key = c.args[1].to_lowercase();
                if !self.snap.whitelist.contains(&key) {
                    self.snap.whitelist.push(key);
                }
                ok_fx(
                    format!("Added {} to the whitelist", c.args[1]),
                    vec![Effect::Whitelist {
                        action,
                        name: Some(c.args[1].clone()),
                    }],
                )
            }
            "remove" => {
                if c.args.len() < 2 {
                    return err("Usage: /whitelist remove <player>");
                }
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
            "reload" => ok(format!(
                "Reloaded whitelist from memory ({} players, {})",
                self.snap.whitelist.len(),
                if self.snap.whitelist_enabled { "on" } else { "off" }
            )),
            _ => err(format!("Unknown whitelist action: {}", action)),
        }
    }

    fn cmd_defaultgamemode(
        &mut self,
        _ctx: &mut dyn CommandContext,
        c: &Call,
    ) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /defaultgamemode <gamemode>");
        }
        let mode = match parse_gamemode(&c.args[0]) {
            // Python defaultgamemode has no s/c/a shortcuts
            Some(m) if !matches!(c.args[0].to_lowercase().as_str(), "s" | "c" | "a") => m,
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
        if c.args.is_empty() {
            return err("Usage: /setidletimeout <minutes>");
        }
        let minutes: i64 = match c.args[0].parse() {
            Ok(v) => v,
            Err(_) => return err("Minutes must be a number"),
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
        let pos = self.pos_args(c.sender, c.args, 0, true);
        if pos.is_none() || c.args.len() < 4 {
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
                states.extend(parse_block_states_arg(tok));
                mode_idx = 5;
            }
        }
        let mode = c
            .args
            .get(mode_idx)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "replace".into());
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
        let start = self.pos_args(c.sender, c.args, 0, true);
        let end = self.pos_args(c.sender, c.args, 3, true);
        if start.is_none() || end.is_none() || c.args.len() < 7 {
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
                states.extend(parse_block_states_arg(tok));
                mode_idx = 8;
            }
        }
        let mode = c
            .args
            .get(mode_idx)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "replace".into());
        let mut filter_name = None;
        if mode == "replace" && c.args.len() > mode_idx + 1 {
            match parse_block_arg(&c.args[mode_idx + 1]) {
                Ok((f, _)) => filter_name = Some(f),
                Err(e) => return err(e),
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
        let volume = (hi.0 as i64 - lo.0 as i64 + 1)
            * (hi.1 as i64 - lo.1 as i64 + 1)
            * (hi.2 as i64 - lo.2 as i64 + 1);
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
        let begin = self.pos_args(c.sender, c.args, 0, true);
        let end = self.pos_args(c.sender, c.args, 3, true);
        let dest = self.pos_args(c.sender, c.args, 6, true);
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
        let size = (hi.0 - lo.0 + 1, hi.1 - lo.1 + 1, hi.2 - lo.2 + 1);
        let volume = size.0 as i64 * size.1 as i64 * size.2 as i64;
        if volume > 32768 {
            return err(format!(
                "Too many blocks in the specified area ({} > 32768)",
                volume
            ));
        }
        let rest: Vec<String> = c.args[9.min(c.args.len())..]
            .iter()
            .map(|a| a.to_lowercase())
            .collect();
        let masked = rest.iter().any(|a| a == "masked");
        let move_mode = rest.iter().any(|a| a == "move");
        let mut filter_name = None;
        if let Some(idx) = rest.iter().position(|a| a == "filtered") {
            if let Some(token) = c.args.get(9 + idx + 1) {
                match parse_block_arg(token) {
                    Ok((f, _)) => filter_name = Some(f),
                    Err(e) => return err(e),
                }
            }
        }
        let dest = (dest.0 as i32, dest.1 as i32, dest.2 as i32);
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
                    }
                    let runtime = ctx.block_runtime((x, y, z), c.dim);
                    source.push(((x - lo.0, y - lo.1, z - lo.2), name, runtime));
                }
            }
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
                if dest.0 <= pos.0
                    && pos.0 < dest.0 + size.0
                    && dest.1 <= pos.1
                    && pos.1 < dest.1 + size.1
                    && dest.2 <= pos.2
                    && pos.2 < dest.2 + size.2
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
        let start = self.pos_args(c.sender, c.args, 0, true);
        let end = self.pos_args(c.sender, c.args, 3, true);
        if start.is_none() || end.is_none() || c.args.len() < 7 {
            return err("Usage: /fillbiome <from> <to> <biome>");
        }
        let (start, end) = (start.unwrap(), end.unwrap());
        let mut biome_name = c.args[6]
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        // Java -> Bedrock biome aliases (Python cmd_fillbiome)
        biome_name = match biome_name.as_str() {
            "snowy_plains" => "ice_plains",
            "snowy_taiga" => "cold_taiga",
            "snowy_beach" => "cold_beach",
            "old_growth_pine_taiga" => "mega_taiga",
            "old_growth_spruce_taiga" => "redwood_taiga",
            "windswept_hills" => "extreme_hills",
            "windswept_forest" => "extreme_hills_plus_trees",
            "windswept_gravelly_hills" => "extreme_hills_mutated",
            "stony_shore" => "stone_beach",
            "mushroom_fields" => "mushroom_island",
            "wooded_badlands" => "mesa_plateau_stone",
            "eroded_badlands" => "mesa_bryce",
            "sparse_jungle" => "jungle_edge",
            other => other,
        }
        .to_string();
        // Python validates against BIOME_NAMES values; its alias targets
        // above are legacy names, so also accept a direct BIOME_NAMES hit.
        let biome_id = BIOME_NAMES
            .iter()
            .find(|(_, n)| *n == biome_name)
            .map(|(id, _)| *id)
            .or_else(|| {
                // legacy alias target -> modern name in BIOME_NAMES
                let modern = match biome_name.as_str() {
                    "ice_plains" => "snowy_plains",
                    "cold_taiga" => "snowy_taiga",
                    "cold_beach" => "snowy_beach",
                    "mega_taiga" => "old_growth_pine_taiga",
                    "redwood_taiga" => "old_growth_spruce_taiga",
                    "extreme_hills" => "windswept_hills",
                    "extreme_hills_plus_trees" => "windswept_forest",
                    "extreme_hills_mutated" => "windswept_gravelly_hills",
                    "stone_beach" => "stony_shore",
                    "mushroom_island" => "mushroom_fields",
                    "mesa_plateau_stone" => "wooded_badlands",
                    "mesa_bryce" => "eroded_badlands",
                    "jungle_edge" => "sparse_jungle",
                    _ => return None,
                };
                BIOME_NAMES
                    .iter()
                    .find(|(_, n)| *n == modern)
                    .map(|(id, _)| *id)
            });
        let biome_id = match biome_id {
            Some(id) => id,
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
        let volume = (hi.0 as i64 - lo.0 as i64 + 1)
            * (hi.1 as i64 - lo.1 as i64 + 1)
            * (hi.2 as i64 - lo.2 as i64 + 1);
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
                biome_name,
            }],
        )
    }

    // -- locate / place --------------------------------------------------------

    fn cmd_locate(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /locate <structure|biome|poi> <name>");
        }
        let kind = c.args[0].to_lowercase();
        let name = c.args[1]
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
                            c.args[1],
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
                            dimension_name(want_dim)
                        ));
                    }
                }
                match ctx.locate_structure(structure, c.sender.position, c.dim) {
                    Some((ox, oy, oz)) => {
                        let dist = ((ox as f32 - px).powi(2) + (oz as f32 - pz).powi(2)).sqrt();
                        ok(format!(
                            "The nearest minecraft:{} is at [{}, {}, {}] ({} blocks away)",
                            name, ox, oy, oz, dist as i32
                        ))
                    }
                    None => err(format!("Could not find structure {} nearby", name)),
                }
            }
            "biome" => {
                let wanted = match name.as_str() {
                    "snowy_plains" => "ice_plains",
                    "snowy_taiga" => "cold_taiga",
                    "mushroom_fields" => "mushroom_island",
                    "stony_shore" => "stone_beach",
                    "windswept_hills" => "extreme_hills",
                    other => other,
                };
                let known = BIOME_NAMES.iter().any(|(_, n)| *n == wanted)
                    || BIOME_NAMES.iter().any(|(_, n)| *n == name);
                if !known {
                    return err(format!("Unknown biome: {}", c.args[1]));
                }
                // Ring scan over chunk centres, like Python.
                let (pcx, pcz) = ((px / 16.0).floor() as i32, (pz / 16.0).floor() as i32);
                for ring in 0..200i32 {
                    let step = (ring / 8).max(1);
                    let mut dcx = -ring;
                    while dcx <= ring {
                        for dcz in [-ring, ring] {
                            for (cx, cz) in [(pcx + dcx, pcz + dcz), (pcx + dcz, pcz + dcx)] {
                                let (x, z) = (cx * 16 + 8, cz * 16 + 8);
                                if let Some(found) = ctx.biome_at(x, z, c.dim) {
                                    if found == wanted || found == name {
                                        let y = ctx.surface_height(x, z, c.dim);
                                        let dist = ((x as f32 - px).powi(2)
                                            + (z as f32 - pz).powi(2))
                                        .sqrt() as i32;
                                        return ok(format!(
                                            "The nearest minecraft:{} is at [{}, {}, {}] \
                                             ({} blocks away)",
                                            name, x, y, z, dist
                                        ));
                                    }
                                }
                            }
                        }
                        dcx += step;
                    }
                }
                err(format!("Could not find biome {} nearby", name))
            }
            _ => err("Usage: /locate <structure|biome|poi> <name>"),
        }
    }

    fn cmd_place(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /place <structure|feature|template|jigsaw> <name> [pos]");
        }
        let kind = c.args[0].to_lowercase();
        let name = c.args[1]
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let pos = self
            .pos_args(c.sender, c.args, 2, true)
            .unwrap_or((
                c.sender.position.0.floor(),
                c.sender.position.1.floor(),
                c.sender.position.2.floor(),
            ));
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
        if c.args.is_empty() {
            return err("Usage: /summon <entity> [x y z]");
        }
        let mut kind = c.args[0].to_lowercase();
        if !kind.contains(':') {
            kind = format!("minecraft:{}", kind);
        }
        let short = kind.rsplit(':').next().unwrap_or("").to_string();
        if !SUMMONABLE_ENTITIES.contains(&short.as_str()) {
            return err(format!("Unknown entity type: {}", c.args[0]));
        }
        let pos = self
            .pos_args(c.sender, c.args, 1, false)
            .unwrap_or(c.sender.position);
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
        ok_fx(
            message,
            vec![Effect::Summon {
                kind,
                position: pos,
                dimension: c.dim,
            }],
        )
    }

    fn cmd_damage(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /damage <target> <amount> [type]");
        }
        let entities = self.entities(c.sender, &c.args[0]);
        if entities.is_empty() {
            return err("No entity was found");
        }
        let amount: f32 = match c.args[1].parse() {
            Ok(v) => v,
            Err(_) => return err("Amount must be a number"),
        };
        let cause = c
            .args
            .get(2)
            .map(|a| a.rsplit(':').next().unwrap_or(a).to_string())
            .unwrap_or_else(|| "generic".into());
        let effects = entities
            .iter()
            .map(|t| Effect::Damage {
                target: t.id,
                amount,
                cause: cause.clone(),
            })
            .collect();
        ok_fx(
            format!(
                "Applied {} damage to {} {}",
                fmt_g(amount as f64),
                entities.len(),
                entity_word(entities.len())
            ),
            effects,
        )
    }

    fn cmd_effect(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /effect <give|clear> <player> [effect] [seconds] [amplifier]");
        }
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
        if action != "give" || c.args.len() <= base {
            return err(
                "Usage: /effect give <player> <effect> [seconds] [amplifier] [hideParticles]",
            );
        }
        let name = match resolve_effect(&c.args[base]) {
            Some(n) => n,
            None => return err(format!("Unknown effect: {}", c.args[base])),
        };
        let seconds: i64 = match c.args.get(base + 1) {
            Some(a) => match a.parse() {
                Ok(v) => v,
                Err(_) => return err("Seconds/amplifier must be numbers"),
            },
            None => 30,
        };
        let amplifier: i32 = match c.args.get(base + 2) {
            Some(a) => match a.parse() {
                Ok(v) => v,
                Err(_) => return err("Seconds/amplifier must be numbers"),
            },
            None => 0,
        };
        let hide = c
            .args
            .get(base + 3)
            .map(|a| a.to_lowercase() == "true")
            .unwrap_or(false);
        let amplifier = amplifier.clamp(0, 255);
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
                "Applied effect {} to {} player(s) for {} second(s)",
                name,
                targets.len(),
                seconds
            ),
            effects,
        )
    }

    fn cmd_enchant(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /enchant <player> <enchantment> [level]");
        }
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
        let level: i32 = match c.args.get(2) {
            Some(a) => match a.parse() {
                Ok(v) => v,
                Err(_) => return err("Level must be a number"),
            },
            None => 1,
        };
        if level < 1 || level > max_level {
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
        ok_fx(
            format!(
                "Enchanted held item with {} {} (stored on item; tooltip NBT not encoded)",
                name, level
            ),
            effects,
        )
    }

    fn cmd_xp(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /xp <add|set|query> <player> [amount] [levels|points]");
        }
        let action = c.args[0].to_lowercase();
        let targets = self.targets(c.sender, Some(&c.args[1]));
        if targets.is_empty() {
            return err("No player was found");
        }
        if action == "query" {
            let messages = targets
                .iter()
                .map(|t| {
                    let (level, progress) = packets::xp_level_and_progress(t.xp_total);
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
        if c.args.len() < 3 {
            return err("Usage: /xp <add|set> <player> <amount> [levels|points]");
        }
        let amount: i64 = match c.args[2].parse() {
            Ok(v) => v,
            Err(_) => return err("Amount must be a number"),
        };
        let kind = c
            .args
            .get(3)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "points".into());
        let mut effects = Vec::new();
        for target in &targets {
            let total = if kind == "levels" {
                let (level, _) = packets::xp_level_and_progress(target.xp_total);
                let new_level = if action == "set" {
                    amount
                } else {
                    level + amount
                };
                packets::xp_total_for_level(new_level.max(0))
            } else if action == "set" {
                amount
            } else {
                target.xp_total + amount
            }
            .max(0);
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
            ),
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
        let name = c.args[1]
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        if !ATTRIBUTE_NAMES.iter().any(|(n, _)| *n == name) {
            let mut known: Vec<&str> = ATTRIBUTE_NAMES.iter().map(|(n, _)| *n).collect();
            known.sort();
            return err(format!(
                "Unknown attribute: {}. Try: {}",
                c.args[1],
                known.join(", ")
            ));
        }
        let action = c
            .args
            .get(2)
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "get".into());
        match action.as_str() {
            "get" => {
                let scale: f32 = c
                    .args
                    .get(3)
                    .and_then(|a| a.parse().ok())
                    .unwrap_or(1.0);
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
                                    fmt_g((t.attribute(&name) * scale) as f64)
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
                if sub == "get" {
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
                                        fmt_g(t.attribute(&name) as f64)
                                    ),
                                )
                            })
                            .collect(),
                        effects: Vec::new(),
                    };
                }
                if sub == "set" && c.args.len() > 4 {
                    let value: f32 = match c.args[4].parse() {
                        Ok(v) => v,
                        Err(_) => return err("Value must be a number"),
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
                            fmt_g(value as f64),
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
                if sub == "add" && c.args.len() > 6 {
                    let amount: f32 = match c.args[5].parse() {
                        Ok(v) => v,
                        Err(_) => return err("Amount must be a number"),
                    };
                    let operation = c.args[6].clone();
                    let mut effects = Vec::new();
                    for target in &targets {
                        let base = target.attribute(&name);
                        let value = match operation.as_str() {
                            "add_value" => base + amount,
                            "add_multiplied_base" | "add_multiplied_total" => {
                                base * (1.0 + amount)
                            }
                            _ => base,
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
                if sub == "remove" && c.args.len() > 4 {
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
                if sub == "value" && c.args.len() > 5 && c.args[4] == "get" {
                    return CommandResult {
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
                                        fmt_g(t.attribute(&name) as f64)
                                    ),
                                )
                            })
                            .collect(),
                        effects: Vec::new(),
                    };
                }
                err("Usage: /attribute <target> <attribute> modifier <add|remove|value get> ...")
            }
            _ => err(format!("Unknown attribute action: {}", action)),
        }
    }

    fn cmd_item(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 3 {
            return err("Usage: /item <replace|modify> <target> <slot> ...");
        }
        let action = c.args[0].to_lowercase();
        if c.args[1].to_lowercase() == "block" {
            return err("Block containers (chests etc.) are not implemented on this server");
        }
        let mut rest: &[String] = &c.args[1..];
        if rest.first().map(|s| s.to_lowercase()) == Some("entity".into()) {
            rest = &rest[1..];
        }
        if rest.len() < 2 {
            return err("Usage: /item replace entity <target> <slot> with <item> [count]");
        }
        let targets = self.targets(c.sender, Some(&rest[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let slot_name = rest[1].clone();
        match action.as_str() {
            "replace" => {
                let mut tail: &[String] = &rest[2..];
                if tail.first().map(|s| s.to_lowercase()) == Some("with".into()) {
                    tail = &tail[1..];
                }
                if tail.is_empty() {
                    return err(
                        "Usage: /item replace entity <target> <slot> with <item> [count]",
                    );
                }
                let item_name = match inventory::resolve_item_name(&tail[0]) {
                    Some(n) => n,
                    None => return err(format!("Unknown item: {}", tail[0])),
                };
                let count: i32 = tail
                    .get(1)
                    .and_then(|a| a.parse().ok())
                    .unwrap_or(1);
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
                        stack: Some(ItemStack::new(&item_name, count.max(1), 0)),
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
                    if inv.get_ref(slot).is_none() {
                        continue;
                    }
                    let mut count = None;
                    let mut custom_name = None;
                    if modifier.contains("count") {
                        for token in modifier
                            .replace(['{', '}', ':'], " ")
                            .split_whitespace()
                        {
                            if let Ok(v) = token.parse::<i32>() {
                                count = Some(v);
                                changed += 1;
                                break;
                            }
                        }
                    }
                    if modifier.contains("custom_name") || modifier.contains("CustomName") {
                        custom_name = Some(modifier.clone());
                        changed += 1;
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
                    return err(
                        "Nothing to modify (supported: count, custom_name in the modifier)",
                    );
                }
                ok_fx(format!("Modified {} item(s)", changed), effects)
            }
            _ => err(format!("Unknown item action: {}", action)),
        }
    }

    fn roll_loot(&mut self, table_name: &str) -> Option<Vec<ItemStack>> {
        const TABLES: &[(&str, &[(&str, i64)])] = &[
            ("simple_dungeon", &[("minecraft:iron_ingot", 3), ("minecraft:golden_apple", 1), ("minecraft:bone", 4), ("minecraft:string", 4), ("minecraft:gunpowder", 3), ("minecraft:wheat", 3), ("minecraft:bucket", 1), ("minecraft:name_tag", 1)]),
            ("desert_pyramid", &[("minecraft:diamond", 2), ("minecraft:gold_ingot", 5), ("minecraft:emerald", 2), ("minecraft:bone", 6), ("minecraft:rotten_flesh", 6), ("minecraft:tnt", 1)]),
            ("jungle_temple", &[("minecraft:emerald", 3), ("minecraft:iron_ingot", 4), ("minecraft:gold_ingot", 3), ("minecraft:bamboo", 4)]),
            ("shipwreck", &[("minecraft:iron_ingot", 4), ("minecraft:gold_ingot", 3), ("minecraft:emerald", 2), ("minecraft:paper", 4), ("minecraft:cooked_cod", 4)]),
            ("village", &[("minecraft:bread", 4), ("minecraft:apple", 3), ("minecraft:iron_ingot", 2), ("minecraft:emerald", 1), ("minecraft:oak_sapling", 2)]),
            ("stronghold", &[("minecraft:ender_pearl", 2), ("minecraft:iron_ingot", 4), ("minecraft:gold_ingot", 3), ("minecraft:book", 3), ("minecraft:redstone", 4)]),
            ("end_city", &[("minecraft:diamond", 4), ("minecraft:iron_ingot", 6), ("minecraft:gold_ingot", 5), ("minecraft:emerald", 3), ("minecraft:shulker_shell", 1)]),
            ("ancient_city", &[("minecraft:echo_shard", 3), ("minecraft:diamond_hoe", 1), ("minecraft:enchanted_golden_apple", 1), ("minecraft:sculk", 6), ("minecraft:coal", 8)]),
            ("fishing", &[("minecraft:cod", 5), ("minecraft:salmon", 3), ("minecraft:name_tag", 1), ("minecraft:saddle", 1)]),
        ];
        let mut key = table_name
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        for prefix in ["chests/", "entities/", "gameplay/"] {
            if let Some(rest) = key.strip_prefix(prefix) {
                key = rest.to_string();
            }
        }
        let table = TABLES.iter().find(|(n, _)| *n == key).map(|(_, t)| *t)?;
        let mut items = Vec::new();
        for _ in 0..self.rng.range_i64(2, 4) {
            let (name, max_count) =
                table[(self.rng.next_u64() % table.len() as u64) as usize];
            if registry().item_by_name.contains_key(name) {
                items.push(ItemStack::new(
                    name,
                    self.rng.range_i64(1, max_count) as i32,
                    0,
                ));
            }
        }
        Some(items)
    }

    fn cmd_loot(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /loot <give|spawn|insert|replace> ... loot <table>");
        }
        let action = c.args[0].to_lowercase();
        if action == "insert" {
            return err("Block containers (chests etc.) are not implemented on this server");
        }
        let table = c
            .args
            .iter()
            .position(|a| a.to_lowercase() == "loot")
            .and_then(|idx| c.args.get(idx + 1).cloned());
        let table = match table {
            Some(t) => t,
            None => {
                return err(
                    "Only 'loot <table>' sources are supported (built-in tables: \
                     ancient_city, desert_pyramid, end_city, fishing, jungle_temple, \
                     shipwreck, simple_dungeon, stronghold, village)",
                )
            }
        };
        let items = match self.roll_loot(&table) {
            Some(items) => items,
            None => {
                return err(format!(
                    "Unknown loot table: {}. Built-in: ancient_city, desert_pyramid, \
                     end_city, fishing, jungle_temple, shipwreck, simple_dungeon, \
                     stronghold, village",
                    table
                ))
            }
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
                let pos = match self.pos_args(c.sender, c.args, 1, false) {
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
        if c.args.len() < 2 {
            return err("Usage: /msg <player> <message>");
        }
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
        if c.args.is_empty() {
            return err("Usage: /teammsg <message>");
        }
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
        if c.args.len() < 2 {
            return err("Usage: /tellraw <player> <json>");
        }
        let targets = self.targets(c.sender, Some(&c.args[0]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let text = json_text(&c.args[1..].join(" "));
        ok_fx(
            format!("Sent message to {} player(s)", targets.len()),
            vec![Effect::Message {
                targets: ids(&targets),
                text,
            }],
        )
    }

    fn cmd_title(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err(
                "Usage: /title <player> <clear|reset|title|subtitle|actionbar|times> [text]",
            );
        }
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
                        c.args.get(2)?.parse::<i64>().ok()?,
                        c.args.get(3)?.parse::<i64>().ok()?,
                        c.args.get(4)?.parse::<i64>().ok()?,
                    ))
                })();
                match parsed {
                    Some(t) => (String::new(), Some(t)),
                    None => {
                        return err("Usage: /title <player> times <fadeIn> <stay> <fadeOut>")
                    }
                }
            }
            "title" | "subtitle" | "actionbar" => {
                if c.args.len() < 3 {
                    return err(format!("Usage: /title <player> {} <text>", action));
                }
                (json_text(&c.args[2..].join(" ")), None)
            }
            _ => return err(format!("Unknown title action: {}", action)),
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
            return err("Usage: /playsound <sound> [source] [player] [x y z] [volume] [pitch]");
        }
        let sound = c.args[0].clone();
        let mut rest: &[String] = &c.args[1..];
        const SOURCES: &[&str] = &[
            "master", "music", "record", "weather", "block", "hostile", "neutral",
            "player", "ambient", "voice",
        ];
        if rest
            .first()
            .map(|s| SOURCES.contains(&s.to_lowercase().as_str()))
            .unwrap_or(false)
        {
            rest = &rest[1..];
        }
        let mut targets = vec![c.sender.clone()];
        if let Some(first) = rest.first() {
            let numeric = first
                .replace(['.', '-', '~'], "")
                .chars()
                .all(|ch| ch.is_ascii_digit())
                && !first.is_empty();
            if !numeric {
                let found = self.targets(c.sender, Some(first));
                if !found.is_empty() {
                    targets = found;
                    rest = &rest[1..];
                }
            }
        }
        let pos = self.pos_args(c.sender, rest, 0, false);
        let tail: &[String] = if pos.is_some() {
            &rest[3.min(rest.len())..]
        } else {
            rest
        };
        let volume: f32 = tail
            .first()
            .and_then(|a| a.parse().ok())
            .unwrap_or(1.0);
        let pitch: f32 = tail.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.0);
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
        ok_fx(
            format!("Played sound {} to {} player(s)", sound, targets.len()),
            effects,
        )
    }

    fn cmd_stopsound(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /stopsound <player> [source] [sound]");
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
        if rest
            .first()
            .map(|s| SOURCES.contains(&s.to_lowercase().as_str()))
            .unwrap_or(false)
        {
            rest = &rest[1..];
        }
        let sound = rest.first().cloned().unwrap_or_default();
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
        if c.args.is_empty() {
            return err("Usage: /particle <name> [x y z] [count]");
        }
        let mut name = c.args[0].clone();
        if !name.contains(':') {
            name = format!("minecraft:{}", name);
        }
        let (pos, count_index) = match self.pos_args(c.sender, c.args, 1, false) {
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
        let count: i32 = c
            .args
            .get(count_index)
            .and_then(|a| a.parse().ok())
            .unwrap_or(1)
            .clamp(1, 200);
        ok_fx(
            format!("Spawned {} particle(s) {}", count, name),
            vec![Effect::Particle {
                name,
                position: pos,
                count,
            }],
        )
    }

    // -- tag / random / spectate / spread / ride / transfer --------------------

    fn cmd_tag(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /tag <target> <add|remove|list> [name]");
        }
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
        if c.args.len() < 3 {
            return err(format!("Usage: /tag <target> {} <name>", action));
        }
        if !matches!(action.as_str(), "add" | "remove") {
            return err(format!("Unknown tag action: {}", action));
        }
        let name = c.args[2].clone();
        let changed = entities
            .iter()
            .filter(|t| {
                let has = t.tags.contains(&name);
                (action == "add") != has
            })
            .count();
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
        if c.args.len() < 2 {
            return err("Usage: /random <value|roll|reset> <range> [sequence]");
        }
        let action = c.args[0].to_lowercase();
        if action == "reset" {
            return ok_fx(
                format!("Reset random sequence {}", c.args[1]),
                vec![Effect::RandomReset {
                    sequence: c.args[1].clone(),
                }],
            );
        }
        let spec = &c.args[1];
        let (lo, hi) = if let Some((lo_text, hi_text)) = spec.split_once("..") {
            let lo = if lo_text.is_empty() {
                -2147483648
            } else {
                match lo_text.parse::<i64>() {
                    Ok(v) => v,
                    Err(_) => return err(format!("Invalid range: {}", spec)),
                }
            };
            let hi = if hi_text.is_empty() {
                2147483647
            } else {
                match hi_text.parse::<i64>() {
                    Ok(v) => v,
                    Err(_) => return err(format!("Invalid range: {}", spec)),
                }
            };
            (lo, hi)
        } else {
            match spec.parse::<i64>() {
                Ok(v) => (0, v - 1),
                Err(_) => return err(format!("Invalid range: {}", spec)),
            }
        };
        if hi < lo {
            return err("Range end must be >= start");
        }
        let value = if let Some(sequence) = c.args.get(2) {
            // deterministic per-sequence stream
            let mut hash = 0xcbf29ce484222325u64;
            for b in sequence.bytes() {
                hash ^= b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
            Rng(hash ^ self.snap.random_seed).range_i64(lo, hi)
        } else {
            self.rng.range_i64(lo, hi)
        };
        let mut effects = Vec::new();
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
        if c.args.len() < 6 {
            return err(
                "Usage: /spreadplayers <x> <z> <spreadDistance> <maxRange> \
                 <respectTeams> <targets>",
            );
        }
        let center_x = parse_coord(&c.args[0], c.sender.position.0);
        let center_z = parse_coord(&c.args[1], c.sender.position.2);
        let spread: Option<f64> = c.args[2].parse().ok();
        let max_range: Option<f64> = c.args[3].parse().ok();
        let (center_x, center_z, spread, max_range) =
            match (center_x, center_z, spread, max_range) {
                (Some(a), Some(b), Some(s), Some(m)) => (a as f64, b as f64, s, m),
                _ => return err("Coordinates/distances must be numbers"),
            };
        let targets = self.targets(c.sender, Some(&c.args[5]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let mut placed: Vec<(f64, f64)> = Vec::new();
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
                "Spread {} player(s) around {:.0}, {:.0}",
                targets.len(),
                center_x,
                center_z
            ),
            effects,
        )
    }

    fn cmd_ride(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /ride <target> <mount|dismount> [vehicle]");
        }
        let riders = self.entities(c.sender, &c.args[0]);
        if riders.is_empty() {
            return err("No entity was found");
        }
        let action = c.args[1].to_lowercase();
        match action.as_str() {
            "dismount" => {
                let effects = riders
                    .iter()
                    .map(|r| Effect::Ride {
                        rider: r.id,
                        vehicle: None,
                    })
                    .collect();
                ok_fx(
                    format!("Dismounted {} {}", riders.len(), entity_word(riders.len())),
                    effects,
                )
            }
            "mount" => {
                if c.args.len() < 3 {
                    return err("Usage: /ride <target> mount <vehicle>");
                }
                let vehicles = self.entities(c.sender, &c.args[2]);
                if vehicles.is_empty() {
                    return err("No vehicle entity was found");
                }
                let vehicle = &vehicles[0];
                let mut effects = Vec::new();
                for rider in &riders {
                    if rider.id == vehicle.id {
                        continue;
                    }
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
                ok_fx(
                    format!(
                        "Mounted {} {} (link packet only; no vehicle physics)",
                        riders.len(),
                        entity_word(riders.len())
                    ),
                    effects,
                )
            }
            _ => err(format!("Unknown ride action: {}", action)),
        }
    }

    fn cmd_transfer(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /transfer <address> [port] [player]");
        }
        let address = c.args[0].clone();
        let mut port: u16 = 19132;
        let mut target_token: Option<String> = None;
        for extra in &c.args[1..] {
            if let Ok(p) = extra.parse::<u16>() {
                port = p;
            } else {
                target_token = Some(extra.clone());
            }
        }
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
        if c.args.len() < 2 {
            return err("Usage: /scoreboard <objectives|players> ...");
        }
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
                    if c.args.len() < 4 {
                        return err(
                            "Usage: /scoreboard objectives add <name> <criteria> [display]",
                        );
                    }
                    let name = c.args[2].clone();
                    let criteria = c.args[3].to_lowercase();
                    if self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Objective {} already exists", name));
                    }
                    const CRITERIA: &[&str] = &[
                        "dummy", "trigger", "deathcount", "playerkillcount",
                        "totalkillcount", "health", "xp", "level", "food", "air", "armor",
                    ];
                    if !CRITERIA.contains(&criteria.as_str()) {
                        return err(format!(
                            "Unsupported criteria: {} (supported: dummy, trigger, \
                             deathcount, health, xp, level, food, air, armor)",
                            criteria
                        ));
                    }
                    let display = if c.args.len() > 4 {
                        json_text(&c.args[4..].join(" "))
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
                    if c.args.len() < 3 {
                        return err("Usage: /scoreboard objectives remove <name>");
                    }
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
                    if c.args.len() < 3 {
                        return err(
                            "Usage: /scoreboard objectives setdisplay <slot> [objective]",
                        );
                    }
                    let slot = c.args[2].to_lowercase();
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
                    if c.args.len() < 5 || c.args[3].to_lowercase() != "displayname" {
                        return err(
                            "Usage: /scoreboard objectives modify <name> displayname <text>",
                        );
                    }
                    let name = c.args[2].clone();
                    if !self.snap.objectives.iter().any(|o| o.name == name) {
                        return err(format!("Unknown objective: {}", name));
                    }
                    let display = json_text(&c.args[4..].join(" "));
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
            if c.args.len() < 4 {
                return err(
                    "Usage: /scoreboard players <set|add|remove|get|reset|enable> \
                     <player> <objective> [value]",
                );
            }
            let holder_token = c.args[2].clone();
            let objective = c.args[3].clone();
            if !self.snap.objectives.iter().any(|o| o.name == objective) {
                return err(format!("Unknown objective: {}", objective));
            }
            let mut holders: Vec<String> = self
                .targets(c.sender, Some(&holder_token))
                .iter()
                .map(|t| t.name.clone())
                .collect();
            if holders.is_empty() {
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
                    if c.args.len() < 5 {
                        return err(format!(
                            "Usage: /scoreboard players {} <player> <objective> <value>",
                            action
                        ));
                    }
                    let value: i32 = match c.args[4].parse() {
                        Ok(v) => v,
                        Err(_) => return err("Value must be a number"),
                    };
                    let mut effects = Vec::new();
                    for holder in &holders {
                        let current = self.snap.score(&objective, holder);
                        let new_value = match action.as_str() {
                            "set" => value,
                            "add" => current + value,
                            _ => current - value,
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
                "operation" => {
                    if c.args.len() < 7 {
                        return err(
                            "Usage: /scoreboard players operation <target> <objective> \
                             <op> <source> <objective>",
                        );
                    }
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
                    let mut effects = Vec::new();
                    for holder in &holders {
                        let current = self.snap.score(&objective, holder);
                        let result = match operator.as_str() {
                            "=" => source_value,
                            "+=" => current + source_value,
                            "-=" => current - source_value,
                            "*=" => current * source_value,
                            "/=" => {
                                if source_value != 0 {
                                    current.div_euclid(source_value)
                                } else {
                                    current
                                }
                            }
                            "%=" => {
                                if source_value != 0 {
                                    current.rem_euclid(source_value)
                                } else {
                                    current
                                }
                            }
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
        if c.args.is_empty() {
            return err("Usage: /trigger <objective> [add|set] [value]");
        }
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
            Some(a) => match a.parse() {
                Ok(v) => v,
                Err(_) => return err("Value must be a number"),
            },
            None => 1,
        };
        let new_value = if action == "set" {
            value
        } else {
            self.snap.score(&objective, &c.sender.name) + value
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
        if c.args.is_empty() {
            return err("Usage: /team <add|remove|empty|join|leave|list|modify> ...");
        }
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
                if c.args.len() < 2 {
                    return err("Usage: /team add <name> [display]");
                }
                let name = c.args[1].clone();
                if self.snap.teams.iter().any(|t| t.name == name) {
                    return err(format!("Team {} already exists", name));
                }
                let display = if c.args.len() > 2 {
                    json_text(&c.args[2..].join(" "))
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
                ok_fx(
                    format!(
                        "Removed {} {} from their team",
                        targets.len(),
                        entity_word(targets.len())
                    ),
                    vec![Effect::Team(TeamEffect::Leave {
                        targets: ids(&targets),
                    })],
                )
            }
            "remove" | "empty" | "join" | "modify" => {
                if c.args.len() < 2 {
                    return err(format!("Usage: /team {} <team> ...", action));
                }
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
                        ok_fx(
                            format!(
                                "Added {} {} to team [{}]",
                                targets.len(),
                                entity_word(targets.len()),
                                name
                            ),
                            vec![Effect::Team(TeamEffect::Join {
                                name,
                                targets: ids(&targets),
                            })],
                        )
                    }
                    _ => {
                        // modify
                        if c.args.len() < 4 {
                            return err("Usage: /team modify <team> <option> <value>");
                        }
                        let option = c.args[2].to_lowercase();
                        let value = c.args[3..].join(" ");
                        if !matches!(
                            option.as_str(),
                            "displayname" | "display_name" | "prefix" | "suffix" | "color"
                                | "friendlyfire" | "friendly_fire"
                        ) {
                            return err(format!(
                                "Unsupported team option: {} (supported: displayname, \
                                 prefix, suffix, color, friendlyfire)",
                                option
                            ));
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
        const COLORS: &[(&str, u8)] = &[
            ("pink", 0),
            ("blue", 1),
            ("red", 2),
            ("green", 3),
            ("yellow", 4),
            ("purple", 5),
            ("white", 6),
        ];
        if c.args.is_empty() {
            return err("Usage: /bossbar <add|remove|list|get|set> ...");
        }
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
            if c.args.len() < 3 {
                return err("Usage: /bossbar add <id> <name>");
            }
            let bar_id = c.args[1].clone();
            if self.snap.bossbars.iter().any(|b| b.id == bar_id) {
                return err(format!("Boss bar {} already exists", bar_id));
            }
            let name = json_text(&c.args[2..].join(" "));
            self.snap.bossbars.push(Bossbar {
                id: bar_id.clone(),
                name: name.clone(),
                value: 100,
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
        if c.args.len() < 2 {
            return err(format!("Usage: /bossbar {} <id> ...", action));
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
                if c.args.len() < 4 {
                    return err("Usage: /bossbar set <id> <option> <value>");
                }
                let option = c.args[2].to_lowercase();
                let value = c.args[3..].join(" ");
                match option.as_str() {
                    "name" => {}
                    "value" | "max" => {
                        if value.parse::<i64>().is_err() {
                            return err("Value must be a number");
                        }
                    }
                    "color" => {
                        if !COLORS.iter().any(|(n, _)| *n == value.to_lowercase()) {
                            return err(format!(
                                "Color must be one of: {}",
                                COLORS
                                    .iter()
                                    .map(|(n, _)| *n)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                    }
                    "visible" | "players" => {}
                    "style" => {
                        if !matches!(
                            value.to_lowercase().as_str(),
                            "progress" | "notched_6" | "notched_10" | "notched_12"
                                | "notched_20"
                        ) {
                            return err("Style must be progress or notched_6/10/12/20");
                        }
                    }
                    _ => return err(format!("Unknown bossbar option: {}", option)),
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
        if c.args.is_empty() || c.args[0].to_lowercase() == "get" {
            return ok(format!(
                "World border is {} blocks wide centered at {}, {}",
                fmt_g(border.size),
                fmt_g(border.center.0),
                fmt_g(border.center.1)
            ));
        }
        let action = c.args[0].to_lowercase();
        let mut new_border = border;
        let message = match action.as_str() {
            "set" | "add" => {
                if c.args.len() < 2 {
                    return err(format!("Usage: /worldborder {} <distance>", action));
                }
                let distance: f64 = match c.args[1].parse() {
                    Ok(v) => v,
                    Err(_) => return err("Distance must be a number"),
                };
                new_border.size = if action == "set" {
                    distance.max(1.0)
                } else {
                    (new_border.size + distance).max(1.0)
                };
                format!(
                    "World border set to {} blocks wide (damage enforced; no wall rendering)",
                    fmt_g(new_border.size)
                )
            }
            "center" => {
                if c.args.len() < 3 {
                    return err("Usage: /worldborder center <x> <z>");
                }
                let x = parse_coord(&c.args[1], c.sender.position.0);
                let z = parse_coord(&c.args[2], c.sender.position.2);
                match (x, z) {
                    (Some(x), Some(z)) => {
                        new_border.center = (x as f64, z as f64);
                        format!(
                            "World border center set to {}, {}",
                            fmt_g(x as f64),
                            fmt_g(z as f64)
                        )
                    }
                    _ => return err("Coordinates must be numbers"),
                }
            }
            "damage" => {
                if c.args.len() < 3 {
                    return err("Usage: /worldborder damage <amount|buffer> <value>");
                }
                let value: f64 = match c.args[2].parse() {
                    Ok(v) => v,
                    Err(_) => return err("Value must be a number"),
                };
                match c.args[1].to_lowercase().as_str() {
                    "amount" => new_border.damage_amount = value,
                    "buffer" => new_border.damage_buffer = value,
                    _ => return err("Use damage amount or damage buffer"),
                }
                format!(
                    "World border damage {} set to {}",
                    c.args[1],
                    fmt_g(value)
                )
            }
            "warning" => {
                if c.args.len() < 3 {
                    return err("Usage: /worldborder warning <distance|time> <value>");
                }
                let value: i64 = match c.args[2].parse() {
                    Ok(v) => v,
                    Err(_) => return err("Value must be a number"),
                };
                match c.args[1].to_lowercase().as_str() {
                    "distance" => new_border.warning_distance = value,
                    "time" => new_border.warning_time = value,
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
        if c.args.is_empty() {
            return err("Usage: /forceload <add|remove|query> [x z] [x z]");
        }
        let action = c.args[0].to_lowercase();
        let chunk_of = |exec: &Self, x_token: &str, z_token: &str| -> Option<(i32, i32)> {
            let _ = exec;
            let x = parse_coord(x_token, c.sender.position.0)?;
            let z = parse_coord(z_token, c.sender.position.2)?;
            Some(((x / 16.0).floor() as i32, (z / 16.0).floor() as i32))
        };
        if action == "query" {
            if c.args.len() >= 3 {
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
        if c.args.len() < 3 {
            return err(format!("Usage: /forceload {} <x> <z> [<x> <z>]", action));
        }
        let (x1, z1) = match chunk_of(self, &c.args[1], &c.args[2]) {
            Some(v) => v,
            None => return err("Coordinates must be numbers"),
        };
        let (x2, z2) = if c.args.len() >= 5 {
            match chunk_of(self, &c.args[3], &c.args[4]) {
                Some(v) => v,
                None => return err("Coordinates must be numbers"),
            }
        } else {
            (x1, z1)
        };
        let mut chunks = Vec::new();
        for cx in x1.min(x2)..=x1.max(x2) {
            for cz in z1.min(z2)..=z1.max(z2) {
                chunks.push((cx, cz));
            }
        }
        if chunks.len() > 256 {
            return err("Too many chunks (max 256 at once)");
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

impl Exec {
    // -- execute / data ----------------------------------------------------------

    fn cmd_execute(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /execute <as|at|positioned|if|unless> ... run <command>");
        }
        let tokens: Vec<String> = c.args.to_vec();
        // (executor id, at_pos, dimension override)
        let mut contexts: Vec<(u64, Option<Vec3>, Option<i32>)> =
            vec![(c.sender.id, None, c.dim_override)];
        let mut index = 0;
        while index < tokens.len() {
            let word = tokens[index].to_lowercase();
            match word.as_str() {
                "run" => {
                    if index + 1 >= tokens.len() {
                        return err("Missing command after run");
                    }
                    let command = tokens[index + 1..].join(" ");
                    let mut success = true;
                    let mut messages = Vec::new();
                    let mut effects = Vec::new();
                    for (executor, at_pos, dim) in contexts {
                        let result =
                            self.run(ctx, &command, executor, at_pos, dim, c.depth + 1);
                        success = success && result.success;
                        messages.extend(result.messages);
                        effects.extend(result.effects);
                    }
                    return CommandResult {
                        success,
                        messages,
                        effects,
                    };
                }
                "as" => {
                    if index + 1 >= tokens.len() {
                        return err("Usage: execute as <targets> ...");
                    }
                    let targets = self.targets(c.sender, Some(&tokens[index + 1]));
                    if targets.is_empty() {
                        return err("No entity was found");
                    }
                    contexts = targets
                        .iter()
                        .flat_map(|t| {
                            contexts
                                .iter()
                                .map(|(_, at, dim)| (t.id, *at, *dim))
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    index += 2;
                }
                "at" => {
                    if index + 1 >= tokens.len() {
                        return err("Usage: execute at <targets> ...");
                    }
                    let entities = self.entities(c.sender, &tokens[index + 1]);
                    if entities.is_empty() {
                        return err("No entity was found");
                    }
                    contexts = contexts
                        .iter()
                        .flat_map(|(executor, _, dim)| {
                            entities
                                .iter()
                                .map(|e| (*executor, Some(e.position), *dim))
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    index += 2;
                }
                "positioned" => {
                    if tokens.get(index + 1).map(|s| s.as_str()) == Some("as") {
                        let entities = match tokens.get(index + 2) {
                            Some(t) => self.entities(c.sender, t),
                            None => Vec::new(),
                        };
                        if entities.is_empty() {
                            return err("No entity was found");
                        }
                        contexts = contexts
                            .iter()
                            .flat_map(|(executor, _, dim)| {
                                entities
                                    .iter()
                                    .map(|e| (*executor, Some(e.position), *dim))
                                    .collect::<Vec<_>>()
                            })
                            .collect();
                        index += 3;
                    } else {
                        let pos = self.pos_args(c.sender, &tokens, index + 1, false);
                        match pos {
                            Some(pos) => {
                                contexts = contexts
                                    .iter()
                                    .map(|(executor, _, dim)| (*executor, Some(pos), *dim))
                                    .collect();
                                index += 4;
                            }
                            None => {
                                return err("Usage: execute positioned <x> <y> <z> ...")
                            }
                        }
                    }
                }
                "in" => {
                    if index + 1 >= tokens.len() {
                        return err("Usage: execute in <dimension> ...");
                    }
                    let dim = match parse_dimension(&tokens[index + 1]) {
                        Some(d) => d,
                        None => {
                            return err(format!(
                                "Unknown dimension: {}",
                                tokens[index + 1]
                            ))
                        }
                    };
                    contexts = contexts
                        .iter()
                        .map(|(executor, at, _)| (*executor, *at, Some(dim)))
                        .collect();
                    index += 2;
                }
                "if" | "unless" => {
                    let negate = word == "unless";
                    if index + 1 >= tokens.len() {
                        return err(format!(
                            "Usage: execute {} <entity|block|score> ...",
                            word
                        ));
                    }
                    let check = tokens[index + 1].to_lowercase();
                    let (passed, consumed) = match check.as_str() {
                        "entity" if index + 2 < tokens.len() => (
                            !self.entities(c.sender, &tokens[index + 2]).is_empty(),
                            3,
                        ),
                        "block" => {
                            let pos = self.pos_args(c.sender, &tokens, index + 2, true);
                            if pos.is_none() || index + 5 >= tokens.len() {
                                return err(
                                    "Usage: execute if block <x> <y> <z> <block> ...",
                                );
                            }
                            let pos = pos.unwrap();
                            let (name, _) = match parse_block_arg(&tokens[index + 5]) {
                                Ok(v) => v,
                                Err(e) => return err(e),
                            };
                            let current = ctx.block_name(
                                (pos.0 as i32, pos.1 as i32, pos.2 as i32),
                                c.dim,
                            );
                            (current == name, 6)
                        }
                        "score" if index + 5 < tokens.len() => {
                            let holder = &tokens[index + 2];
                            let objective = &tokens[index + 3];
                            let operator = tokens[index + 4].as_str();
                            let value: i32 = match tokens[index + 5].parse() {
                                Ok(v) => v,
                                Err(_) => return err("Score value must be a number"),
                            };
                            let current = self.snap.score(objective, holder);
                            let passed = match operator {
                                "=" => current == value,
                                "<" => current < value,
                                ">" => current > value,
                                "<=" => current <= value,
                                ">=" => current >= value,
                                _ => {
                                    return err(format!(
                                        "Unknown operator: {}",
                                        operator
                                    ))
                                }
                            };
                            (passed, 6)
                        }
                        _ => {
                            return err(format!(
                                "Unsupported execute condition: {} (supported: entity, \
                                 block, score)",
                                check
                            ))
                        }
                    };
                    if passed == negate {
                        return err("Test failed");
                    }
                    index += consumed;
                }
                _ => {
                    return err(format!(
                        "Unsupported execute subcommand: {} (supported: as, at, \
                         positioned, in, if, unless, run)",
                        word
                    ))
                }
            }
        }
        err("Missing 'run <command>' at the end")
    }

    fn cmd_data(&mut self, ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /data <get|merge|modify|remove> <entity|block|storage> ...");
        }
        let action = c.args[0].to_lowercase();
        let kind = c.args[1].to_lowercase();
        match kind.as_str() {
            "storage" => {
                if c.args.len() < 3 {
                    return err("Usage: /data <action> storage <id> [path|nbt]");
                }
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
                        let raw = c.args[3..].join(" ");
                        let mut pairs: Vec<(String, String)> = Vec::new();
                        for piece in raw.trim_matches(['{', '}']).split(',') {
                            if let Some((key, value)) = piece.split_once(':') {
                                pairs.push((
                                    key.trim().trim_matches('"').to_string(),
                                    value.trim().trim_matches('"').to_string(),
                                ));
                            }
                        }
                        if pairs.is_empty() && c.args.len() >= 5 {
                            pairs.push((c.args[3].clone(), c.args[4..].join(" ")));
                        }
                        if pairs.is_empty() {
                            return err(
                                "Nothing to merge (use {key:value} or <path> <value>)",
                            );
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
                        if c.args.len() < 4 {
                            return err("Usage: /data remove storage <id> <path>");
                        }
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
                if c.args.len() < 3 {
                    return err("Usage: /data <action> entity <target> [path]");
                }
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
                    ("Health".into(), fmt_g(target.health as f64)),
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
                        let raw = c.args[3..].join(" ");
                        let mut changed = Vec::new();
                        let mut effects = Vec::new();
                        if raw.contains("CustomName") {
                            let name = raw
                                .split("CustomName")
                                .nth(1)
                                .unwrap_or("")
                                .trim_matches([' ', ':', '{', '}', '"'])
                                .split(',')
                                .next()
                                .unwrap_or("")
                                .trim_matches('"')
                                .to_string();
                            changed.push("CustomName");
                            effects.push(Effect::DataEntity {
                                target: target.id,
                                field: "CustomName".into(),
                                value: Some(name),
                            });
                        }
                        if raw.contains("Health") {
                            for token in raw
                                .replace([':', ',', '}'], " ")
                                .split_whitespace()
                            {
                                if let Ok(health) =
                                    token.trim_end_matches(['f', 'd']).parse::<f32>()
                                {
                                    changed.push("Health");
                                    effects.push(Effect::SetHealth {
                                        target: target.id,
                                        health: health.max(0.0),
                                    });
                                    break;
                                }
                            }
                        }
                        if changed.is_empty() {
                            return err("Supported entity fields: CustomName, Health");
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
                let pos = self.pos_args(c.sender, c.args, 2, true);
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
        if c.args.len() < 2 {
            return err(
                "Usage: /advancement <grant|revoke|test> <player> [advancement|everything]",
            );
        }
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
            "grant" => ok_fx(
                format!(
                    "Granted advancement {} to {} player(s) (stored; no criteria \
                     engine or UI)",
                    name,
                    targets.len()
                ),
                vec![Effect::Advancement {
                    targets: ids(&targets),
                    action,
                    name,
                }],
            ),
            "revoke" => {
                let removed: usize = targets
                    .iter()
                    .map(|t| {
                        if name == "everything" {
                            t.advancements.len()
                        } else if t.advancements.contains(&name) {
                            1
                        } else {
                            0
                        }
                    })
                    .sum();
                ok_fx(
                    format!("Revoked {} advancement(s)", removed),
                    vec![Effect::Advancement {
                        targets: ids(&targets),
                        action,
                        name,
                    }],
                )
            }
            _ => err(format!("Unknown advancement action: {}", action)),
        }
    }

    fn cmd_recipe(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.len() < 2 {
            return err("Usage: /recipe <give|take> <player> [recipe|*]");
        }
        let action = c.args[0].to_lowercase();
        let targets = self.targets(c.sender, Some(&c.args[1]));
        if targets.is_empty() {
            return err("No player was found");
        }
        let name = c.args.get(2).cloned().unwrap_or_else(|| "*".into());
        match action.as_str() {
            "give" => ok_fx(
                format!(
                    "Gave recipe {} to {} player(s) (stored; no crafting UI)",
                    name,
                    targets.len()
                ),
                vec![Effect::Recipe {
                    targets: ids(&targets),
                    action,
                    name,
                }],
            ),
            "take" => {
                let removed: usize = targets
                    .iter()
                    .map(|t| {
                        if name == "*" {
                            t.recipes.len()
                        } else if t.recipes.contains(&name) {
                            1
                        } else {
                            0
                        }
                    })
                    .sum();
                ok_fx(
                    format!("Took {} recipe(s)", removed),
                    vec![Effect::Recipe {
                        targets: ids(&targets),
                        action,
                        name,
                    }],
                )
            }
            _ => err(format!("Unknown recipe action: {}", action)),
        }
    }

    fn cmd_datapack(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "list".into());
        if action == "list" {
            ok("There is 1 data pack enabled: [vanilla] (built-in). \
                This server has no datapack loader")
        } else {
            err("Datapacks are not supported: this server has no datapack loader, \
                 so packs cannot be enabled or disabled")
        }
    }

    fn cmd_schedule(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() {
            return err("Usage: /schedule <function|clear> ...");
        }
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "clear" => {
                if c.args.len() < 2 {
                    return err("Usage: /schedule clear <function>");
                }
                let before = self.snap.scheduled_functions.len();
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
            "start" => ok_fx(
                "Started debug profiling (tick times)",
                vec![Effect::Debug { action }],
            ),
            "stop" | "report" => ok_fx(
                format!(
                    "Debug report: TPS {:.1}, MSPT {:.2}ms, {} tick samples \
                     (tick-time profiling only)",
                    self.snap.tps, self.snap.mspt, self.snap.tick_samples
                ),
                vec![Effect::Debug { action }],
            ),
            _ => err("Usage: /debug <start|stop|report>"),
        }
    }

    fn cmd_tick(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if c.args.is_empty() || c.args[0].to_lowercase() == "query" {
            return ok(format!(
                "Tick rate: {} TPS ({}), total ticks {}",
                fmt_g(self.snap.tick_rate),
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
                if c.args.len() < 2 {
                    return err("Usage: /tick rate <rate>");
                }
                let rate: f64 = match c.args[1].parse() {
                    Ok(v) => v,
                    Err(_) => return err("Rate must be a number"),
                };
                self.snap.tick_rate = rate.clamp(1.0, 1000.0);
                ok_fx(
                    format!("Tick rate set to {} TPS", fmt_g(self.snap.tick_rate)),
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
                let ticks: i64 = match c.args.get(1) {
                    Some(a) => match a.parse() {
                        Ok(v) => v,
                        Err(_) => return err("Ticks must be a number"),
                    },
                    None => 1,
                };
                let mut verb = action.clone();
                verb[..1].make_ascii_uppercase();
                ok_fx(
                    format!("{}ing {} tick(s)", verb, ticks),
                    vec![Effect::Tick(if action == "step" {
                        TickEffect::Step(ticks.max(0))
                    } else {
                        TickEffect::Sprint(ticks.max(0))
                    })],
                )
            }
            _ => err(format!("Unknown tick action: {}", action)),
        }
    }

    fn cmd_version(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
        if let Some(plugin) = c.args.first() {
            return err(format!(
                "Plugin {} not found (no plugins are loaded)",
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
                    "PaperMC command set implemented in Rust; no Bukkit plugins".into(),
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
        let action = c
            .args
            .first()
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "report".into());
        match action.as_str() {
            "on" => ok_fx(
                "Timings enabled",
                vec![Effect::Timings { action }],
            ),
            "off" => ok_fx(
                "Timings disabled",
                vec![Effect::Timings { action }],
            ),
            "reset" => ok_fx(
                "Timings data reset",
                vec![Effect::Timings { action }],
            ),
            _ => ok(format!(
                "Timings report: TPS {:.1}, MSPT {:.2}ms, {} command(s) run, {} tick \
                 samples (deprecated in Paper; use /spark or /mspt)",
                self.snap.tps, self.snap.mspt, self.snap.command_count,
                self.snap.tick_samples
            )),
        }
    }

    fn cmd_spark(&mut self, _ctx: &mut dyn CommandContext, c: &Call) -> CommandResult {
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
        let action = c.args[0].to_lowercase();
        match action.as_str() {
            "version" => self.cmd_version(ctx, &Call { args: &[], ..*c }),
            "reload" => ok_fx(
                "Reloading server.properties...",
                vec![Effect::Reload],
            ),
            "dumpplugins" => ok("Plugins (0): none loaded"),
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
            "mobcaps" | "playermobcaps" => ok(format!(
                "Mob caps per player: hostile 70, passive 10, water 5/20; {} entities \
                 loaded",
                self.snap.entities.len()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Mock {
        snap: ContextSnapshot,
        blocks: HashMap<BlockPos, String>,
    }
    impl Mock {
        fn new() -> Self {
            let mut snap = ContextSnapshot::default();
            let mut alice = EntityRef::new_player(1, "Alice", (0.5, 64.0, 0.5));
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
        fn set_block(
            &mut self,
            pos: BlockPos,
            _dim: i32,
            name: &str,
            _states: &[(String, String)],
        ) -> i32 {
            self.blocks.insert(pos, name.to_string());
            registry().runtime_id(name, &[])
        }
        fn biome_at(&mut self, _x: i32, _z: i32, _dim: i32) -> Option<String> {
            Some("plains".into())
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
    fn defs_count_87_and_status() {
        assert_eq!(COMMAND_DEFS.len(), 87);
        assert_eq!(status_counts(), (52, 31, 4));
        assert_eq!(implementation_status("give"), ImplementationStatus::Full);
        assert_eq!(
            implementation_status("datapack"),
            ImplementationStatus::Unsupported
        );
        assert_eq!(implementation_status("locate"), ImplementationStatus::Partial);
        // every def has a handler path (unknown-command fallback never hit
        // for a def name): checked indirectly by core execution tests.
        let def = available_commands_def(&["Alice".into()]);
        assert_eq!(def.commands.len(), 87);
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
        assert_eq!(json_text("{\"text\":\"hi \",\"extra\":[{\"text\":\"there\"}]}"), "hi there");
    }

    #[test]
    fn selector_parsing_and_resolution() {
        let sel = parse_selector("@e[type=zombie,limit=2,sort=nearest]");
        assert_eq!(sel.kind, "@e");
        assert_eq!(sel.arg("type"), Some("zombie"));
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
        assert!(r.messages.iter().any(|(_, m)| m.contains("Status: full")));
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
        // permission: Bob is not op
        mock.snap.sender_id = 2;
        let r = mock.run("/give Alice diamond");
        assert!(!r.success);
        let r = mock.run("/me waves");
        assert!(r.success);
        let r = mock.run("/nosuchcommand");
        assert!(!r.success);
    }

#[test]
    fn all_87_commands_have_handlers() {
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
            "loot give Alice loot fishing",
            "msg Bob hi",
            "op Carol",
            "pardon Carol",
            "pardon-ip 1.2.3.4",
            "particle minecraft:heart_particle",
            "perf",
            "place structure village",
            "playsound random.pop",
            "publish",
            "random value 1..10",
            "recipe give Alice *",
            "reload",
            "return",
            "ride Alice dismount",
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
        ];
        assert_eq!(lines.len(), 87);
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
}
