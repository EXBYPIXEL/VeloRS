//! The vanilla command tree (Commands.java registrations) for the commands
//! Horizon implements. Leaves carry command ids that the game executes;
//! mode keywords are read back from the parsed literals.
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates every command this file
//! registers that has a Bedrock handler through
//! [`bedrock_command_id`] — gamemode, weather, kill, say, me,
//! spawnpoint, setworldspawn, difficulty, list, defaultgamemode,
//! seed, msg (tell/w canonicalise to msg before dispatch), help,
//! give, tp (teleport canonicalises to tp), time, effect, enchant,
//! summon, setblock, fill, clone, xp (experience canonicalises to
//! xp), gamerule, clear, locate, tellraw, title (and titleraw,
//! which shares its handler), advancement and version. A line the
//! harmonized tree does not parse to the matching executable id is
//! rejected with a usage error before the local semantic handlers
//! run, and the handlers' duplicate shape validation (arity/action/
//! range checks) was deleted in the same change, so this tree is
//! the single owner of those commands' syntax; the local handlers
//! keep only semantics (target/name resolution and the resulting
//! effects), and AvailableCommands still comes from the local
//! Bedrock table. The Bedrock forms that diverge from this Java
//! tree (give's data/components tail, clear's data value, Bedrock
//! gamerule names, summon's spawnEvent/nameTag, setblock/fill's
//! separate `[states]` token, clone's Bedrock filtered order,
//! effect/xp/locate's Bedrock argument order) are harmonized in
//! [`bedrock_tree`] and [`bedrock_command_id`] only; the parity
//! tree above is untouched. The dev-only registrations (raid,
//! warden_spawn_tracker, spawn_armor_trims, serverpack) have no
//! Bedrock handler and are not dispatched in production.
//! Visibility follows that wiring: `bedrock_command_id` is the
//! only item with a caller outside this crate; the tree builders
//! and argument constants are crate-internal (tests and the
//! `tree_*` registrations) or file-private, and the remaining
//! `pub` host switches (`ALL`, `PREGEN_PROPERTY`,
//! `set_*_commands`) have no caller anywhere in this tree —
//! Horizon host parity surface, not a live Bedrock path.
//! Build/tests on a snapshot, supervisor confirmation and phone
//! verification are still owed before any PASS claim.
use std::borrow::Cow;

use super::{
    Dispatcher, NodeKind,
    args::{ArgType, Resource, integer},
};
use horizon_client_core::gamerules::{MINECART_IMPROVEMENTS, RuleRegistry, Value, rule_registry};

/// Permission levels (Commands.LEVEL_*).
pub const ALL: u8 = 0;
pub(crate) const GAMEMASTERS: u8 = 2;

pub(crate) const PLAYERS: ArgType = ArgType::Entity {
    single: false,
    players: true,
};
pub(crate) const PLAYER: ArgType = ArgType::Entity {
    single: true,
    players: true,
};
pub(crate) const ENTITIES: ArgType = ArgType::Entity {
    single: false,
    players: false,
};
pub(crate) const ENTITY: ArgType = ArgType::Entity {
    single: true,
    players: false,
};

const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

pub(crate) fn build() -> Dispatcher {
    build_with(true)
}
/// The tree Commands registers; `dev` adds the commands vanilla only
/// registers in development builds (raid, warden_spawn_tracker,
/// spawn_armor_trims, serverpack).
fn build_with(dev: bool) -> Dispatcher {
    build_for(dev, false)
}
/// `build_with` for a server of the given kind (Commands.CommandSelection):
/// an integrated server's tree, or with `dedicated` a dedicated server's.
pub(crate) fn build_for(dev: bool, dedicated: bool) -> Dispatcher {
    build_for_features(dev, dedicated, false, &rule_registry())
}
fn build_for_features(
    dev: bool,
    dedicated: bool,
    minecart_improvements: bool,
    registry: &RuleRegistry,
) -> Dispatcher {
    let mut d = registered_with_features(dev, minecart_improvements, registry);
    if dedicated {
        dedicated_selection(&mut d);
    }
    apply_vanilla_order(&mut d);
    d
}
/// Commands(CommandSelection.DEDICATED) where it differs from INTEGRATED:
/// `seed` and `version` check permissions (SeedCommand.register and
/// VersionCommand.register get `selection != INTEGRATED`), `publish` and
/// `unpublish` are not registered (`includeIntegrated`), and the dedicated
/// commands are (`includeDedicated`: `/op`, `/ban`, `/whitelist`...).
fn dedicated_selection(d: &mut Dispatcher) {
    for name in ["seed", "version"] {
        if let Some(n) = d.find(name) {
            d.requires(n, GAMEMASTERS);
        }
    }
    let kept: Vec<usize> = d.nodes[0]
        .children
        .iter()
        .copied()
        .filter(|&c| !matches!(d.nodes[c].name(), "publish" | "unpublish"))
        .collect();
    d.nodes[0].children = kept;
    compact_unreachable(d);
    super::tree_extra::register_dedicated(d, 0);
}
/// Drop the nodes unlinking just orphaned (the integrated-only
/// `publish`/`unpublish` subtrees), remapping child and redirect
/// indices. Unlinking alone would leave them in the node table, where
/// a serializer walking `nodes` (the Java Commands packet is a node
/// list plus a root index) would still send commands a dedicated
/// server never registered. Reachability follows redirects as well as
/// children, and reachable nodes keep their relative order, so the
/// root stays at index 0 and every reachable path is unchanged.
fn compact_unreachable(d: &mut Dispatcher) {
    let mut reachable = vec![false; d.nodes.len()];
    let mut stack = vec![0usize];
    while let Some(n) = stack.pop() {
        if reachable[n] {
            continue;
        }
        reachable[n] = true;
        stack.extend(d.nodes[n].children.iter().copied());
        stack.extend(d.nodes[n].redirect);
    }
    if reachable.iter().all(|&r| r) {
        return;
    }
    let mut remap = vec![None; d.nodes.len()];
    let mut nodes = Vec::with_capacity(reachable.iter().filter(|&&r| r).count());
    // Move the reachable nodes out instead of cloning each one
    // (name, children and all) only to drop the originals.
    for (old, node) in std::mem::take(&mut d.nodes).into_iter().enumerate() {
        if reachable[old] {
            remap[old] = Some(nodes.len());
            nodes.push(node);
        }
    }
    for node in &mut nodes {
        node.children = node.children.iter().filter_map(|&c| remap[c]).collect();
        node.redirect = node.redirect.and_then(|t| remap[t]);
    }
    d.nodes = nodes;
}
/// The tree in the order Horizon's code registers it, before
/// [`vanilla_order`](super::vanilla_order) puts children in vanilla's order
/// (tools/generate_command_order.py compares the two).
pub(crate) fn registered(dev: bool) -> Dispatcher {
    registered_with_features(dev, false, &rule_registry())
}
fn registered_with_features(
    dev: bool,
    minecart_improvements: bool,
    registry: &RuleRegistry,
) -> Dispatcher {
    let mut d = Dispatcher::new();
    let root = 0;

    advancement(&mut d, root);

    // help [<command>]
    let help = d.literal(root, "help");
    d.executes(help, "help");
    let c = d.argument(help, "command", ArgType::Greedy);
    d.executes(c, "help");

    // gamemode <gamemode> [<target>]
    let gm = d.literal(root, "gamemode");
    d.requires(gm, GAMEMASTERS);
    let mode = d.argument(gm, "gamemode", ArgType::GameMode);
    d.executes(mode, "gamemode");
    let t = d.argument(mode, "target", PLAYERS);
    d.executes(t, "gamemode");

    let dgm = d.literal(root, "defaultgamemode");
    d.requires(dgm, GAMEMASTERS);
    let mode = d.argument(dgm, "gamemode", ArgType::GameMode);
    d.executes(mode, "defaultgamemode");

    // give <targets> <item> [<count>]
    let give = d.literal(root, "give");
    d.requires(give, GAMEMASTERS);
    let targets = d.argument(give, "targets", PLAYERS);
    let item = d.argument(targets, "item", ArgType::Item);
    d.executes(item, "give");
    let count = d.argument(item, "count", integer(1));
    d.executes(count, "give");

    // teleport / tp
    let tp = d.literal(root, "teleport");
    d.requires(tp, GAMEMASTERS);
    let loc = d.argument(tp, "location", ArgType::Vec3 { center: true });
    d.executes(loc, "teleport.location");
    let dest = d.argument(tp, "destination", ENTITY);
    d.executes(dest, "teleport.destination");
    let targets = d.argument(tp, "targets", ENTITIES);
    let loc = d.argument(targets, "location", ArgType::Vec3 { center: true });
    d.executes(loc, "teleport.targets.location");
    let rot = d.argument(loc, "rotation", ArgType::Rotation);
    d.executes(rot, "teleport.targets.location");
    let facing = d.literal(loc, "facing");
    let fe = d.literal(facing, "entity");
    let fent = d.argument(fe, "facingEntity", ENTITY);
    d.executes(fent, "teleport.targets.location");
    let anchor = d.argument(fent, "facingAnchor", ArgType::Anchor);
    d.executes(anchor, "teleport.targets.location");
    let floc = d.argument(facing, "facingLocation", ArgType::Vec3 { center: true });
    d.executes(floc, "teleport.targets.location");
    let dest = d.argument(targets, "destination", ENTITY);
    d.executes(dest, "teleport.targets.destination");
    let alias = d.literal(root, "tp");
    d.requires(alias, GAMEMASTERS);
    d.redirect(alias, tp);

    // time: clock nodes for the dimension's default clock, plus `of <clock>`.
    let time = d.literal(root, "time");
    d.requires(time, GAMEMASTERS);
    clock_nodes(&mut d, time);
    let query = d.literal(time, "query");
    let gt = d.literal(query, "gametime");
    d.executes(gt, "time.query.gametime");
    let of = d.literal(time, "of");
    let clock = d.argument(of, "clock", ArgType::Resource(Resource::Clock));
    clock_nodes(&mut d, clock);

    // weather (clear|rain|thunder) [<duration>]: WeatherCommand's
    // duration is IntegerArgumentType.integer(0) (a tick count, 0
    // allowed), not a TimeArgument — `5s` is not a duration here.
    let weather = d.literal(root, "weather");
    d.requires(weather, GAMEMASTERS);
    for kind in ["clear", "rain", "thunder"] {
        let k = d.literal(weather, kind);
        d.executes(k, "weather");
        let dur = d.argument(k, "duration", integer(0));
        d.executes(dur, "weather");
    }

    if dev {
        // raid start <omenlvl> | stop | check | sound <type> | spawnleader | setomen <level> | glow
        let raid = d.literal(root, "raid");
        d.requires(raid, 3);
        let start = d.literal(raid, "start");
        let level = d.argument(start, "omenlvl", integer(0));
        d.executes(level, "raid.start");
        for (name, id) in [
            ("stop", "raid.stop"),
            ("check", "raid.check"),
            ("spawnleader", "raid.spawnleader"),
            ("glow", "raid.glow"),
        ] {
            let n = d.literal(raid, name);
            d.executes(n, id);
        }
        let sound = d.literal(raid, "sound");
        let kind = d.argument(sound, "type", ArgType::Greedy);
        d.executes(kind, "raid.sound");
        let setomen = d.literal(raid, "setomen");
        let level = d.argument(setomen, "level", integer(0));
        d.executes(level, "raid.setomen");
    }

    // kill [<targets>]
    let kill = d.literal(root, "kill");
    d.requires(kill, GAMEMASTERS);
    d.executes(kill, "kill");
    let t = d.argument(kill, "targets", ENTITIES);
    d.executes(t, "kill");

    // effect clear [<targets> [<effect>]] | give <targets> <effect> [<seconds>|infinite [<amplifier> [<hideParticles>]]]
    let effect = d.literal(root, "effect");
    d.requires(effect, GAMEMASTERS);
    let clear = d.literal(effect, "clear");
    d.executes(clear, "effect.clear");
    let t = d.argument(clear, "targets", ENTITIES);
    d.executes(t, "effect.clear");
    let e = d.argument(t, "effect", ArgType::Resource(Resource::Effect));
    d.executes(e, "effect.clear");
    let give = d.literal(effect, "give");
    let t = d.argument(give, "targets", ENTITIES);
    let e = d.argument(t, "effect", ArgType::Resource(Resource::Effect));
    d.executes(e, "effect.give");
    let seconds = d.argument(
        e,
        "seconds",
        ArgType::Integer {
            min: 1,
            max: 1_000_000,
        },
    );
    let infinite = d.literal(e, "infinite");
    for duration in [seconds, infinite] {
        d.executes(duration, "effect.give");
        let amp = d.argument(duration, "amplifier", ArgType::Integer { min: 0, max: 255 });
        d.executes(amp, "effect.give");
        let hide = d.argument(amp, "hideParticles", ArgType::Bool);
        d.executes(hide, "effect.give");
    }

    // enchant <targets> <enchantment> [<level>]
    let enchant = d.literal(root, "enchant");
    d.requires(enchant, GAMEMASTERS);
    let t = d.argument(enchant, "targets", ENTITIES);
    let e = d.argument(t, "enchantment", ArgType::Resource(Resource::Enchantment));
    d.executes(e, "enchant");
    let level = d.argument(e, "level", integer(0));
    d.executes(level, "enchant");

    // summon <entity> [<pos>] [<nbt>]
    let summon = d.literal(root, "summon");
    d.requires(summon, GAMEMASTERS);
    let e = d.argument(summon, "entity", ArgType::Resource(Resource::EntityType));
    d.suggests(e, super::Suggests::SummonableEntities);
    d.executes(e, "summon");
    let pos = d.argument(e, "pos", ArgType::Vec3 { center: true });
    d.executes(pos, "summon");
    let nbt = d.argument(pos, "nbt", ArgType::Nbt);
    d.executes(nbt, "summon");

    // setblock <pos> <block> [destroy|keep|replace|strict]
    let sb = d.literal(root, "setblock");
    d.requires(sb, GAMEMASTERS);
    let pos = d.argument(sb, "pos", ArgType::BlockPos);
    let block = d.argument(pos, "block", ArgType::BlockState);
    d.executes(block, "setblock");
    for m in ["destroy", "keep", "replace", "strict"] {
        let l = d.literal(block, m);
        d.executes(l, "setblock");
    }

    // fill <from> <to> <block> [modes]
    let fill = d.literal(root, "fill");
    d.requires(fill, GAMEMASTERS);
    let from = d.argument(fill, "from", ArgType::BlockPos);
    let to = d.argument(from, "to", ArgType::BlockPos);
    let block = d.argument(to, "block", ArgType::BlockState);
    fill_modes(&mut d, block);
    let replace = d.literal(block, "replace");
    d.executes(replace, "fill");
    let filter = d.argument(replace, "filter", ArgType::BlockPredicate);
    fill_modes(&mut d, filter);
    let keep = d.literal(block, "keep");
    d.executes(keep, "fill");

    // clone [from <dim>] <begin> <end> [to <dim>] <destination> [strict] [mask] [mode]
    let clone = d.literal(root, "clone");
    d.requires(clone, GAMEMASTERS);
    clone_begin(&mut d, clone);
    let from = d.literal(clone, "from");
    let dim = d.argument(from, "sourceDimension", ArgType::Dimension);
    clone_begin(&mut d, dim);

    // experience / xp
    let xp = d.literal(root, "experience");
    d.requires(xp, GAMEMASTERS);
    for (op, min) in [("add", i32::MIN), ("set", 0)] {
        let o = d.literal(xp, op);
        let t = d.argument(o, "target", PLAYERS);
        let amount = d.argument(t, "amount", integer(min));
        d.executes(amount, "experience");
        for unit in ["points", "levels"] {
            let u = d.literal(amount, unit);
            d.executes(u, "experience");
        }
    }
    let q = d.literal(xp, "query");
    let t = d.argument(q, "target", PLAYER);
    for unit in ["points", "levels"] {
        let u = d.literal(t, unit);
        d.executes(u, "experience");
    }
    let alias = d.literal(root, "xp");
    d.requires(alias, GAMEMASTERS);
    d.redirect(alias, xp);

    // gamerule <rule> [<value>] (short and namespaced names)
    let gr = d.literal(root, "gamerule");
    d.requires(gr, GAMEMASTERS);
    for rule in registry.available_rules(minecart_improvements) {
        for name in std::iter::once(rule.name.as_str()).chain(rule.name.strip_prefix("minecraft:"))
        {
            let r = d.literal(gr, name);
            d.executes(r, "gamerule");
            let ty = match rule.default {
                Value::Bool(_) => ArgType::Bool,
                Value::Int(_) => ArgType::Integer {
                    min: rule.min,
                    max: rule.max,
                },
            };
            let v = d.argument(r, "value", ty);
            d.executes(v, "gamerule");
        }
    }

    // difficulty [<difficulty>]
    let diff = d.literal(root, "difficulty");
    d.requires(diff, GAMEMASTERS);
    d.executes(diff, "difficulty");
    for name in DIFFICULTIES {
        let l = d.literal(diff, name);
        d.executes(l, "difficulty");
    }

    // seed and version: everyone in the integrated server, game masters on a
    // dedicated one (`dedicated_selection`).
    let seed = d.literal(root, "seed");
    d.executes(seed, "seed");
    let version = d.literal(root, "version");
    d.executes(version, "version");

    // spawnpoint [<targets>] [<pos>] [<angle>]: SpawnPointCommand's
    // trailing argument is AngleArgument.angle() (one yaw, optionally
    // `~`-relative), not RotationArgument's yaw/pitch pair.
    let sp = d.literal(root, "spawnpoint");
    d.requires(sp, GAMEMASTERS);
    d.executes(sp, "spawnpoint");
    let t = d.argument(sp, "targets", PLAYERS);
    d.executes(t, "spawnpoint");
    let pos = d.argument(t, "pos", ArgType::BlockPos);
    d.executes(pos, "spawnpoint");
    let angle = d.argument(pos, "angle", ArgType::Angle);
    d.executes(angle, "spawnpoint");

    // setworldspawn [<pos>] [<angle>]: SetWorldSpawnCommand likewise
    // takes AngleArgument.angle(), not a rotation pair.
    let ws = d.literal(root, "setworldspawn");
    d.requires(ws, GAMEMASTERS);
    d.executes(ws, "setworldspawn");
    let pos = d.argument(ws, "pos", ArgType::BlockPos);
    d.executes(pos, "setworldspawn");
    let angle = d.argument(pos, "angle", ArgType::Angle);
    d.executes(angle, "setworldspawn");

    // clear [<targets>] [<item>] [<maxCount>]
    let clear = d.literal(root, "clear");
    d.requires(clear, GAMEMASTERS);
    d.executes(clear, "clear");
    let t = d.argument(clear, "targets", PLAYERS);
    d.executes(t, "clear");
    let item = d.argument(t, "item", ArgType::ItemPredicate);
    d.executes(item, "clear");
    let max = d.argument(item, "maxCount", integer(0));
    d.executes(max, "clear");

    // locate (structure|biome) <...>
    let locate = d.literal(root, "locate");
    d.requires(locate, GAMEMASTERS);
    let s = d.literal(locate, "structure");
    let a = d.argument(
        s,
        "structure",
        ArgType::ResOrTagKey("minecraft:worldgen/structure"),
    );
    d.executes(a, "locate.structure");
    let b = d.literal(locate, "biome");
    let a = d.argument(b, "biome", ArgType::ResOrTag("minecraft:worldgen/biome"));
    d.executes(a, "locate.biome");
    let p = d.literal(locate, "poi");
    let a = d.argument(
        p,
        "poi",
        ArgType::ResOrTag("minecraft:point_of_interest_type"),
    );
    d.executes(a, "locate.poi");

    if dev {
        // warden_spawn_tracker (clear | set <warning_level>)
        let tracker = d.literal(root, "warden_spawn_tracker");
        d.requires(tracker, GAMEMASTERS);
        let clear = d.literal(tracker, "clear");
        d.executes(clear, "warden_spawn_tracker.clear");
        let set = d.literal(tracker, "set");
        let level = d.argument(set, "warning_level", ArgType::Integer { min: 0, max: 4 });
        d.executes(level, "warden_spawn_tracker.set");

        // spawn_armor_trims *_lag_my_game | <pattern>
        let trims = d.literal(root, "spawn_armor_trims");
        d.requires(trims, GAMEMASTERS);
        let lag = d.literal(trims, "*_lag_my_game");
        d.executes(lag, "spawn_armor_trims.all");
        let pattern = d.argument(trims, "pattern", ArgType::ResKey("minecraft:trim_pattern"));
        d.executes(pattern, "spawn_armor_trims.pattern");

        // serverpack push <url> [<uuid> [<hash>]] | pop <uuid>
        let pack = d.literal(root, "serverpack");
        d.requires(pack, GAMEMASTERS);
        let push = d.literal(pack, "push");
        let url = d.argument(push, "url", ArgType::Str);
        d.executes(url, "serverpack.push");
        let uuid = d.argument(url, "uuid", ArgType::Uuid);
        d.executes(uuid, "serverpack.push");
        let hash = d.argument(uuid, "hash", ArgType::Word);
        d.executes(hash, "serverpack.push");
        let pop = d.literal(pack, "pop");
        let id = d.argument(pop, "uuid", ArgType::Uuid);
        d.executes(id, "serverpack.pop");
    }

    // say / me / msg / list
    let say = d.literal(root, "say");
    d.requires(say, GAMEMASTERS);
    let m = d.argument(say, "message", ArgType::Message);
    d.executes(m, "say");
    let me = d.literal(root, "me");
    let m = d.argument(me, "action", ArgType::Message);
    d.executes(m, "me");
    let msg = d.literal(root, "msg");
    let t = d.argument(msg, "targets", PLAYERS);
    let m = d.argument(t, "message", ArgType::Message);
    d.executes(m, "msg");
    for alias in ["tell", "w"] {
        let a = d.literal(root, alias);
        d.redirect(a, msg);
    }
    let list = d.literal(root, "list");
    d.executes(list, "list");
    let uuids = d.literal(list, "uuids");
    d.executes(uuids, "list");

    // tellraw <targets> <message>
    let tellraw = d.literal(root, "tellraw");
    d.requires(tellraw, GAMEMASTERS);
    let t = d.argument(tellraw, "targets", PLAYERS);
    let m = d.argument(t, "message", ArgType::Component);
    d.executes(m, "tellraw");

    // title <targets> clear|reset|title|subtitle|actionbar <title>|times <in> <stay> <out>
    let title = d.literal(root, "title");
    d.requires(title, GAMEMASTERS);
    let t = d.argument(title, "targets", PLAYERS);
    for mode in ["clear", "reset"] {
        let l = d.literal(t, mode);
        d.executes(l, "title");
    }
    for mode in ["title", "subtitle", "actionbar"] {
        let l = d.literal(t, mode);
        let c = d.argument(l, "title", ArgType::Component);
        d.executes(c, "title");
    }
    // TitleCommand's times are IntegerArgumentType.integer(0)
    // tick counts, not TimeArguments.
    let times = d.literal(t, "times");
    let fade_in = d.argument(times, "fadeIn", integer(0));
    let stay = d.argument(fade_in, "stay", integer(0));
    let fade_out = d.argument(stay, "fadeOut", integer(0));
    d.executes(fade_out, "title");

    super::tree_scoreboard::register(&mut d, root);
    super::tree_data::register(&mut d, root);
    super::tree_execute::register(&mut d, root);
    super::tree_misc::register(&mut d, root);
    super::tree_world::register(&mut d, root);
    super::tree_extra::register(&mut d, root);
    d
}

/// AdvancementCommands: grant|revoke <targets> only|from|until|through
/// <advancement> | everything; `only` takes an optional criterion.
fn advancement(d: &mut Dispatcher, root: usize) {
    let adv = d.literal(root, "advancement");
    d.requires(adv, GAMEMASTERS);
    for action in ["grant", "revoke"] {
        let a = d.literal(adv, action);
        let t = d.argument(a, "targets", PLAYERS);
        for mode in ["only", "from", "until", "through"] {
            let m = d.literal(t, mode);
            let id = d.argument(m, "advancement", ArgType::ResKey("minecraft:advancement"));
            d.executes(id, "advancement");
            if mode == "only" {
                // AdvancementCommands' criterion is
                // StringArgumentType.string(): one (optionally
                // quoted) string, not a greedy tail — an unquoted
                // second word is trailing junk in vanilla.
                let c = d.argument(id, "criterion", ArgType::Str);
                d.suggests(c, super::Suggests::AdvancementCriteria);
                d.executes(c, "advancement");
            }
        }
        let e = d.literal(t, "everything");
        d.executes(e, "advancement");
    }
}

/// TimeCommand.addClockNodes.
fn clock_nodes(d: &mut Dispatcher, node: usize) {
    let set = d.literal(node, "set");
    let t = d.argument(set, "time", ArgType::Time { min: 0 });
    d.executes(t, "time.set");
    let marker = d.argument(set, "timemarker", ArgType::Id("time_markers"));
    d.suggests(marker, super::Suggests::TimeMarkers);
    d.executes(marker, "time.set.marker");
    let add = d.literal(node, "add");
    let t = d.argument(add, "time", ArgType::Time { min: i32::MIN });
    d.executes(t, "time.add");
    let pause = d.literal(node, "pause");
    d.executes(pause, "time.pause");
    let resume = d.literal(node, "resume");
    d.executes(resume, "time.resume");
    let rate = d.literal(node, "rate");
    let r = d.argument(
        rate,
        "rate",
        ArgType::Float {
            min: 1.0e-5,
            max: 1000.0,
        },
    );
    d.executes(r, "time.rate");
    let query = d.literal(node, "query");
    let time = d.literal(query, "time");
    d.executes(time, "time.query.time");
    let tl = d.argument(query, "timeline", ArgType::Resource(Resource::Timeline));
    d.executes(tl, "time.query.timeline");
    let rep = d.literal(tl, "repetition");
    d.executes(rep, "time.query.repetition");
}
/// FillCommand.wrapWithMode.
fn fill_modes(d: &mut Dispatcher, node: usize) {
    d.executes(node, "fill");
    for m in ["outline", "hollow", "destroy", "strict"] {
        let l = d.literal(node, m);
        d.executes(l, "fill");
    }
}
fn clone_begin(d: &mut Dispatcher, node: usize) {
    let begin = d.argument(node, "begin", ArgType::BlockPos);
    let end = d.argument(begin, "end", ArgType::BlockPos);
    clone_destination(d, end);
    let to = d.literal(end, "to");
    let dim = d.argument(to, "targetDimension", ArgType::Dimension);
    clone_destination(d, dim);
}
fn clone_destination(d: &mut Dispatcher, node: usize) {
    let dest = d.argument(node, "destination", ArgType::BlockPos);
    clone_mask(d, dest);
    let strict = d.literal(dest, "strict");
    clone_mask(d, strict);
}
fn clone_mask(d: &mut Dispatcher, node: usize) {
    d.executes(node, "clone");
    for m in ["replace", "masked"] {
        let l = d.literal(node, m);
        clone_mode(d, l);
    }
    let filtered = d.literal(node, "filtered");
    let filter = d.argument(filtered, "filter", ArgType::BlockPredicate);
    clone_mode(d, filter);
}
fn clone_mode(d: &mut Dispatcher, node: usize) {
    d.executes(node, "clone");
    for m in ["force", "move", "normal"] {
        let l = d.literal(node, m);
        d.executes(l, "clone");
    }
}
/// The shared vanilla tree.
/// Reorder node children as vanilla registers them (Brigadier keeps
/// children in registration order; smart usage lists them that way).
fn apply_vanilla_order(d: &mut Dispatcher) {
    for (path, order) in super::vanilla_order::ORDER {
        let mut node = Some(0usize);
        for name in path.split(' ').filter(|n| !n.is_empty()) {
            node = node.and_then(|n| {
                d.nodes[n]
                    .children
                    .iter()
                    .copied()
                    .find(|&c| d.nodes[c].name() == name)
            });
        }
        let Some(n) = node else { continue };
        // Take the child list instead of cloning it, and cache
        // each child's rank: `sort_by_key` would re-run the
        // linear `position` scan on every comparison.
        let mut children = std::mem::take(&mut d.nodes[n].children);
        children.sort_by_cached_key(|&c| {
            order
                .iter()
                .position(|o| *o == d.nodes[c].name())
                .unwrap_or(order.len())
        });
        d.nodes[n].children = children;
    }
}
/// The tree the game runs: a release integrated server's, or with
/// `HORIZON_DEV_COMMANDS` set the development one
/// (SharedConstants.DEBUG_DEV_COMMANDS), plus Horizon's own commands when
/// the server turned them on (`set_horizon_commands`).
pub(crate) fn game_dispatcher() -> &'static Dispatcher {
    game_tree_with(
        std::env::var_os("HORIZON_DEV_COMMANDS").is_some(),
        HORIZON_COMMANDS.load(std::sync::atomic::Ordering::Relaxed),
        DEDICATED_COMMANDS.load(std::sync::atomic::Ordering::Relaxed),
        SUPERVISED_COMMANDS.load(std::sync::atomic::Ordering::Relaxed),
    )
}
/// Profiler permission in parser and report-format clientbound trees.
const MODPROFILE_PERMISSION: (u8, &str) = (3, "admins");
/// Session-only profiler literals and their execution identifiers.
const MODPROFILE_ACTIONS: [(&str, &str); 3] = [
    ("start", "modprofile.start"),
    ("stop", "modprofile.stop"),
    ("report", "modprofile.report"),
];
/// Build the command tree for one server session's registry.
pub(crate) fn session_dispatcher(registry: &RuleRegistry, features: &[String]) -> Dispatcher {
    let dev = std::env::var_os("HORIZON_DEV_COMMANDS").is_some();
    let horizon = HORIZON_COMMANDS.load(std::sync::atomic::Ordering::Relaxed);
    let dedicated = DEDICATED_COMMANDS.load(std::sync::atomic::Ordering::Relaxed);
    let supervised = SUPERVISED_COMMANDS.load(std::sync::atomic::Ordering::Relaxed);
    session_tree(registry, features, dev, horizon, dedicated, supervised)
}

pub(crate) fn session_tree(
    registry: &RuleRegistry,
    features: &[String],
    dev: bool,
    horizon: bool,
    dedicated: bool,
    supervised: bool,
) -> Dispatcher {
    let mut tree = build_for_features(
        dev,
        dedicated,
        features.iter().any(|f| f == MINECART_IMPROVEMENTS),
        registry,
    );
    if dedicated {
        super::tree_extra::register_horizon_dedicated(&mut tree, 0);
    }
    if horizon {
        horizon_commands(&mut tree, 0);
    }
    if dedicated && supervised {
        supervised_commands(&mut tree, 0);
    }
    // Game-session tooling, not part of vanilla's reference/parity dispatcher.
    let profile = tree.literal(0, "modprofile");
    tree.requires(profile, MODPROFILE_PERMISSION.0);
    for (name, id) in MODPROFILE_ACTIONS {
        let node = tree.literal(profile, name);
        tree.executes(node, id);
    }
    tree
}
/// Whether this process is a dedicated server, whose tree has the dedicated
/// commands (`/op`, `/ban`, `/whitelist`...). Single player's server thread
/// and a LAN world are integrated servers: vanilla registers none of them.
static DEDICATED_COMMANDS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// A dedicated server turns its commands on, for the trees `game_dispatcher`
/// returns from now on.
pub fn set_dedicated_commands(on: bool) {
    DEDICATED_COMMANDS.store(on, std::sync::atomic::Ordering::Relaxed);
}
/// Whether this process's server has Horizon's own commands (`/pregen`). Off
/// by default, so `/help` and the command tree are vanilla's; a dedicated
/// server turns them on with `horizon-pregen=true` in server.properties, the
/// game with `--pregen` (docs/pregeneration.md).
static HORIZON_COMMANDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Turns Horizon's own commands on or off for the trees `game_dispatcher`
/// returns from now on.
pub fn set_horizon_commands(on: bool) {
    HORIZON_COMMANDS.store(on, std::sync::atomic::Ordering::Relaxed);
}
/// Whether this dedicated server runs under `horizon-server`, which starts the game again after
/// `/restart`. Off otherwise, so the tree stays vanilla's.
static SUPERVISED_COMMANDS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// A server run by `horizon-server` turns `/restart` on, for the trees `game_dispatcher` returns
/// from now on (only a dedicated server's tree has it).
pub fn set_supervised_commands(on: bool) {
    SUPERVISED_COMMANDS.store(on, std::sync::atomic::Ordering::Relaxed);
}
fn tree_slot(dev: bool, horizon: bool, dedicated: bool, supervised: bool) -> usize {
    usize::from(dev)
        | usize::from(horizon) << 1
        | usize::from(dedicated) << 2
        | usize::from(supervised) << 3
}
/// The server.properties key that turns `/pregen` on (Horizon's own; vanilla
/// ignores keys it doesn't know).
pub const PREGEN_PROPERTY: &str = "horizon-pregen";
#[cfg(test)]
pub(crate) fn game_tree(dev: bool, horizon: bool, dedicated: bool) -> &'static Dispatcher {
    game_tree_with(dev, horizon, dedicated, false)
}
pub(crate) fn game_tree_with(
    dev: bool,
    horizon: bool,
    dedicated: bool,
    supervised: bool,
) -> &'static Dispatcher {
    static TREES: [std::sync::OnceLock<Dispatcher>; 16] =
        [const { std::sync::OnceLock::new() }; 16];
    let supervised = dedicated && supervised;
    match (dev, horizon, dedicated) {
        (true, false, false) => dispatcher(),
        (false, false, false) => release_dispatcher(),
        _ => TREES[tree_slot(dev, horizon, dedicated, supervised)].get_or_init(|| {
            let mut d = build_for(dev, dedicated);
            // The health commands are on for every dedicated server; `/pregen` waits for its flag.
            if dedicated {
                super::tree_extra::register_horizon_dedicated(&mut d, 0);
            }
            if horizon {
                horizon_commands(&mut d, 0);
            }
            if supervised {
                supervised_commands(&mut d, 0);
            }
            d
        }),
    }
}
/// `/restart`: only on a dedicated server `horizon-server` runs. It saves and stops like `/stop`, and the
/// supervisor starts the game again (docs/hosting.md). The same permission level as `/stop`.
const OWNERS: u8 = 4;
fn supervised_commands(d: &mut Dispatcher, root: usize) {
    let restart = d.literal(root, "restart");
    d.requires(restart, OWNERS);
    d.executes(restart, "restart");
}
/// Commands vanilla doesn't have, after its own: `/pregen`
/// (docs/pregeneration.md).
fn horizon_commands(d: &mut Dispatcher, root: usize) {
    let pregen = d.literal(root, "pregen");
    d.requires(pregen, GAMEMASTERS);
    let start = d.literal(pregen, "start");
    let radius = d.argument(
        start,
        "radius",
        ArgType::Integer {
            min: 0,
            max: 30_000_000,
        },
    );
    d.executes(radius, "pregen.start");
    for shape in ["square", "circle"] {
        let shape = d.literal(radius, shape);
        d.executes(shape, "pregen.start");
        let center = d.argument(shape, "center", ArgType::ColumnPos);
        d.executes(center, "pregen.start");
    }
    for (word, id) in [
        ("pause", "pregen.pause"),
        ("continue", "pregen.continue"),
        ("cancel", "pregen.cancel"),
        ("status", "pregen.status"),
    ] {
        let w = d.literal(pregen, word);
        d.executes(w, id);
    }
}
pub(crate) fn dispatcher() -> &'static Dispatcher {
    static TREE: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    TREE.get_or_init(build)
}
/// The tree of a release integrated server (no development commands).
pub(crate) fn release_dispatcher() -> &'static Dispatcher {
    static TREE: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    TREE.get_or_init(|| build_with(false))
}

/// The commands [`bedrock_command_id`] gates in production: every
/// command registered in this file that has a Bedrock handler
/// (see the module header). `titleraw` shares `/title`'s handler
/// and shape; `tp`/`xp` are the canonical Bedrock names the
/// dispatcher resolves `teleport`/`experience` to.
const BEDROCK_GATED: [&str; 31] = [
    "gamemode",
    "weather",
    "kill",
    "say",
    "me",
    "spawnpoint",
    "setworldspawn",
    "difficulty",
    "list",
    "defaultgamemode",
    "seed",
    "msg",
    "help",
    "give",
    "tp",
    "time",
    "effect",
    "enchant",
    "summon",
    "setblock",
    "fill",
    "clone",
    "xp",
    "gamerule",
    "clear",
    "locate",
    "tellraw",
    "title",
    "titleraw",
    "advancement",
    "version",
];

/// The child of `node` named `name`, if any.
fn child_named(d: &Dispatcher, node: usize, name: &str) -> Option<usize> {
    d.nodes[node]
        .children
        .iter()
        .copied()
        .find(|&c| d.nodes[c].name() == name)
}

/// This tree harmonized to the Bedrock forms of [`BEDROCK_GATED`], for
/// the production gate only; the parity tree above is untouched.
/// Bedrock differences, each matching the advertised Bedrock
/// overloads in `src/commands.rs`: `/say`, `/me` and `/msg` messages
/// are raw text (no Java 256-unit cap or selector interpolation);
/// `/difficulty` takes the numeric ids its Bedrock enum offers;
/// `/gamemode` and `/defaultgamemode` tokens are validated in
/// [`normalize_bedrock_args`] through the same `bedrock_gamemode`
/// owner the handlers convert with (full names, `s`/`c`/`a`, and
/// the numeric ids by integer value — `+1`/`01`/`-0` included,
/// spectator's Java id `3` excluded) and placeholdered to a full
/// name this tree parses;
/// `/spawnpoint` takes a bare position with no player; and the
/// `/spawnpoint`/`/setworldspawn` positions are Bedrock positions
/// (float/`~`-relative/`^`-local coordinates, as the production
/// handlers resolve them), not Java block positions, with the
/// handlers' trailing angle allowed after a bare position too.
fn bedrock_tree() -> &'static (Dispatcher, super::args::Registries) {
    // The gate's parse registries ride with the tree in one
    // `OnceLock`: both are immutable after registration (`parse`
    // only reads them), and rebuilding the default `Registries`
    // (58 fields, dozens of empty collections) on every gated
    // command was pure overhead beside the cached tree.
    static TREE: std::sync::OnceLock<(Dispatcher, super::args::Registries)> =
        std::sync::OnceLock::new();
    TREE.get_or_init(|| {
        let mut d = release_dispatcher().clone();
        // Raw Bedrock messages: say/me take the message directly,
        // msg after its targets.
        for name in ["say", "me"] {
            if let Some(cmd) = d.find(name) {
                for i in 0..d.nodes[cmd].children.len() {
                    let child = d.nodes[cmd].children[i];
                    if let NodeKind::Argument { ty, .. } = &mut d.nodes[child].kind {
                        *ty = ArgType::Greedy;
                    }
                }
            }
        }
        if let Some(msg) = d.find("msg")
            && let Some(targets) = child_named(&d, msg, "targets")
        {
            for i in 0..d.nodes[targets].children.len() {
                let child = d.nodes[targets].children[i];
                if let NodeKind::Argument { ty, .. } = &mut d.nodes[child].kind {
                    *ty = ArgType::Greedy;
                }
            }
        }
        // Numeric Bedrock enum values beside the Java names.
        if let Some(difficulty) = d.find("difficulty") {
            for value in ["0", "1", "2", "3"] {
                let node = d.literal(difficulty, value);
                d.executes(node, "difficulty");
            }
        }
        // Bedrock positions are float coordinates, not Java block
        // positions: retarget the spawnpoint/setworldspawn `pos`
        // arguments (the gate discards parsed values, so centering
        // is off) and add the bare-position spawnpoint form, angle
        // included, that the handler resolves.
        let position = ArgType::Vec3 { center: false };
        if let Some(spawnpoint) = d.find("spawnpoint") {
            if let Some(targets) = child_named(&d, spawnpoint, "targets")
                && let Some(pos) = child_named(&d, targets, "pos")
                && let NodeKind::Argument { ty, .. } = &mut d.nodes[pos].kind
            {
                *ty = position.clone();
            }
            let pos = d.argument(spawnpoint, "spawnPos", position.clone());
            d.executes(pos, "spawnpoint");
            let angle = d.argument(pos, "angle", ArgType::Angle);
            d.executes(angle, "spawnpoint");
        }
        if let Some(setworldspawn) = d.find("setworldspawn")
            && let Some(pos) = child_named(&d, setworldspawn, "pos")
            && let NodeKind::Argument { ty, .. } = &mut d.nodes[pos].kind
        {
            *ty = position.clone();
        }
        bedrock_subtrees(&mut d);
        // Permission is already enforced by the Bedrock
        // dispatcher, so the gate parses at owner level; every
        // registry stays empty, exactly as the per-call default
        // this replaces.
        let reg = super::args::Registries {
            permission: 4,
            ..super::args::Registries::default()
        };
        (d, reg)
    })
}

/// Detach a command's Java subtree in the Bedrock gate tree so it
/// can be rebuilt in its Bedrock form. The orphaned nodes stay in
/// the table unreachable; this tree is only ever parsed, never
/// serialized. The parity tree is a different `Dispatcher`.
fn reset_command(d: &mut Dispatcher, name: &str) -> Option<usize> {
    let node = d.find(name)?;
    d.nodes[node].children.clear();
    d.nodes[node].command = None;
    d.nodes[node].redirect = None;
    Some(node)
}

/// A placeholder word argument (the gate substitutes the real
/// name/block/item token, whose resolution the handlers own).
fn word(d: &mut Dispatcher, parent: usize, name: &str, id: &'static str) -> usize {
    let node = d.argument(parent, name, ArgType::Word);
    d.executes(node, id);
    node
}

fn target(d: &mut Dispatcher, parent: usize) -> usize {
    d.argument(parent, "targets", PLAYERS)
}

fn position(d: &mut Dispatcher, parent: usize) -> usize {
    d.argument(parent, "pos", ArgType::Vec3 { center: false })
}

/// `/effect ... <effect>` tail: `[seconds] [amplifier]
/// [hideParticles]`, seconds/hide gated by placeholder (a Java
/// long the handler caps, a bare Bedrock bool), amplifier by the
/// tree's own integer range.
fn effect_tail(d: &mut Dispatcher, node: usize) {
    let seconds = word(d, node, "seconds", "effect");
    let amplifier = d.argument(
        seconds,
        "amplifier",
        ArgType::Integer { min: 0, max: 255 },
    );
    d.executes(amplifier, "effect");
    word(d, amplifier, "hideParticles", "effect");
}

/// `/clone` suffix after the destination: `[replace|masked|
/// filtered ...] [move|force|normal]` in either order, each at
/// most once. `filtered` takes `[cloneMode] <block> [states]`
/// (Bedrock order) or `<block> [states] [cloneMode]` (Java
/// order); the gate scan in [`bedrock_command_id`] placeholders
/// the block/states tokens and rejects a states-position token
/// that is not a `[states]` list.
fn clone_suffix(d: &mut Dispatcher, node: usize, mask: bool, clone: bool) {
    if !mask {
        for mode in ["replace", "masked"] {
            let n = d.literal(node, mode);
            d.executes(n, "clone");
            clone_suffix(d, n, true, clone);
        }
        let filtered = d.literal(node, "filtered");
        clone_filtered(d, filtered, clone);
    }
    if !clone {
        for mode in ["move", "force", "normal"] {
            let n = d.literal(node, mode);
            d.executes(n, "clone");
            clone_suffix(d, n, mask, true);
        }
    }
}

fn clone_filtered(d: &mut Dispatcher, node: usize, clone: bool) {
    let block = word(d, node, "filter", "clone");
    clone_after_filter(d, block, clone);
    if !clone {
        for mode in ["move", "force", "normal"] {
            let n = d.literal(node, mode);
            let block = word(d, n, "filter", "clone");
            clone_after_filter(d, block, true);
        }
    }
}

fn clone_after_filter(d: &mut Dispatcher, node: usize, clone: bool) {
    let states = word(d, node, "states", "clone");
    if !clone {
        for mode in ["move", "force", "normal"] {
            let n = d.literal(states, mode);
            d.executes(n, "clone");
            let n = d.literal(node, mode);
            d.executes(n, "clone");
        }
    }
}

/// Rebuild, in the Bedrock gate tree only, the subtrees whose
/// Bedrock form diverges from the Java registrations above.
/// Executable ids are the canonical Bedrock dispatch names (`tp`
/// and `xp` arrive through the Java tree's redirect aliases).
fn bedrock_subtrees(d: &mut Dispatcher) {
    // help [<page|command>], version [<plugin>]: one placeholder
    // token (a page number, `/name`, `minecraft:name`, a plugin).
    for name in ["help", "version"] {
        if let Some(root) = reset_command(d, name) {
            d.executes(root, name);
            word(d, root, "arg", name);
        }
    }
    // gamerule [<rule> [<value>]]: bare lists every rule; rule
    // names/values are Bedrock's, resolved by the handler.
    if let Some(root) = reset_command(d, "gamerule") {
        d.executes(root, "gamerule");
        let rule = word(d, root, "rule", "gamerule");
        word(d, rule, "value", "gamerule");
    }
    // advancement <grant|revoke|test> <player> [<advancement>]:
    // the advancement token is placeholdered here, so
    // `normalize_bedrock_args` owns its identifier syntax (the
    // handler stores the name verbatim and has no catalog to
    // reject a junk id with).
    if let Some(root) = reset_command(d, "advancement") {
        for action in ["grant", "revoke", "test"] {
            let a = d.literal(root, action);
            let t = target(d, a);
            d.executes(t, "advancement");
            word(d, t, "advancement", "advancement");
        }
    }
    // give <player> <item> [<amount> [<data> [<components>]]]
    if let Some(root) = reset_command(d, "give") {
        let t = target(d, root);
        let item = word(d, t, "item", "give");
        let amount = d.argument(item, "amount", integer(1));
        d.executes(amount, "give");
        let data = word(d, amount, "data", "give");
        word(d, data, "components", "give");
    }
    // clear [<player> [<item> [<data> [<maxCount>]]]]
    if let Some(root) = reset_command(d, "clear") {
        d.executes(root, "clear");
        let t = target(d, root);
        d.executes(t, "clear");
        let item = word(d, t, "item", "clear");
        let data = word(d, item, "data", "clear");
        let max = d.argument(
            data,
            "maxCount",
            ArgType::Integer { min: -1, max: i32::MAX },
        );
        d.executes(max, "clear");
    }
    // enchant <player> <enchantment> [<level>]
    if let Some(root) = reset_command(d, "enchant") {
        let t = target(d, root);
        let name = word(d, t, "enchantment", "enchant");
        let level = d.argument(name, "level", integer(1));
        d.executes(level, "enchant");
    }
    // effect <player> <effect> [seconds] [amplifier]
    // [hideParticles] | effect <player> clear [<effect>], plus the
    // Java give/clear-first forms the handler also accepts.
    if let Some(root) = reset_command(d, "effect") {
        let t = target(d, root);
        let clear = d.literal(t, "clear");
        d.executes(clear, "effect");
        word(d, clear, "effect", "effect");
        let name = word(d, t, "effect", "effect");
        effect_tail(d, name);
        let give = d.literal(root, "give");
        let t = target(d, give);
        let name = word(d, t, "effect", "effect");
        effect_tail(d, name);
        let clear = d.literal(root, "clear");
        let t = target(d, clear);
        d.executes(t, "effect");
        word(d, t, "effect", "effect");
    }
    // time set <spec|ticks> | add <ticks> | query
    // [<daytime|gametime|day>]; tick counts are Java longs the
    // handler wraps, gated by placeholder.
    if let Some(root) = reset_command(d, "time") {
        let set = d.literal(root, "set");
        for spec in ["day", "noon", "sunset", "night", "midnight", "sunrise"] {
            let n = d.literal(set, spec);
            d.executes(n, "time");
        }
        word(d, set, "time", "time");
        let add = d.literal(root, "add");
        word(d, add, "time", "time");
        let query = d.literal(root, "query");
        d.executes(query, "time");
        for kind in ["daytime", "gametime", "day"] {
            let n = d.literal(query, kind);
            d.executes(n, "time");
        }
    }
    // xp <amount>[L] [<player>] (Bedrock), plus the Java
    // add|set <player> <amount> [<points|levels>] and
    // query <player> extension the handler keeps.
    if let Some(root) = reset_command(d, "experience") {
        let amount = word(d, root, "amount", "xp");
        let t = target(d, amount);
        d.executes(t, "xp");
        for action in ["add", "set"] {
            let a = d.literal(root, action);
            let t = target(d, a);
            let amount = word(d, t, "amount", "xp");
            for kind in ["points", "levels"] {
                let n = d.literal(amount, kind);
                d.executes(n, "xp");
            }
        }
        let query = d.literal(root, "query");
        let t = target(d, query);
        d.executes(t, "xp");
    }
    // locate <feature> [<useNewChunksOnly>] (Bedrock), plus
    // locate <structure|biome|poi> <name> [<useNewChunksOnly>
    // for structure only]. The gate rejects a bare keyword,
    // which the feature argument would otherwise swallow.
    if let Some(root) = reset_command(d, "locate") {
        let feature = word(d, root, "feature", "locate");
        word(d, feature, "useNewChunksOnly", "locate");
        let structure = d.literal(root, "structure");
        let name = word(d, structure, "name", "locate");
        word(d, name, "useNewChunksOnly", "locate");
        for kind in ["biome", "poi"] {
            let k = d.literal(root, kind);
            word(d, k, "name", "locate");
        }
    }
    // tellraw <player> <message...>: raw Bedrock JSON/text.
    if let Some(root) = reset_command(d, "tellraw") {
        let t = target(d, root);
        let message = d.argument(t, "message", ArgType::Greedy);
        d.executes(message, "tellraw");
    }
    // title <player> clear|reset | title|subtitle|actionbar
    // <text...> | times <fadeIn> <stay> <fadeOut> (titleraw
    // shares this shape and handler).
    if let Some(root) = reset_command(d, "title") {
        let t = target(d, root);
        for action in ["clear", "reset"] {
            let n = d.literal(t, action);
            d.executes(n, "title");
        }
        for action in ["title", "subtitle", "actionbar"] {
            let n = d.literal(t, action);
            let text = d.argument(n, "text", ArgType::Greedy);
            d.executes(text, "title");
        }
        let times = d.literal(t, "times");
        let fade_in = d.argument(times, "fadeIn", ArgType::Word);
        let stay = d.argument(fade_in, "stay", ArgType::Word);
        word(d, stay, "fadeOut", "title");
    }
    // summon <entity> [<spawnPos> [<spawnEvent> [<nameTag>]]] |
    // summon <entity> <nameTag> [<spawnPos>]
    if let Some(root) = reset_command(d, "summon") {
        let entity = word(d, root, "entity", "summon");
        let pos = position(d, entity);
        d.executes(pos, "summon");
        let event = word(d, pos, "spawnEvent", "summon");
        word(d, event, "nameTag", "summon");
        let tag = word(d, entity, "nameTag", "summon");
        let pos = position(d, tag);
        d.executes(pos, "summon");
    }
    // setblock <pos> <block> [<states>] [<replace|destroy|keep>]
    if let Some(root) = reset_command(d, "setblock") {
        let pos = position(d, root);
        let block = word(d, pos, "block", "setblock");
        let states = word(d, block, "states", "setblock");
        for mode in ["replace", "destroy", "keep"] {
            let n = d.literal(block, mode);
            d.executes(n, "setblock");
            let n = d.literal(states, mode);
            d.executes(n, "setblock");
        }
    }
    // fill <from> <to> <block> [<states>] [<mode> [<filter>
    // [<filterStates>]]]; the filter tail is replace-only.
    if let Some(root) = reset_command(d, "fill") {
        let from = position(d, root);
        let to = position(d, from);
        let block = word(d, to, "block", "fill");
        let states = word(d, block, "states", "fill");
        for parent in [block, states] {
            let replace = d.literal(parent, "replace");
            d.executes(replace, "fill");
            let filter = word(d, replace, "filter", "fill");
            word(d, filter, "filterStates", "fill");
            for mode in ["destroy", "keep", "hollow", "outline"] {
                let n = d.literal(parent, mode);
                d.executes(n, "fill");
            }
        }
    }
    // clone <begin> <end> <destination> [mask] [cloneMode]
    if let Some(root) = reset_command(d, "clone") {
        let begin = position(d, root);
        let end = position(d, begin);
        let dest = position(d, end);
        d.executes(dest, "clone");
        clone_suffix(d, dest, false, false);
    }
    // tp <pos> | tp <victim> <destination> | tp <victim> <pos>
    // [<yaw> [<pitch>]] (teleport canonicalises to tp; the `tp`
    // redirect alias reaches this subtree).
    if let Some(root) = reset_command(d, "teleport") {
        let pos = position(d, root);
        d.executes(pos, "tp");
        let victim = target(d, root);
        let dest = target(d, victim);
        d.executes(dest, "tp");
        let pos = position(d, victim);
        d.executes(pos, "tp");
        let yaw = d.argument(pos, "yaw", ArgType::Angle);
        d.executes(yaw, "tp");
        let pitch = d.argument(yaw, "pitch", ArgType::Angle);
        d.executes(pitch, "tp");
    }
}

/// Whether `args[index]` is one of `words`, ASCII-case-insensitively
/// (Bedrock literals are). Allocation-free: the gate runs this on
/// every command, where lower-casing a copy of the token just to
/// compare it against a literal was pure waste.
fn arg_is<S: AsRef<str>>(args: &[S], index: usize, words: &[&str]) -> bool {
    args.get(index)
        .is_some_and(|a| words.iter().any(|w| a.as_ref().eq_ignore_ascii_case(w)))
}

/// Whether a token starts like a coordinate (the handlers' own
/// first-character test for a bare position). Byte-wise: every
/// starter is ASCII, so a multi-byte first character is not one,
/// exactly as the character test this replaces decided.
fn starts_like_coord(token: &str) -> bool {
    matches!(
        token.as_bytes().first(),
        Some(b'~' | b'^' | b'-' | b'.' | b'0'..=b'9')
    )
}

/// Whether a token holds whitespace, with `char::is_whitespace`
/// semantics: the ASCII set (vertical tab included, which
/// `u8::is_ascii_whitespace` omits) is decided in one byte pass,
/// and only a token with non-ASCII bytes pays the Unicode scan.
fn has_whitespace(token: &str) -> bool {
    let mut non_ascii = false;
    for b in token.bytes() {
        if matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
            return true;
        }
        non_ascii |= !b.is_ascii();
    }
    non_ascii && token.chars().any(char::is_whitespace)
}

/// Whether whitespace inside the token at `index` is content (a
/// message, a target/item/block name, a components/nameTag token)
/// rather than smuggled extra tokens; see [`bedrock_command_id`].
fn content_position(name: &str, args: &[String], index: usize) -> bool {
    match name {
        "say" | "me" | "msg" | "tellraw" | "help" | "version" | "gamerule" => true,
        "kill" | "clear" => index <= 1,
        "gamemode" => index == 1,
        "spawnpoint" => index == 0 && !starts_like_coord(&args[0]),
        // Only the target may hold whitespace; an advancement
        // id is a single identifier token (see
        // `normalize_bedrock_args`).
        "advancement" => index == 1,
        "give" => index <= 1 || index == 4,
        "enchant" => index <= 1,
        "effect" => {
            // Target and effect-name positions, both orders.
            if arg_is(args, 0, &["give", "clear"]) {
                index == 1 || index == 2
            } else {
                index == 0 || (index == 1 && !arg_is(args, 1, &["clear"]))
            }
        }
        "xp" => index == 1,
        "locate" => {
            index
                == if arg_is(args, 0, &["structure", "biome", "poi"]) {
                    1
                } else {
                    0
                }
        }
        "title" | "titleraw" => {
            index == 0
                || (index >= 2 && arg_is(args, 1, &["title", "subtitle", "actionbar"]))
        }
        "summon" => {
            index == 0
                || if args.get(1).is_some_and(|a| is_coord_token(a)) {
                    index == 4 || index == 5
                } else {
                    index == 1
                }
        }
        "setblock" => index == 3 || (index == 4 && args[4].starts_with('[')),
        "fill" => {
            index == 6
                || (index == 7 && args[7].starts_with('['))
                || (index >= 8 && args[index].starts_with('['))
                || (index == 8 && arg_is(args, 7, &["replace"]))
                || (index == 9
                    && args.get(7).is_some_and(|a| a.starts_with('['))
                    && arg_is(args, 8, &["replace"]))
        }
        "clone" => index >= 9 && clone_content_position(args, index),
        "tp" => {
            !(args.len() == 3 && args.iter().all(|a| starts_like_coord(a)))
                && (index == 0 || (index == 1 && args.len() == 2))
        }
        _ => false,
    }
}

/// The handler's own coordinate test for `/summon`'s second token.
fn is_coord_token(token: &str) -> bool {
    token.starts_with('~')
        || token.starts_with('^')
        || super::args::java_parse_double(token).is_some()
}

/// Whether `index` in a `/clone` suffix is the filter block or
/// its `[states]` token (the scan in [`normalize_bedrock_args`]
/// validates the suffix grammar itself).
fn clone_content_position<S: AsRef<str>>(args: &[S], index: usize) -> bool {
    // `filtered` is the mask mode, and mask/clone mode each occur
    // at most once, so in a line the suffix scan in
    // `normalize_bedrock_args` accepts it sits at suffix slot 9,
    // or slot 10 after the clone mode. A later `filtered` is
    // rejected there whatever its block token holds, so scanning
    // the whole (unbounded) suffix for it here only delayed the
    // whitespace rejection of a long junk line.
    let mut i = 9;
    while i < args.len() && i <= 10 {
        if args[i].as_ref().eq_ignore_ascii_case("filtered") {
            let mut at = i + 1;
            if arg_is(args, at, &["move", "force", "normal"]) {
                at += 1;
            }
            return index == at || (index == at + 1 && args[index].as_ref().starts_with('['));
        }
        i += 1;
    }
    false
}

/// Placeholder substitution and token-class validation for the
/// rebuilt Bedrock subtrees: targets become `@a`, name/block/item
/// tokens become a word, Java-long tokens (time ticks, effect
/// seconds, clear/xp amounts) are range-checked and
/// become `0`, bare Bedrock bools become `true`, Bedrock numeric
/// spellings Brigadier cannot read (`+5`, `1e2`, `~+2`) in int,
/// coordinate and angle positions are checked through the same
/// `bedrock_int`/`bedrock_coord`/`bedrock_angle` owners the
/// handlers convert with, and the setblock/fill/clone mode/state positions the
/// placeholder words would otherwise swallow are checked here.
/// `None` rejects the line before the tree parse.
fn normalize_bedrock_args(name: &str, args: &mut [Cow<'_, str>]) -> Option<()> {
    fn put(args: &mut [Cow<'_, str>], index: usize, value: &'static str) {
        if let Some(arg) = args.get_mut(index) {
            *arg = Cow::Borrowed(value);
        }
    }
    fn long_at(args: &mut [Cow<'_, str>], index: usize, min: i64) -> Option<()> {
        if let Some(arg) = args.get(index) {
            match horizon_core::text::parse_java_long(arg.as_ref()) {
                Some(v) if v >= min => put(args, index, "0"),
                _ => return None,
            }
        }
        Some(())
    }
    fn bool_at(args: &mut [Cow<'_, str>], index: usize) -> Option<()> {
        if let Some(arg) = args.get(index) {
            super::args::bedrock_bool(arg.as_ref())?;
            put(args, index, "true");
        }
        Some(())
    }
    // Bedrock numeric spellings Brigadier's reader cannot read
    // (`+5`, `1e2`, `~+2`, hex doubles) resolve through the same
    // `bedrock_int`/`bedrock_coord`/`bedrock_angle` owners the
    // production handlers convert with, then placeholder to a
    // spelling the tree reads; ranges and finiteness are the
    // handlers', so the gate neither rejects a live form nor
    // admits one the handler would refuse.
    fn int_at(
        args: &mut [Cow<'_, str>],
        index: usize,
        min: i32,
        max: i32,
        placeholder: &'static str,
    ) -> Option<()> {
        if let Some(arg) = args.get(index) {
            super::args::bedrock_int(arg.as_ref(), min, max)?;
            put(args, index, placeholder);
        }
        Some(())
    }
    fn coord_at(args: &mut [Cow<'_, str>], index: usize) -> Option<()> {
        if let Some(arg) = args.get(index) {
            super::args::bedrock_coord(arg.as_ref(), 0.0)?;
            // Keep the coordinate class: the tree (like the
            // handler) takes all-`^` local or no-`^` world, and
            // rejects a mix.
            let placeholder = match arg.as_bytes().first() {
                Some(b'^') => "^",
                Some(b'~') => "~",
                _ => "0",
            };
            put(args, index, placeholder);
        }
        Some(())
    }
    fn coords_at(args: &mut [Cow<'_, str>], start: usize) -> Option<()> {
        for index in start..start + 3 {
            coord_at(args, index)?;
        }
        Some(())
    }
    fn angle_at(args: &mut [Cow<'_, str>], index: usize) -> Option<()> {
        if let Some(arg) = args.get(index) {
            super::args::bedrock_angle(arg.as_ref(), 0.0)?;
            put(args, index, "0");
        }
        Some(())
    }
    // Effect/enchantment/locate/summon names are vanilla ids
    // the handlers resolve by short name (`rsplit(':')`), so a
    // foreign or repeated namespace (`foo:speed`,
    // `minecraft:foo:speed`) placeholdered to `x` here would be
    // stripped there and claimed as the vanilla effect,
    // enchantment, structure or entity it is not. `/summon`'s
    // handler refuses a foreign namespace itself, but its
    // short-name check let the repeated form
    // (`minecraft:foo:zombie`) through as a zombie summon.
    // A bare name or the `minecraft:` namespace only,
    // through the same `bedrock_id` owner; a token that is not
    // an id at all is a usage error here instead of an
    // unknown-name error there.
    fn vanilla_id_at(args: &mut [Cow<'_, str>], index: usize) -> Option<()> {
        if let Some(arg) = args.get(index) {
            let id = super::args::bedrock_id(arg.as_ref())?;
            if !id.starts_with("minecraft:") {
                return None;
            }
            put(args, index, "x");
        }
        Some(())
    }
    match name {
        "help" | "version" => put(args, 0, "x"),
        "gamerule" => {
            put(args, 0, "x");
            put(args, 1, "x");
        }
        "advancement" => {
            put(args, 1, "@a");
            // The placeholder word would otherwise swallow any
            // junk token and the handler would store it as a
            // literal advancement (`grant Alice bogus!!!`
            // claimed a grant). `everything` is the one
            // non-identifier form; a quoted id is rejected too,
            // because the handler stores the token verbatim,
            // quotes included, so it could never match the
            // unquoted id on a later test/revoke.
            if let Some(name) = args.get(2)
                && name.as_ref() != "everything"
                && (name.contains('"') || super::args::bedrock_id(name.as_ref()).is_none())
            {
                return None;
            }
            put(args, 2, "x");
        }
        "gamemode" | "defaultgamemode" => {
            // Same owner the handlers convert with, so the gate
            // neither rejects the Bedrock numeric spellings it
            // accepts by integer value (`+1`, `01`, `-0` — the
            // literal nodes this replaces only knew the bare
            // digits) nor admits spectator's Java id `3`, which
            // Bedrock's int overload has no token for and the
            // handler refuses. Placeholder to a full name the
            // tree's GameMode argument parses.
            if let Some(arg) = args.get(0) {
                super::args::bedrock_gamemode(arg.as_ref())?;
                put(args, 0, "survival");
            }
        }
        "weather" => int_at(args, 1, 0, i32::MAX, "0")?,
        "spawnpoint" => {
            // The handler's own first-token test decides whether
            // a position starts at 0 (bare) or 1 (after a target);
            // a trailing angle follows either position.
            let bare = args.first().is_some_and(|a| starts_like_coord(a));
            // A bare position is a triple: a lone coordinate
            // (`spawnpoint 1`) placeholdered to `0` would parse
            // as the target form, while the handler reads the
            // token as a position start and errors on it.
            if bare && args.len() < 3 {
                return None;
            }
            let base = if bare {
                Some(0)
            } else if args.len() > 1 {
                Some(1)
            } else {
                None
            };
            if let Some(base) = base {
                coords_at(args, base)?;
                angle_at(args, base + 3)?;
            }
        }
        "setworldspawn" => {
            coords_at(args, 0)?;
            angle_at(args, 3)?;
        }
        "give" => {
            put(args, 0, "@a");
            put(args, 1, "x");
            int_at(args, 2, 1, i32::MAX, "1")?;
            if let Some(data) = args.get(3) {
                // Same owner the handler converts with, so the
                // Bedrock spellings it accepts (`+5`, values past
                // i32) pass the gate too; a local `parse::<u32>`
                // here rejected `+5` before the handler saw it.
                super::args::bedrock_u32(data.as_ref())?;
                put(args, 3, "0");
            }
            put(args, 4, "x");
        }
        "clear" => {
            put(args, 0, "@a");
            put(args, 1, "x");
            long_at(args, 2, -1)?;
            int_at(args, 3, -1, i32::MAX, "0")?;
        }
        "enchant" => {
            put(args, 0, "@a");
            vanilla_id_at(args, 1)?;
            int_at(args, 2, 1, i32::MAX, "1")?;
        }
        "effect" => {
            let java_first = arg_is(args, 0, &["give", "clear"]);
            let (action, base) = if java_first {
                (
                    if arg_is(args, 0, &["clear"]) {
                        "clear"
                    } else {
                        "give"
                    },
                    2,
                )
            } else if arg_is(args, 1, &["clear"]) {
                ("clear", 2)
            } else {
                ("give", 1)
            };
            let target_at = if java_first { 1 } else { 0 };
            put(args, target_at, "@a");
            if action == "clear" {
                vanilla_id_at(args, base)?;
            } else {
                vanilla_id_at(args, base)?;
                long_at(args, base + 1, -1)?;
                int_at(args, base + 2, 0, 255, "0")?;
                bool_at(args, base + 3)?;
            }
        }
        "time" => {
            if arg_is(args, 0, &["set"])
                && !arg_is(
                    args,
                    1,
                    &["day", "noon", "sunset", "night", "midnight", "sunrise"],
                )
            {
                long_at(args, 1, i64::MIN)?;
            } else if arg_is(args, 0, &["add"]) {
                long_at(args, 1, i64::MIN)?;
            }
        }
        "xp" => {
            if arg_is(args, 0, &["add", "set"]) {
                put(args, 1, "@a");
                long_at(
                    args,
                    2,
                    if arg_is(args, 0, &["set"]) {
                        0
                    } else {
                        i64::MIN
                    },
                )?;
            } else if arg_is(args, 0, &["query"]) {
                put(args, 1, "@a");
            } else {
                // Bedrock amount: an int, optionally `L`-suffixed.
                let raw = args.first()?;
                let digits = raw.strip_suffix(['L', 'l']).unwrap_or(raw);
                horizon_core::text::parse_java_integer(digits)?;
                put(args, 0, "0");
                put(args, 1, "@a");
            }
        },
        "locate" => {
            let keyword = arg_is(args, 0, &["structure", "biome", "poi"]);
            if keyword && args.len() < 2 {
                return None;
            }
            let name_at = if keyword { 1 } else { 0 };
            vanilla_id_at(args, name_at)?;
            // useNewChunksOnly: structure/bare form only; a
            // trailing token after biome/poi is left for the
            // tree to reject.
            if !arg_is(args, 0, &["biome", "poi"]) {
                bool_at(args, name_at + 1)?;
            }
        }
        "tellraw" => put(args, 0, "@a"),
        "title" | "titleraw" => {
            put(args, 0, "@a");
            if arg_is(args, 1, &["times"]) {
                // TitleCommand's times are IntegerArgumentType
                // .integer(0) tick counts and the advertised
                // Bedrock overloads type them int, so a value
                // past i32 is a usage error here; gating them as
                // Java longs let `times 9999999999 70 20` through
                // and the SetTitle packet silently clamped it to
                // i32::MAX while the reply claimed success.
                for index in 2..5 {
                    int_at(args, index, 0, i32::MAX, "0")?;
                }
            }
        }
        "summon" => {
            vanilla_id_at(args, 0)?;
            if args.get(1).is_some_and(|a| is_coord_token(a)) {
                // A coordinate second token starts a position
                // triple in the handler, never a nameTag: a lone
                // coordinate (`summon zombie 1`) placeholdered to
                // `0` would parse as the nameTag form, and the
                // handler would then summon at the sender,
                // silently ignoring the token.
                if args.len() < 4 {
                    return None;
                }
                coords_at(args, 1)?;
                put(args, 4, "x");
                put(args, 5, "x");
            } else {
                put(args, 1, "x");
                if args.len() > 2 {
                    coords_at(args, 2)?;
                }
            }
        }
        "setblock" => {
            coords_at(args, 0)?;
            put(args, 3, "x");
            // A non-`[states]` token after the block must be the
            // mode; the states placeholder would swallow junk.
            let mode_at = if args.get(4).is_some_and(|a| a.starts_with('[')) {
                put(args, 4, "x");
                5
            } else {
                4
            };
            if mode_at < args.len() && !arg_is(args, mode_at, &["replace", "destroy", "keep"]) {
                return None;
            }
        }
        "fill" => {
            coords_at(args, 0)?;
            coords_at(args, 3)?;
            put(args, 6, "x");
            let mode_at = if args.get(7).is_some_and(|a| a.starts_with('[')) {
                put(args, 7, "x");
                8
            } else {
                7
            };
            if mode_at < args.len() {
                if !arg_is(
                    args,
                    mode_at,
                    &["replace", "destroy", "keep", "hollow", "outline"],
                ) {
                    return None;
                }
                if arg_is(args, mode_at, &["replace"]) && args.len() > mode_at + 1 {
                    put(args, mode_at + 1, "x");
                    if args.len() > mode_at + 2 {
                        if !args[mode_at + 2].starts_with('[') {
                            return None;
                        }
                        put(args, mode_at + 2, "x");
                    }
                }
            }
        }
        "clone" => {
            coords_at(args, 0)?;
            coords_at(args, 3)?;
            coords_at(args, 6)?;
            // Suffix grammar scan (mask/clone mode each at most
            // once, `filtered` needs its block): the tree's
            // states placeholder would otherwise swallow a
            // duplicate clone mode or junk after the filter.
            let mut mask = false;
            let mut clone = false;
            let mut i = 9;
            while i < args.len() {
                if !mask && arg_is(args, i, &["replace", "masked"]) {
                    mask = true;
                } else if !mask && arg_is(args, i, &["filtered"]) {
                    mask = true;
                    let mut at = i + 1;
                    if arg_is(args, at, &["move", "force", "normal"]) {
                        if clone {
                            return None;
                        }
                        clone = true;
                        at += 1;
                    }
                    if at >= args.len() {
                        return None;
                    }
                    put(args, at, "x");
                    i = at;
                    if args.get(i + 1).is_some_and(|a| a.starts_with('[')) {
                        put(args, i + 1, "x");
                        i += 1;
                    }
                } else if !clone && arg_is(args, i, &["move", "force", "normal"]) {
                    clone = true;
                } else {
                    return None;
                }
                i += 1;
            }
        }
        "tp" => {
            let bare_pos = args.len() == 3 && args.iter().all(|a| starts_like_coord(a));
            if bare_pos {
                coords_at(args, 0)?;
            } else {
                put(args, 0, "@a");
                if args.len() == 2 {
                    put(args, 1, "@a");
                }
                if args.len() >= 4 {
                    coords_at(args, 1)?;
                }
                for index in 4..6 {
                    angle_at(args, index)?;
                }
            }
        }
        _ => {}
    }
    Some(())
}

/// The production gate `src/commands.rs` dispatches the
/// [`BEDROCK_GATED`] commands through: parse `name` + `args` (the
/// canonical command name and tokenized arguments the Bedrock
/// dispatcher already resolved) against [`bedrock_tree`] and return
/// the executable command id, or `None` when the line is not a
/// syntactically valid invocation. Permission is already enforced by
/// the Bedrock dispatcher, so the parse runs at owner level. Bedrock
/// literals are case-insensitive, so the gate parses a lower-cased
/// view (semantics still see the original arguments; `/summon`
/// keeps its case, below, and the case-strict tokens the handlers
/// read verbatim are checked before lower-casing). A target is
/// parsed via the `@a` placeholder: selector internals (including
/// the Bedrock-only `family=`/`hasitem=` options and the tolerant
/// repeated/junk-range forms production accepts) and plain Bedrock
/// names (quoted, over Java's 16-unit player-name cap, or holding
/// characters Java's unquoted string rejects — all kept however
/// long by `selector::from_bedrock`) are owned by the selector
/// folding and enforced by the handlers, not by this tree; the gate
/// owns only the command shape around the target token. Name,
/// block, item and Java-long tokens are placeholdered the same way
/// (see [`normalize_bedrock_args`]); their resolution stays with
/// the handlers. The one exception is `/spawnpoint`'s first token,
/// which is a bare position when it starts like a coordinate (the
/// handler's own test), so only a non-coordinate first token is a
/// target there.
pub fn bedrock_command_id(name: &str, args: &[String]) -> Option<&'static str> {
    if !BEDROCK_GATED.contains(&name) {
        return None;
    }
    // The gate re-joins tokenized args into a line, so a single
    // quoted arg holding whitespace would otherwise smuggle extra
    // tokens past the tree (e.g. `/weather "clear 5"` parsed as
    // kind+duration while the handler took the whole arg as the
    // kind and claimed success), and an empty quoted arg would
    // parse as a present-but-empty Greedy message or be masked by
    // the target placeholder. Reject both, except whitespace where
    // it is the content (see `content_position`).
    for (index, arg) in args.iter().enumerate() {
        if arg.is_empty() {
            return None;
        }
        // Whitespace first: the common token has none, and then
        // `content_position` (a per-command scan) never runs.
        if has_whitespace(arg) && !content_position(name, args, index) {
            return None;
        }
    }
    // Lower-casing below must not mask the one token a handler
    // reads case-strictly: `/advancement`'s `everything` is
    // compared verbatim, so `Everything` passed as the keyword
    // and was stored as a literal advancement of that name
    // instead. The same masking hid uppercase in an advancement
    // id from `normalize_bedrock_args`' `bedrock_id` check: a
    // vanilla resource location is lowercase-only, and the
    // handler stores the id verbatim, so `Minecraft:story/root`
    // claimed a grant no later test/revoke of the canonical id
    // could match. Reject both spellings here, on the original
    // arguments, like the `/summon` case below. (The bool
    // tokens, `/effect`'s hideParticles and `/locate`'s
    // useNewChunksOnly, need no such check: the handlers read
    // them through `bedrock_bool`, which accepts `true`/`false`
    // in any case and honours the value, and
    // `normalize_bedrock_args` validates them through that same
    // owner.)
    if name == "advancement"
        && let Some(token) = args.get(2)
        && token.bytes().any(|b| b.is_ascii_uppercase())
    {
        return None;
    }
    // `/summon` is the one gated command whose second-token
    // classification is case-sensitive: the handler reads
    // `Infinity`/`NaN` (Java `Double.parseDouble` spellings) as a
    // coordinate but lowercase `infinity`/`nan` as a nameTag.
    // Lower-casing here reclassified `Infinity` as a nameTag, so
    // `/summon zombie Infinity` passed the gate and the handler
    // then ignored the token and claimed a summon at the sender.
    // The summon subtree has no literals (entity/event/tag are
    // placeholders, coordinates are placeholdered by
    // `normalize_bedrock_args`), so keeping its original case
    // loses nothing and makes the gate's classification the
    // handler's.
    // Borrowed unless lower-casing actually changes the token:
    // the common all-lowercase line (and `/summon`, kept verbatim
    // above) allocates no per-token copy, and the placeholders
    // `normalize_bedrock_args` substitutes are borrowed statics.
    // The view itself lives on the stack for every gated shape
    // (the widest, `/clone`'s suffix forms, stays under the
    // bound); only an over-long message tail heap-allocates it,
    // as the `Vec` this replaces did for every command.
    fn gate_parse(name: &str, gate_args: &mut [Cow<'_, str>]) -> Option<&'static str> {
        normalize_bedrock_args(name, gate_args)?;
        // The target argument's position, for the placeholder.
        let target_at = match name {
            "kill" | "msg" | "spawnpoint" => Some(0),
            "gamemode" => Some(1),
            _ => None,
        };
        if let Some(index) = target_at
            && let Some(target) = gate_args.get_mut(index)
            && (name != "spawnpoint" || !starts_like_coord(target))
        {
            *target = Cow::Borrowed("@a");
        }
        // titleraw shares /title's subtree and handler.
        let tree_name = if name == "titleraw" { "title" } else { name };
        // One exact-size allocation for the re-joined line, instead
        // of `join`'s intermediate plus `format!`'s copy of it.
        let mut line = String::with_capacity(
            tree_name.len() + gate_args.iter().map(|a| a.len() + 1).sum::<usize>(),
        );
        line.push_str(tree_name);
        for arg in gate_args.iter() {
            line.push(' ');
            line.push_str(arg);
        }
        let (tree, reg) = bedrock_tree();
        let (_, id) = tree.parse(&line, reg).executable().ok()?;
        (id == tree_name).then_some(id)
    }
    fn gate_arg<'a>(lower: bool, a: &'a String) -> Cow<'a, str> {
        if lower && a.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(a.to_ascii_lowercase())
        } else {
            Cow::Borrowed(a.as_str())
        }
    }
    let lower = name != "summon";
    const STACK_ARGS: usize = 16;
    if args.len() <= STACK_ARGS {
        let mut gate_args: [Cow<'_, str>; STACK_ARGS] = std::array::from_fn(|_| Cow::Borrowed(""));
        for (slot, arg) in gate_args.iter_mut().zip(args) {
            *slot = gate_arg(lower, arg);
        }
        gate_parse(name, &mut gate_args[..args.len()])
    } else {
        let mut gate_args: Vec<Cow<'_, str>> =
            args.iter().map(|a| gate_arg(lower, a)).collect();
        gate_parse(name, &mut gate_args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{Arg, Coord, Registries};

    fn parse(input: &str) -> crate::ParseResults {
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        build_with(false).parse(input, &reg)
    }

    /// SpawnPointCommand/SetWorldSpawnCommand end in AngleArgument:
    /// a single (optionally `~`-relative) yaw. A Rotation node here
    /// rejected the vanilla form as incomplete and wrongly accepted a
    /// trailing pitch.
    #[test]
    fn spawn_angle_is_a_single_angle_not_a_rotation_pair() {
        for (input, id, angle) in [
            (
                "spawnpoint @s 1 2 3 90",
                "spawnpoint",
                Coord {
                    relative: false,
                    value: 90.0,
                },
            ),
            (
                "spawnpoint @s 1 2 3 ~-45",
                "spawnpoint",
                Coord {
                    relative: true,
                    value: -45.0,
                },
            ),
            (
                "setworldspawn 1 2 3 ~",
                "setworldspawn",
                Coord {
                    relative: true,
                    value: 0.0,
                },
            ),
        ] {
            let parse = parse(input);
            let (ctx, got) = parse.executable().expect(input);
            assert_eq!(got, id, "{input}");
            assert_eq!(ctx.get("angle"), Some(&Arg::Angle(angle)), "{input}");
            assert!(ctx.get("rotation").is_none(), "{input}");
        }
        // The old rotation pair is trailing garbage in vanilla.
        assert!(parse("spawnpoint @s 1 2 3 90 0").executable().is_err());
        assert!(parse("setworldspawn 1 2 3 90 0").executable().is_err());
    }

    /// AdvancementCommands' criterion is StringArgumentType.string(),
    /// not greedyString(): a quoted criterion may hold a space, but
    /// an unquoted second word is trailing junk. The Greedy node
    /// here swallowed `foo bar` as one criterion vanilla rejects
    /// (and serialized as the wrong Brigadier string type).
    #[test]
    fn advancement_criterion_is_a_single_string_not_greedy() {
        for (input, criterion) in [
            (
                "advancement grant @s only minecraft:story/root enter",
                "enter",
            ),
            (
                "advancement revoke @s only minecraft:story/root \"two words\"",
                "two words",
            ),
        ] {
            let parse = parse(input);
            let (ctx, id) = parse.executable().expect(input);
            assert_eq!(id, "advancement", "{input}");
            assert_eq!(
                ctx.get("criterion"),
                Some(&Arg::Str(criterion.to_string())),
                "{input}"
            );
        }
        assert!(
            parse("advancement grant @s only minecraft:story/root two words")
                .executable()
                .is_err()
        );
    }

    /// WeatherCommand duration and TitleCommand times are plain
    /// integer tick counts in vanilla, not TimeArguments: 0 is a
    /// valid weather duration and `5s`/`1s` spellings are not.
    #[test]
    fn weather_and_title_durations_are_integer_ticks_not_time() {
        for input in [
            "weather clear 0",
            "weather thunder 6000",
            "title @s times 10 70 20",
        ] {
            assert!(parse(input).executable().is_ok(), "{input}");
        }
        for input in [
            "weather clear 5s",
            "weather rain -1",
            "title @s times 1s 70 20",
            "title @s times 10 70 -1",
        ] {
            assert!(parse(input).executable().is_err(), "{input}");
        }
        // The Bedrock gate rides the same registration now (its
        // duplicate weather retarget is deleted).
        let gate = |args: &[&str]| {
            bedrock_command_id(
                "weather",
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(gate(&["clear", "0"]), Some("weather"));
        assert_eq!(gate(&["clear", "5s"]), None);
    }

    /// The Bedrock production gate: every gated command's advertised
    /// Bedrock form parses, trailing junk and wrong shapes do not.
    #[test]
    fn bedrock_gate_accepts_bedrock_forms_and_rejects_junk() {
        let gate = |name: &str, args: &[&str]| {
            bedrock_command_id(
                name,
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        for (name, args) in [
            ("seed", &[][..]),
            ("list", &[][..]),
            ("list", &["uuids"][..]),
            ("difficulty", &[][..]),
            ("difficulty", &["normal"][..]),
            ("difficulty", &["2"][..]),
            ("gamemode", &["creative"][..]),
            ("gamemode", &["1", "Alice"][..]),
            ("gamemode", &["c", "@a[hasitem={item=stone}]"][..]),
            ("defaultgamemode", &["survival"][..]),
            ("defaultgamemode", &["0"][..]),
            // Shares the advertised Bedrock GameMode enum with
            // /gamemode, short forms included.
            ("defaultgamemode", &["s"][..]),
            ("defaultgamemode", &["C"][..]),
            ("defaultgamemode", &["a"][..]),
            // Numeric ids resolve by integer value through the
            // handlers' `bedrock_gamemode` owner: signed/zero-
            // padded spellings are the same modes, not junk.
            ("gamemode", &["+1", "Alice"][..]),
            ("gamemode", &["01"][..]),
            ("gamemode", &["-0"][..]),
            ("gamemode", &["spectator"][..]),
            ("defaultgamemode", &["+2"][..]),
            ("defaultgamemode", &["02"][..]),
            ("weather", &["clear"][..]),
            ("weather", &["rain", "0"][..]),
            ("weather", &["THUNDER", "6000"][..]),
            ("kill", &[][..]),
            ("kill", &["@e[family=undead]"][..]),
            ("kill", &["@a[distance=junk]"][..]),
            ("say", &["hello", "world"][..]),
            ("me", &["waves"][..]),
            ("msg", &["Bob", "hi", "there"][..]),
            ("msg", &["@a[family=mob]", "hi"][..]),
            ("spawnpoint", &[][..]),
            ("spawnpoint", &["Alice"][..]),
            ("spawnpoint", &["1", "2", "3"][..]),
            ("spawnpoint", &["@s", "~", "~", "~"][..]),
            // Plain Bedrock names production keeps however long /
            // quoted / punctuated, past Java's entity-name rules.
            ("gamemode", &["creative", "AveryLongPlayerNameHere"][..]),
            ("kill", &["\"Alice Smith\""][..]),
            ("msg", &["Alice#1", "hi"][..]),
            ("spawnpoint", &["AveryLongPlayerNameHere", "1", "2", "3"][..]),
            // Bedrock float positions, bare position + angle.
            ("spawnpoint", &["Alice", "1.5", "64", "-2.5"][..]),
            ("spawnpoint", &["~0.5", "~", "~"][..]),
            ("spawnpoint", &["~", "~", "~", "90"][..]),
            ("spawnpoint", &["^", "^", "^2", "~-45"][..]),
            ("setworldspawn", &[][..]),
            ("setworldspawn", &["1", "2", "3"][..]),
            ("setworldspawn", &["1.5", "64", "-2.5"][..]),
            // Whitespace that is content: a quoted message, and a
            // target name holding a space.
            ("say", &["hi there"][..]),
            ("kill", &["Alice Smith"][..]),
            ("msg", &["Alice Smith", "hi there"][..]),
        ] {
            assert_eq!(gate(name, args), Some(name), "{name} {args:?}");
        }
        // The rebuilt Bedrock subtrees: every remaining handler
        // command's advertised form parses.
        for (name, args) in [
            ("help", &[][..]),
            ("help", &["2"][..]),
            ("help", &["/give"][..]),
            ("help", &["minecraft:give"][..]),
            ("version", &[][..]),
            ("version", &["someplugin"][..]),
            ("gamerule", &[][..]),
            ("gamerule", &["keepInventory"][..]),
            ("gamerule", &["keepInventory", "true"][..]),
            ("gamerule", &["minecraft:randomTickSpeed", "12"][..]),
            ("advancement", &["grant", "Alice"][..]),
            ("advancement", &["grant", "Alice", "everything"][..]),
            ("advancement", &["revoke", "Alice", "everything"][..]),
            ("advancement", &["test", "Alice", "minecraft:story/root"][..]),
            ("advancement", &["grant", "Alice", "story/root"][..]),
            ("give", &["Alice", "stone"][..]),
            ("give", &["@a[family=mob]", "minecraft:diamond", "64", "0", "{\"can_place_on\":{}}"][..]),
            ("clear", &[][..]),
            ("clear", &["Alice"][..]),
            ("clear", &["Alice", "stone", "-1", "-1"][..]),
            ("enchant", &["Alice", "sharpness"][..]),
            ("enchant", &["Alice", "minecraft:sharpness", "5"][..]),
            ("effect", &["Bob", "minecraft:speed"][..]),
            ("locate", &["minecraft:village"][..]),
            ("locate", &["structure", "minecraft:village"][..]),
            ("effect", &["Bob", "speed"][..]),
            ("effect", &["Bob", "speed", "-1", "255", "true"][..]),
            // hideParticles is read by the handler through
            // `bedrock_bool` (true/false in any case) and the
            // value is honoured, so a mixed-case spelling is a
            // live form, not one to reject or silently drop.
            ("effect", &["Bob", "speed", "10", "1", "TRUE"][..]),
            ("effect", &["give", "Bob", "speed", "10", "1", "True"][..]),
            ("effect", &["Bob", "clear"][..]),
            ("effect", &["Bob", "clear", "speed"][..]),
            ("effect", &["give", "Bob", "speed", "10"][..]),
            ("effect", &["clear", "Bob"][..]),
            ("time", &["set", "day"][..]),
            ("time", &["set", "9999999999"][..]),
            ("time", &["add", "-500"][..]),
            ("time", &["query"][..]),
            ("time", &["query", "daytime"][..]),
            ("xp", &["5"][..]),
            ("xp", &["-1L", "Bob"][..]),
            ("xp", &["add", "Bob", "9999999999", "points"][..]),
            ("xp", &["query", "Bob"][..]),
            ("locate", &["village"][..]),
            ("locate", &["village", "true"][..]),
            ("locate", &["structure", "village", "false"][..]),
            // useNewChunksOnly likewise goes through
            // `bedrock_bool` in the handler (any case, value
            // disclosed in its reply).
            ("locate", &["village", "TRUE"][..]),
            ("locate", &["structure", "village", "FALSE"][..]),
            ("locate", &["biome", "plains"][..]),
            ("locate", &["poi", "home"][..]),
            ("tellraw", &["Alice", "{\"rawtext\":[]}"][..]),
            ("title", &["Bob", "clear"][..]),
            ("title", &["Bob", "title", "Hello", "world"][..]),
            ("title", &["Bob", "times", "10", "70", "20"][..]),
            // Times are int tick counts (parity integer(0),
            // advertised Bedrock int): the i32 top and the
            // handler's `+` spelling pass, past-i32 does not
            // (below) instead of clamping silently in the packet.
            ("title", &["Bob", "times", "+10", "2147483647", "20"][..]),
            ("titleraw", &["Bob", "actionbar", "{\"rawtext\":[]}"][..]),
            ("summon", &["zombie"][..]),
            // The handler lower-cases the entity id, and
            // `bedrock_id` does the same, so case is not junk.
            ("summon", &["Zombie"][..]),
            ("summon", &["MINECRAFT:ZOMBIE"][..]),
            ("summon", &["minecraft:zombie", "~", "~", "~", "minecraft:spawn", "Bob"][..]),
            ("summon", &["zombie", "Bob"][..]),
            ("summon", &["zombie", "Bob Smith", "1", "64", "1"][..]),
            // Lowercase `infinity` is a nameTag, not a coordinate:
            // the handler's Java-double test is case-sensitive.
            ("summon", &["zombie", "infinity"][..]),
            ("summon", &["zombie", "nan", "1", "64", "1"][..]),
            ("setblock", &["1", "64", "1", "stone"][..]),
            ("setblock", &["~", "~", "~", "oak_log", "[\"pillar_axis\"=\"x\"]", "destroy"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "stone"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "dirt", "replace", "oak_log", "[\"pillar_axis\"=\"x\"]"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "stone", "hollow"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "normal", "oak_log"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "normal", "filtered", "oak_log", "[\"pillar_axis\"=\"y\"]"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "masked", "move"][..]),
            // Filtered block, then its [states], then the clone
            // mode (the third ordering clone_after_filter builds).
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "oak_log", "[\"pillar_axis\"=\"y\"]", "normal"][..]),
            // Block [states] before the replace filter tail.
            ("fill", &["0", "64", "0", "1", "64", "1", "dirt", "[\"x\"=1]", "replace", "oak_log", "[\"pillar_axis\"=\"x\"]"][..]),
            ("setblock", &["1", "64", "1", "oak_log", "[\"pillar_axis\"=\"x\"]"][..]),
            // Java clear-first form naming the effect to clear.
            ("effect", &["clear", "Bob", "speed"][..]),
            ("xp", &["add", "Bob", "5"][..]),
            ("tp", &["1", "64", "1"][..]),
            ("tp", &["Alice", "Bob"][..]),
            ("tp", &["Alice", "~", "~", "~", "90", "~-45"][..]),
            ("tp", &["@a[family=mob]", "^", "^", "^2"][..]),
            // Bedrock numeric spellings Brigadier cannot read
            // (`+5`, `1e2`, `~+2`) that the handlers convert
            // through bedrock_int/bedrock_coord/bedrock_angle.
            ("weather", &["clear", "+6000"][..]),
            ("give", &["Alice", "stone", "+64"][..]),
            // Data through the handler's bedrock_u32 owner: `+5`
            // and values past i32 pass, past u32 do not (below).
            ("give", &["Alice", "stone", "1", "+5"][..]),
            ("give", &["Alice", "stone", "1", "4294967295"][..]),
            ("clear", &["Alice", "stone", "-1", "+5"][..]),
            ("enchant", &["Alice", "sharpness", "+5"][..]),
            ("effect", &["Bob", "speed", "10", "+1", "true"][..]),
            ("spawnpoint", &["Alice", "+1", "6.4e1", "~+2"][..]),
            ("spawnpoint", &["1", "+64", "1", "+90"][..]),
            ("setworldspawn", &["+1", "64", "1e2", "1e1"][..]),
            ("summon", &["zombie", "+1", "64", "1"][..]),
            ("summon", &["zombie", "Bob", "+1", "64", "1"][..]),
            ("setblock", &["0x1p6", "+64", "1", "stone"][..]),
            ("fill", &["+0", "64", "0", "1", "6.4e1", "1", "stone"][..]),
            ("clone", &["0", "64", "0", "+1", "64", "1", "5", "64", "5"][..]),
            ("tp", &["1", "+64", "1"][..]),
            ("tp", &["Alice", "+1", "64", "1", "+90", "1e1"][..]),
            ("tp", &["Alice", "^+1", "^", "^2"][..]),
        ] {
            assert_eq!(gate(name, args), Some(if name == "titleraw" { "title" } else { name }), "{name} {args:?}");
        }
        for (name, args) in [
            ("help", &["give", "extra"][..]),
            ("version", &["a", "b"][..]),
            ("gamerule", &["keepInventory", "true", "extra"][..]),
            ("advancement", &["bogus", "Alice"][..]),
            ("advancement", &["grant"][..]),
            // A junk/quoted advancement id is not placeholdered
            // into a stored literal grant.
            ("advancement", &["grant", "Alice", "bogus!!!"][..]),
            ("advancement", &["grant", "Alice", "foo bar"][..]),
            ("advancement", &["grant", "Alice", "\"minecraft:story/root\""][..]),
            // `everything` is compared verbatim by the handler:
            // a mixed-case spelling is not the keyword and must
            // not be stored as a literal advancement.
            ("advancement", &["grant", "Alice", "Everything"][..]),
            ("advancement", &["revoke", "Alice", "EVERYTHING"][..]),
            ("advancement", &["test", "Alice", "Everything"][..]),
            // An uppercase id is not a vanilla resource location
            // and, stored verbatim, could never match the
            // canonical lowercase id on a later test/revoke; the
            // gate's lower-casing must not hide it from the
            // `bedrock_id` check in `normalize_bedrock_args`.
            ("advancement", &["grant", "Alice", "Minecraft:story/root"][..]),
            ("advancement", &["test", "Alice", "STORY/ROOT"][..]),
            ("give", &["Alice"][..]),
            ("give", &["Alice", "stone", "0"][..]),
            ("give", &["Alice", "stone", "1", "-1"][..]),
            ("give", &["Alice", "stone", "1", "4294967296"][..]),
            ("give", &["Alice", "stone", "1", "0", "{}", "extra"][..]),
            ("clear", &["Alice", "stone", "-2"][..]),
            ("clear", &["Alice", "stone", "0", "-2"][..]),
            ("enchant", &["Alice", "sharpness", "0"][..]),
            // A foreign or repeated namespace on an effect,
            // enchantment or locate name is not the vanilla id
            // of that short name: the handlers resolve by
            // `rsplit(':')`, so placeholdering it here would let
            // them strip `foo:` and claim the vanilla
            // effect/enchantment/structure.
            ("effect", &["Bob", "foo:speed"][..]),
            ("effect", &["Bob", "minecraft:foo:speed"][..]),
            ("effect", &["Bob", "clear", "foo:speed"][..]),
            ("effect", &["clear", "Bob", "foo:speed"][..]),
            ("enchant", &["Alice", "foo:sharpness"][..]),
            ("locate", &["foo:village"][..]),
            ("locate", &["structure", "foo:village"][..]),
            ("locate", &["biome", "foo:plains"][..]),
            ("effect", &["Bob"][..]),
            ("effect", &["Bob", "speed", "-2"][..]),
            ("effect", &["Bob", "speed", "10", "256"][..]),
            ("effect", &["Bob", "speed", "10", "1", "maybe"][..]),
            ("effect", &["Bob", "clear", "speed", "extra"][..]),
            ("time", &["set"][..]),
            ("time", &["set", "day", "extra"][..]),
            ("time", &["query", "bogus"][..]),
            ("time", &["pause"][..]),
            ("xp", &[][..]),
            ("xp", &["bogus", "Bob"][..]),
            ("xp", &["set", "Bob", "-1"][..]),
            ("xp", &["query", "Bob", "extra"][..]),
            ("locate", &[][..]),
            ("locate", &["structure"][..]),
            ("locate", &["village", "bogus"][..]),
            ("locate", &["biome", "plains", "true"][..]),
            ("tellraw", &["Alice"][..]),
            ("title", &["Bob", "clear", "extra"][..]),
            ("title", &["Bob", "times", "1", "2"][..]),
            ("title", &["Bob", "times", "-1", "2", "3"][..]),
            ("title", &["Bob", "times", "9999999999", "70", "20"][..]),
            ("title", &["Bob", "times", "10", "2147483648", "20"][..]),
            ("titleraw", &["Bob", "times", "10", "70", "9999999999"][..]),
            ("title", &["Bob", "bogus", "text"][..]),
            ("summon", &[][..]),
            // A foreign or repeated namespace is not the
            // vanilla entity of that short name: the handler
            // refuses `foo:` itself, but its `rsplit(':')`
            // short-name check claimed `minecraft:foo:zombie`
            // as a zombie summon.
            ("summon", &["foo:zombie"][..]),
            ("summon", &["minecraft:foo:zombie"][..]),
            ("summon", &["zombie", "1", "64"][..]),
            // A lone coordinate is a position start to the
            // handler, not a nameTag: it must not parse as the
            // nameTag form and summon at the sender.
            ("summon", &["zombie", "1"][..]),
            ("summon", &["zombie", "~"][..]),
            ("summon", &["zombie", "-5"][..]),
            ("summon", &["zombie", "1.5"][..]),
            // `Infinity`/`NaN` are coordinate spellings to the
            // handler, never a nameTag: the gate must not
            // lower-case them into one and let the handler ignore
            // the token while claiming a summon.
            ("summon", &["zombie", "Infinity"][..]),
            ("summon", &["zombie", "NaN", "64", "1"][..]),
            ("summon", &["zombie", "+Infinity", "64", "1"][..]),
            ("summon", &["zombie", "-NaN"][..]),
            ("summon", &["zombie", "~", "~", "~", "event", "tag", "extra"][..]),
            ("setblock", &["1", "64", "1"][..]),
            ("setblock", &["1", "64", "1", "stone", "strict"][..]),
            ("setblock", &["1", "64", "1", "stone", "bogusmode"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "stone", "strict"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "stone", "keep", "dirt"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "dirt", "replace", "oak_log", "bogus"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "bogusmode"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "normal"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "normal", "filtered", "move", "oak_log"][..]),
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "replace", "masked"][..]),
            // A second clone mode after filtered [states] is not
            // swallowed by the states placeholder.
            ("clone", &["0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "oak_log", "[\"pillar_axis\"=\"y\"]", "normal", "move"][..]),
            ("fill", &["0", "64", "0", "1", "64", "1", "stone", "[\"x\"=1]", "bogusmode"][..]),
            ("effect", &["clear", "Bob", "speed", "extra"][..]),
            ("tp", &[][..]),
            ("tp", &["Alice"][..]),
            ("tp", &["Alice", "1", "64", "bogus"][..]),
            ("tp", &["Alice", "1", "64", "1", "bogus"][..]),
            ("tp", &["Alice", "1", "64", "1", "0", "0", "extra"][..]),
            // The numeric-spelling placeholders keep the
            // handlers' ranges/finiteness and coordinate class.
            ("weather", &["clear", "+-1"][..]),
            ("give", &["Alice", "stone", "+0"][..]),
            ("clear", &["Alice", "stone", "-1", "+-2"][..]),
            ("enchant", &["Alice", "sharpness", "+0"][..]),
            ("effect", &["Bob", "speed", "10", "+256"][..]),
            ("setblock", &["1e999", "64", "1", "stone"][..]),
            ("setblock", &["^", "~", "^", "stone"][..]),
            ("spawnpoint", &["Alice", "1", "64", "1", "1e999"][..]),
            ("tp", &["Alice", "Infinity", "64", "1"][..]),
        ] {
            assert_eq!(gate(name, args), None, "{name} {args:?}");
        }
        // A Bedrock message is raw text: no Java 256-unit cap.
        let long = "x".repeat(300);
        assert_eq!(gate("say", &[long.as_str()]), Some("say"));
        for (name, args) in [
            ("seed", &["junk"][..]),
            ("list", &["junk"][..]),
            ("difficulty", &["bogus"][..]),
            ("difficulty", &["easy", "extra"][..]),
            ("gamemode", &[][..]),
            ("gamemode", &["bogus"][..]),
            ("gamemode", &["creative", "Alice", "extra"][..]),
            ("defaultgamemode", &["sp"][..]),
            // Spectator has no Bedrock numeric token: its Java
            // id `3` (any integer spelling) is refused by the
            // handlers' owner, so the gate refuses it too
            // instead of passing it to an invalid-mode error.
            ("gamemode", &["3"][..]),
            ("gamemode", &["+3", "Alice"][..]),
            ("defaultgamemode", &["3"][..]),
            ("defaultgamemode", &["03"][..]),
            ("weather", &[][..]),
            ("weather", &["storm"][..]),
            ("weather", &["clear", "-1"][..]),
            ("weather", &["clear", "5s"][..]),
            ("kill", &["Alice", "Bob"][..]),
            ("say", &[][..]),
            ("me", &[][..]),
            ("msg", &["Bob"][..]),
            ("spawnpoint", &["1", "2"][..]),
            // A lone bare coordinate is a position start to the
            // handler, not a target name.
            ("spawnpoint", &["1"][..]),
            ("spawnpoint", &["-5"][..]),
            ("spawnpoint", &[".5"][..]),
            ("spawnpoint", &["Alice", "Infinity", "64", "0"][..]),
            ("spawnpoint", &["~", "~", "~", "bogus"][..]),
            ("setworldspawn", &["1", "2"][..]),
            ("setworldspawn", &["NaN", "64", "0"][..]),
            // A quoted arg must not smuggle extra tokens past the
            // re-joined gate line, nor stand in as an empty
            // message/target.
            ("weather", &["clear 5"][..]),
            ("difficulty", &["easy extra"][..]),
            ("spawnpoint", &["1 2 3"][..]),
            ("setworldspawn", &["1 2 3"][..]),
            ("seed", &[""][..]),
            ("say", &[""][..]),
            ("me", &[""][..]),
            ("msg", &["Bob", ""][..]),
            ("kill", &[""][..]),
            ("gamemode", &["creative", ""][..]),
            // Not gated here: no Bedrock handler.
            ("raid", &["stop"][..]),
        ] {
            assert_eq!(gate(name, args), None, "{name} {args:?}");
        }
    }

    /// Regression for the allocation-free literal checks
    /// (`arg_is` in `content_position`/`normalize_bedrock_args`,
    /// replacing a lower-cased copy of every token): Bedrock
    /// literals stay case-insensitive in every branch that used
    /// to lower-case, junk/duplicate modes still reject, and
    /// whitespace that is content under an upper-case mode word
    /// is still content, not smuggled tokens.
    #[test]
    fn bedrock_gate_mixed_case_literals_still_parse() {
        let gate = |name: &str, args: &[&str]| {
            bedrock_command_id(
                name,
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        for (name, args) in [
            ("effect", &["GIVE", "Bob", "speed", "10"][..]),
            ("effect", &["Bob", "CLEAR", "speed"][..]),
            ("effect", &["CLEAR", "Bob", "speed"][..]),
            ("time", &["SET", "day"][..]),
            ("time", &["SET", "100"][..]),
            ("time", &["ADD", "-5"][..]),
            ("xp", &["ADD", "Bob", "5", "POINTS"][..]),
            ("xp", &["SET", "Bob", "5"][..]),
            ("xp", &["QUERY", "Bob"][..]),
            ("locate", &["STRUCTURE", "village", "TRUE"][..]),
            ("locate", &["BIOME", "plains"][..]),
            ("locate", &["village", "FALSE"][..]),
            ("title", &["Bob", "TIMES", "10", "70", "20"][..]),
            ("title", &["Bob", "TITLE", "Hello world"][..]),
            ("setblock", &["1", "64", "1", "stone", "DESTROY"][..]),
            (
                "setblock",
                &["1", "64", "1", "oak_log", "[\"x\"=1]", "REPLACE"][..],
            ),
            (
                "fill",
                &["0", "64", "0", "1", "64", "1", "dirt", "REPLACE", "oak_log"][..],
            ),
            (
                "fill",
                &["0", "64", "0", "1", "64", "1", "stone", "HOLLOW"][..],
            ),
            (
                "clone",
                &[
                    "0", "64", "0", "1", "64", "1", "5", "64", "5", "FILTERED", "MOVE",
                    "oak_log",
                ][..],
            ),
            (
                "clone",
                &[
                    "0", "64", "0", "1", "64", "1", "5", "64", "5", "MASKED", "MOVE",
                ][..],
            ),
            (
                "clone",
                &[
                    "0",
                    "64",
                    "0",
                    "1",
                    "64",
                    "1",
                    "5",
                    "64",
                    "5",
                    "NORMAL",
                    "FILTERED",
                    "oak_log",
                    "[\"x\"=1]",
                ][..],
            ),
        ] {
            assert_eq!(gate(name, args), Some(name), "{name} {args:?}");
        }
        for (name, args) in [
            ("xp", &["SET", "Bob", "-1"][..]),
            ("time", &["SET", "bogus"][..]),
            ("xp", &["ADD", "Bob", "bogus"][..]),
            ("setblock", &["1", "64", "1", "stone", "BOGUS"][..]),
            (
                "fill",
                &["0", "64", "0", "1", "64", "1", "stone", "BOGUS"][..],
            ),
            (
                "clone",
                &["0", "64", "0", "1", "64", "1", "5", "64", "5", "BOGUS"][..],
            ),
            (
                "clone",
                &[
                    "0", "64", "0", "1", "64", "1", "5", "64", "5", "REPLACE", "MASKED",
                ][..],
            ),
            (
                "clone",
                &[
                    "0", "64", "0", "1", "64", "1", "5", "64", "5", "MOVE", "MOVE",
                ][..],
            ),
            // Whitespace under a non-content mode stays smuggling.
            ("title", &["Bob", "TIMES", "10 70", "20"][..]),
        ] {
            assert_eq!(gate(name, args), None, "{name} {args:?}");
        }
    }

    /// Regression for the borrowed gate view: an all-lowercase
    /// line and `/summon` borrow the caller's tokens, only a
    /// token lower-casing changes allocates, and placeholders are
    /// borrowed statics — the case rules each branch must keep
    /// are the ones the allocating copy kept.
    #[test]
    fn bedrock_gate_borrowed_view_keeps_case_rules() {
        let gate = |name: &str, args: &[&str]| {
            bedrock_command_id(
                name,
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        for (name, args) in [
            ("weather", &["clear", "5"][..]),
            ("weather", &["CLEAR", "5"][..]),
            ("gamemode", &["CREATIVE", "Alice"][..]),
            ("say", &["Hello", "World"][..]),
            ("title", &["Bob", "TITLE", "Hello", "World"][..]),
            ("summon", &["Zombie"][..]),
            ("summon", &["zombie", "Bob"][..]),
        ] {
            assert_eq!(gate(name, args), Some(name), "{name} {args:?}");
        }
        // `/summon` stays verbatim: `Infinity` is a coordinate
        // spelling to the handler, never a borrowed nameTag.
        assert_eq!(gate("summon", &["zombie", "Infinity"]), None);
        assert_eq!(gate("weather", &["CLEAR", "bogus"]), None);
    }

    /// Regression for the stack gate view and byte-wise token
    /// scans: lines at and past the stack bound parse the same,
    /// Unicode whitespace is still whitespace (content only where
    /// it is content, vertical tab included), and a multi-byte
    /// first character is a target, not a bare position.
    #[test]
    fn bedrock_gate_stack_view_and_byte_scans_keep_semantics() {
        let words = |n: usize| vec!["word".to_string(); n];
        assert_eq!(bedrock_command_id("say", &words(16)), Some("say"));
        assert_eq!(bedrock_command_id("say", &words(17)), Some("say"));
        let gate = |name: &str, args: &[&str]| {
            bedrock_command_id(
                name,
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        // NBSP and vertical tab smuggle nothing past the gate...
        assert_eq!(gate("weather", &["clear\u{a0}5"]), None);
        assert_eq!(gate("weather", &["clear\u{b}5"]), None);
        // ...but stay content where whitespace is the content.
        assert_eq!(
            gate("title", &["Bob", "title", "Hello\u{a0}world"]),
            Some("title")
        );
        assert_eq!(gate("spawnpoint", &["Élodie"]), Some("spawnpoint"));
        assert_eq!(gate("spawnpoint", &[".5", "64", "-1"]), Some("spawnpoint"));
        assert_eq!(gate("tp", &["~", "64", "^2"]), Some("tp"));
    }

    /// Regression for bounding the `filtered` search in
    /// `clone_content_position` to suffix slots 9-10: whitespace
    /// in the filter block/`[states]` stays content in every
    /// accepted ordering, while a `filtered` after both a mask
    /// and a clone mode (already rejected by the suffix scan)
    /// and a long junk suffix starting with a whitespace token
    /// still reject.
    #[test]
    fn bedrock_gate_clone_filtered_content_stays_bounded() {
        let gate = |args: &[&str]| {
            bedrock_command_id(
                "clone",
                &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            )
        };
        for args in [
            &[
                "0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "oak log",
                "[\"x\" = 1]",
            ][..],
            &[
                "0", "64", "0", "1", "64", "1", "5", "64", "5", "filtered", "move",
                "oak_log", "[\"x\" = 1]",
            ][..],
            &[
                "0", "64", "0", "1", "64", "1", "5", "64", "5", "move", "filtered",
                "oak_log", "[\"x\" = 1]",
            ][..],
        ] {
            assert_eq!(gate(args), Some("clone"), "{args:?}");
        }
        assert_eq!(
            gate(&[
                "0", "64", "0", "1", "64", "1", "5", "64", "5", "replace", "move",
                "filtered", "oak log",
            ]),
            None
        );
        let mut long: Vec<String> = ["0", "64", "0", "1", "64", "1", "5", "64", "5", "a b"]
            .iter()
            .map(|a| a.to_string())
            .collect();
        long.extend((0..64).map(|_| "junk".to_string()));
        assert_eq!(bedrock_command_id("clone", &long), None);
    }

    /// Regression for pairing the gate registries with the
    /// cached Bedrock tree: one shared owner-level, empty
    /// `Registries` serves every gated command instead of a
    /// fresh default built per call, and the gate's accept /
    /// reject decisions are unchanged.
    #[test]
    fn bedrock_gate_registries_are_shared_not_rebuilt() {
        let (tree, reg) = bedrock_tree();
        assert_eq!(reg.permission, 4);
        assert!(std::ptr::eq(tree, &bedrock_tree().0));
        assert!(std::ptr::eq(reg, &bedrock_tree().1));
        assert_eq!(
            bedrock_command_id("weather", &["clear".to_string()]),
            Some("weather")
        );
        assert_eq!(bedrock_command_id("weather", &["storm".to_string()]), None);
    }

    /// Regression for moving (not cloning) nodes in
    /// `compact_unreachable`: a dedicated tree has no
    /// integrated-only `publish`/`unpublish` node anywhere in
    /// its table, every child/redirect index still lands inside
    /// the compacted table, and the commands whose permission
    /// the selection raises are still registered.
    #[test]
    fn dedicated_tree_compaction_drops_integrated_only_nodes() {
        let d = build_for(false, true);
        assert!(
            d.nodes
                .iter()
                .all(|n| !matches!(n.name(), "publish" | "unpublish"))
        );
        for node in &d.nodes {
            for &child in &node.children {
                assert!(child < d.nodes.len());
            }
            if let Some(target) = node.redirect {
                assert!(target < d.nodes.len());
            }
        }
        assert!(d.find("seed").is_some());
        assert!(d.find("version").is_some());
    }
}
