//! The command tree a server sends (ClientboundCommandsPacket) as a
//! dispatcher the chat parses, colours and completes with
//! (ClientPacketListener.handleCommands).
//!
//! The packet holds each argument's parser and its network properties. A
//! node the client's own vanilla tree has at the same path takes that node's
//! argument type and suggestion provider (the parsers' suggestion lists and
//! the custom providers are the same code on both sides); any other node
//! (another server's or a mod's) gets the type its parser and properties
//! describe.
//!
//! Bedrock status: live through [`merge_advertised_commands`], the
//! AvailableCommands harmonization of this module's same-named-child merge
//! (Brigadier `addChild`): `src/commands.rs::available_commands_def_with`
//! routes every advertised built-in + plugin command table through it, and
//! its output is the command list encoded into the AvailableCommands packet
//! sent on join and on plugin reload. The Java packet-tree half
//! (`from_packet`/`argument_type`) has no Bedrock wire counterpart —
//! Bedrock advertises flat overloads, not a node tree — so it is
//! compile-enforced out of the production build (`#[cfg(test)]` on it
//! and its helpers): the copied reference the merge policy harmonizes
//! from, exercised only by this module's tests, never a live path and
//! no longer a public surface with no production caller.
#[cfg(test)]
use super::{ArgType, Dispatcher, Node, NodeKind, Suggests};
#[cfg(test)]
use horizon_protocol::packets::play::{ARGUMENT_TYPES, ArgumentProperties, Commands};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
#[cfg(test)]
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
};

/// The command id of every executable node of a server's tree: the chat
/// sends the command, the server runs it.
#[cfg(test)]
const SERVER_COMMAND: &str = "server";

/// The dispatcher for a server's tree. `local` is the client's own tree
/// (vanilla's), whose matching nodes lend their types and providers.
#[cfg(test)]
fn from_packet(packet: &Commands, local: &Dispatcher) -> Dispatcher {
    let count = packet.nodes.len();
    if count == 0 {
        // Decoding refuses an empty tree; one built otherwise has no commands.
        return Dispatcher::new();
    }
    let root = usize::try_from(packet.root)
        .ok()
        .filter(|&r| r < count)
        .unwrap_or(0);
    // The packet's root becomes node 0, the others follow in packet order.
    let index = |i: usize| -> usize {
        if i == root {
            0
        } else if i < root {
            i + 1
        } else {
            i
        }
    };
    let valid = |c: &i32| usize::try_from(*c).ok().filter(|&c| c < count);
    // The local node at the same path, found breadth first from the roots
    // along children and redirect edges. A subtree reached only through a
    // redirect (an alias whose target the server did not also list under
    // the root, `tell` -> `msg`) is still the vanilla subtree, so the
    // redirect target matches the local node's redirect target; a flattened
    // alias (packet children where the local node redirects) continues at
    // the local target's children, as parsing does. Redirect cycles and
    // self-redirects terminate through the same seen/upgrade bound as
    // shared children.
    fn visit(
        c: usize,
        candidate: Option<usize>,
        matched: &mut [Option<usize>],
        seen: &mut HashSet<usize>,
        queue: &mut VecDeque<usize>,
    ) {
        // A node shared by several parents (merged subtrees, an alias and
        // its target both listed) may first be reached down a path the
        // local tree lacks; a later parent on a vanilla path still lends
        // its type and provider, so upgrade a `None` match and re-walk its
        // edges. The first `Some` wins, a match is never downgraded, and
        // each node is queued at most twice.
        let first = seen.insert(c);
        if !first && !(matched[c].is_none() && candidate.is_some()) {
            return;
        }
        if first || candidate.is_some() {
            matched[c] = candidate;
        }
        queue.push_back(c);
    }
    // Whether a packet node can be the same node as a local one.
    let same_node = |node: &horizon_protocol::packets::play::CommandNode, ln: &Node| {
        ln.name() == node.name
            && matches!(
                (&ln.kind, node.kind),
                (NodeKind::Root, 0)
                    | (NodeKind::Literal(_), 1)
                    | (NodeKind::Argument { .. }, 2)
            )
    };
    // The local node whose children continue a matched node: parsing
    // follows a redirect instead of the node's own children.
    let continuation = |mut l: usize| {
        let mut walked = HashSet::from([l]);
        while let Some(t) = local.nodes[l].redirect.filter(|t| *t < local.nodes.len()) {
            if !walked.insert(t) {
                break;
            }
            l = t;
        }
        l
    };
    let mut matched: Vec<Option<usize>> = vec![None; count];
    // A hand-built local tree may lack even its root; then nothing
    // matches and every node takes its packet-described type.
    matched[root] = (!local.nodes.is_empty()).then_some(0);
    let mut queue = VecDeque::from([root]);
    let mut seen = HashSet::from([root]);
    while let Some(n) = queue.pop_front() {
        for c in packet.nodes[n].children.iter().filter_map(valid) {
            let node = &packet.nodes[c];
            let candidate = matched[n].and_then(|l| {
                local.nodes[continuation(l)]
                    .children
                    .iter()
                    .copied()
                    // A hand-built local tree may list a child index
                    // past its end; it matches nothing, not a panic.
                    .find(|&lc| local.nodes.get(lc).is_some_and(|ln| same_node(node, ln)))
            });
            visit(c, candidate, &mut matched, &mut seen, &mut queue);
        }
        if let Some(t) = packet.nodes[n].redirect.as_ref().and_then(valid) {
            let node = &packet.nodes[t];
            let candidate = matched[n].and_then(|l| match local.nodes[l].redirect {
                // The alias's target is the local alias's target, when it
                // is recognisably the same node; a differently named
                // subtree behind a vanilla alias borrows nothing.
                Some(lt) if lt < local.nodes.len() && same_node(node, &local.nodes[lt]) => {
                    Some(lt)
                }
                Some(_) => None,
                // No local redirect: a root-kind or same-named target is
                // this node continued in redirect form, so its children
                // continue the local node's children. Any other target is
                // a subtree the local path does not describe.
                None if node.kind == 0 || same_node(node, &local.nodes[l]) => Some(l),
                None => None,
            });
            visit(t, candidate, &mut matched, &mut seen, &mut queue);
        }
    }
    let mut nodes = vec![None; count];
    for (i, node) in packet.nodes.iter().enumerate() {
        let local_node = matched[i].map(|l| &local.nodes[l]);
        let kind = match node.kind {
            1 => NodeKind::Literal(node.name.clone()),
            2 => {
                let ty = match local_node.map(|l| &l.kind) {
                    Some(NodeKind::Argument { ty, .. }) => ty.clone(),
                    _ => node
                        .parser
                        .as_ref()
                        .map_or(ArgType::Word, |(id, props)| argument_type(*id, props)),
                };
                let ty = match ty {
                    ArgType::ResourceOrId("minecraft:loot_table") => ArgType::ServerLootTable,
                    _ => ty,
                };
                NodeKind::Argument {
                    name: node.name.clone(),
                    ty,
                }
            }
            _ => NodeKind::Root,
        };
        // The server's providers, as the client knows them
        // (ArgumentNodeStub.build): its own custom ones arrive as `ask_server`.
        // An explicit provider id is the node's provider, full stop: one this
        // client cannot run (`minecraft:all_recipes` and
        // `minecraft:available_sounds` have no `Suggests` variant here, and a
        // mod's id is unknown) must not fall through to the matched local
        // node's provider or the argument type's own list — those suggest a
        // different node's candidates (a `summon <entity>` the server gave
        // `all_recipes` offered summonable entities). `Nothing` is the
        // honest demotion until those providers exist here.
        let suggests = match node.suggestions.as_deref() {
            Some(id) => Some(provider(id).unwrap_or(Suggests::Nothing)),
            // No provider sent: a matched local node lends its provider too
            // (see module doc): local-only providers never arrive by id, so
            // without this the node fell back to the argument type's own
            // suggestions.
            None => local_node
                .and_then(|l| l.suggests.clone())
                .or_else(|| {
                    // ClientSuggestionProvider.suggestRegistryElements: reloadable loot tables
                    // are not in the client's registry access, so request the server's IDs.
                    matches!(
                        &kind,
                        NodeKind::Argument {
                            ty: ArgType::ServerLootTable,
                            ..
                        }
                    )
                    .then_some(Suggests::AskServer)
                }),
        };
        // Brigadier keys children by name, so a repeated child index is the
        // same node twice: keep the first, or usage lines and suggestions
        // repeat it and every parse burns budget re-trying it. Distinct
        // same-named children merge below, as `addChild` merges them.
        let mut child_seen = HashSet::new();
        let children: Vec<usize> = node
            .children
            .iter()
            .filter_map(valid)
            .map(index)
            .filter(|c| child_seen.insert(*c))
            .collect();
        nodes[index(i)] = Some(Node {
            kind: if i == root { NodeKind::Root } else { kind },
            children,
            command: node.executable.then_some(SERVER_COMMAND),
            redirect: node.redirect.as_ref().and_then(valid).map(index),
            // The server sent only what the player may use.
            permission: 0,
            execution_permission: 0,
            suggests,
            restricted: node.restricted,
        });
    }
    let mut d = Dispatcher::new();
    d.nodes = nodes.into_iter().flatten().collect();
    merge_same_named_children(&mut d.nodes);
    d
}

/// Brigadier's `CommandNode.addChild`: children are keyed by name alone
/// (a literal and an argument of one name collide too), so a second
/// same-named child is not added — its command, if any, replaces the
/// first node's, and its children merge into the first node's, same-named
/// grandchildren merging in turn. The first node keeps its kind, redirect,
/// provider and restricted flag, as the existing object does there.
/// Without this a server (or mod) tree listing one command in two entries
/// — `warp` with one subcommand each, say — kept both: usage and
/// suggestions repeated the name, every parse re-tried both branches, and
/// `find` saw only the first entry's subtree.
///
/// The packet graph is not a tree (shared subtrees, redirect aliases, and
/// hand-built trees may even cycle through children), so merging is a
/// worklist over parents and each (kept, duplicate) pair merges once: a
/// pair reached again has already contributed its command and children.
/// The duplicate node itself is left intact — another parent or a redirect
/// may still reach it, as the merged-away object still exists in Brigadier.
#[cfg(test)]
fn merge_same_named_children(nodes: &mut [Node]) {
    let mut merged: HashSet<(usize, usize)> = HashSet::new();
    let mut parents: Vec<usize> = (0..nodes.len()).collect();
    while let Some(parent) = parents.pop() {
        let children = std::mem::take(&mut nodes[parent].children);
        let mut first_by_name: HashMap<&str, usize> = HashMap::new();
        let mut kept: Vec<usize> = Vec::with_capacity(children.len());
        let mut duplicates: Vec<(usize, usize)> = Vec::new();
        for child in children {
            match first_by_name.get(nodes[child].name()) {
                Some(&first) => duplicates.push((first, child)),
                None => {
                    first_by_name.insert(nodes[child].name(), child);
                    kept.push(child);
                }
            }
        }
        drop(first_by_name);
        nodes[parent].children = kept;
        for (first, duplicate) in duplicates {
            if first == duplicate || !merged.insert((first, duplicate)) {
                continue;
            }
            if nodes[duplicate].command.is_some() {
                nodes[first].command = nodes[duplicate].command;
            }
            let grandchildren = nodes[duplicate].children.clone();
            if !grandchildren.is_empty() {
                nodes[first].children.extend(grandchildren);
                // The appended grandchildren may collide with the first
                // node's own children by name; merge those in turn.
                parents.push(first);
            }
        }
    }
}

/// One command as the Bedrock server would advertise it in
/// AvailableCommands: the fields the merge policy below decides on. The
/// caller keeps the rest of its definition (description, overloads) and
/// applies the returned plan to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvertisedCommand {
    pub name: String,
    pub permission: u8,
    pub aliases: Vec<String>,
}

/// One kept entry of [`merge_advertised_commands`]: which input definition
/// survives (`index` counts through `base` then `extra`), under what
/// normalised name, permission and aliases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvertisedMerge {
    pub index: usize,
    pub name: String,
    pub permission: u8,
    pub aliases: Vec<String>,
}

/// FxHash (rustc-hash's algorithm) for the merge's internal maps and
/// sets. Their keys are the server's own command names and aliases
/// (built-ins and registered plugin defs), never attacker-controlled
/// network input, so SipHash's hash-flooding resistance buys nothing
/// here — while its per-key cost is paid several times per name and
/// alias on every join/reload this merge runs for. A rotate, xor and
/// multiply per word hashes those short keys far more cheaply.
#[derive(Default)]
struct FxHasher {
    hash: u64,
}

impl FxHasher {
    fn add(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.hash
    }

    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            self.add(u64::from_le_bytes(
                bytes[..8].try_into().expect("eight bytes"),
            ));
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            self.add(u64::from(u32::from_le_bytes(
                bytes[..4].try_into().expect("four bytes"),
            )));
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            self.add(u64::from(u16::from_le_bytes(
                bytes[..2].try_into().expect("two bytes"),
            )));
            bytes = &bytes[2..];
        }
        if let Some(&byte) = bytes.first() {
            self.add(u64::from(byte));
        }
    }
}

type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;
type FxSet<T> = HashSet<T, BuildHasherDefault<FxHasher>>;

/// The Bedrock AvailableCommands form of this module's same-named merge
/// (`merge_same_named_children`, Brigadier's `addChild` keying children
/// by name): merge the built-in (`base`) and plugin (`extra`) command
/// tables into the single advertised table. Duplicate names
/// (case-insensitive) are dropped — a plugin command never shadows a
/// built-in (it stays reachable as `/<pluginid>:<command>`), and among
/// extras the first wins, matching dispatch order. Dispatch
/// (`find_command`) takes the first extra matching by name *or alias*,
/// so an extra whose name an earlier extra already carries as an alias
/// is likewise shadowed — typing that head runs the earlier def, not
/// this one — and is dropped the same way, its own aliases reserved
/// below; the earlier carrier then advertises the head as its alias.
/// The one exception is
/// `/plugins`: the extra def is the plugin manager's own management
/// command, which the server intercepts before the built-in handler, so
/// it replaces the built-in entry in place instead of being dropped
/// (previously both were sent and the wire encoder's first-wins dedup
/// kept the stale permission-0, no-argument built-in, hiding the
/// op-gated management overloads), never downgrading the built-in's
/// permission gate.
///
/// Extra defs encode their permission node's default in `permission`
/// (everyone/unrestricted -> 0, op/nobody -> 1), so the merge preserves
/// that level, only clamping to the Bedrock range 0..=4: everyone-level
/// plugin commands autocomplete for non-operators, while op/nobody
/// commands stay at permission >= 1 and hidden from them. The
/// server-side node check remains authoritative for execution (e.g. a
/// non-operator granted an op-default node can run the command even
/// though it is not advertised to them).
///
/// Names/aliases are normalised (trimmed, leading `/` stripped,
/// ASCII-lowercased — the client crashes on uppercase command names), empty
/// or non-canonical names are dropped (whitespace, `/`, `:` or other
/// characters dispatch can never reach as one head word — advertising
/// them sends the client a name it cannot send back; the built-in `?`
/// help alias stays canonical, but an extra def carrying `?` as name
/// or alias — registration rejects both, yet dispatch would still
/// resolve the head to it first — reserves it, so help does not
/// advertise a head that runs the plugin), and aliases colliding
/// with any kept command name or an earlier alias are dropped. A dropped def's aliases stay
/// reserved (unadvertised): dispatch still resolves them to that def
/// (a shadowed plugin `/give` alias `g` runs the plugin command), so a
/// later kept command must not advertise the same alias and send the
/// client to a different command than the one it picked. The
/// exemption is an alias a kept entry also carries *and* dispatch
/// reaches that kept entry first: plugin dispatch (`find_command`)
/// runs before the built-in handler and takes the first extra whose
/// name or alias matches, so a dropped extra's alias is never exempt
/// against a kept built-in, but is exempt against a kept extra listed
/// before it (typing the alias runs that kept extra, so it may
/// advertise it), and a dropped built-in's alias is exempt against
/// any kept extra carrying it. A built-in dropped as unreachable
/// (non-canonical name, `pl`) or replaced as the `plugins` entry
/// likewise reserves no alias a kept built-in carries: the handler
/// resolves that alias through its canonical map to the kept
/// carrier, never through the dropped def, so reserving it only
/// hid the carrier's own alias from the client. For the same
/// reason kept extras claim aliases before kept built-ins.
/// A plugin alias can shadow a built-in name the same way: plugin
/// dispatch runs first, so when the first extra def matching a
/// built-in head does so by alias (not by the duplicate-name case
/// above), the built-in entry is dropped and the alias carrier may
/// advertise the head — otherwise the client is offered the
/// built-in's overloads for a head word that runs the plugin.
/// The built-in handler canonicalises the typed head first
/// (`commands::canonical_command_name`: `teleport` -> `tp`,
/// `tell`/`w` -> `msg`, `gm` -> `gamemode`, `experience` -> `xp`,
/// `tm` -> `teammsg`, `ver`/`about` -> `version`, `rl` -> `reload`,
/// `alwaysday` -> `daylock`), so a built-in def *named* one of
/// those heads can never run as advertised and is dropped as
/// unreachable, and only the owner def may carry such a head as
/// an alias — a non-owner carrier's alias is stripped without
/// claiming the head, and a dropped built-in's reservation of it
/// never strips the owner's own alias. An extra def named or
/// aliased with such a head is unaffected: plugin dispatch runs
/// before the canonicalising handler, so typing it runs the
/// plugin command. A built-in alias outside that table is
/// likewise never advertised: the handler canonicalises the
/// typed head and then looks the def up by name, so `plug` on
/// `warp` or `hm` on `home` runs nothing, however the def lists
/// it. An extra alias is unaffected — `find_command` matches
/// any alias a plugin def carries.
/// `plugins`/`pl` are intercepted before both:
/// a def named `pl` is dropped, a dropped extra def of either name
/// reserves none of its other aliases (the synthetic/intercepted
/// defs dispatch nowhere, so they shadow nothing), only the
/// `plugins` entry may carry the `pl` alias (and it may carry no
/// other alias — the intercept
/// recognises exactly those two heads, so any other alias on that
/// entry would advertise a head word that runs nothing), and its
/// permission never drops below the intercept's operator gate (1),
/// whichever table supplied it.
pub fn merge_advertised_commands(
    base: &[AdvertisedCommand],
    extra: &[AdvertisedCommand],
) -> Vec<AdvertisedMerge> {
    // Borrowed when already normalised (the registered/built-in
    // common case): this runs several times per name/alias on every
    // join/reload, and allocating a fresh `String` each time was
    // pure overhead. Only a short ASCII-uppercase spelling
    // allocates: past the canonical length (64, plus the optional
    // leading `/`) lowercasing cannot make a name/alias canonical
    // or equal to any head it is compared against (`plugins`,
    // `pl`, `?`, a canonical alias head, a kept name), so a huge
    // uppercase spelling a def that bypassed registration carries
    // is borrowed as-is instead of allocating a lowercase copy of
    // unbounded length on every join/reload.
    fn normalise(name: &str) -> Cow<'_, str> {
        // At most one leading slash (the typed-command prefix): a
        // residual slash or space after it (`//warp`, `/ warp`) is a
        // name dispatch/registration can never reach, not a spelling
        // of `warp` to advertise.
        let name = name.trim();
        // ASCII-only: Unicode lowercasing maps the Kelvin sign
        // (U+212A) to `k`, which would turn a non-canonical name
        // dispatch can never reach (`find_command` compares the
        // stored name exactly) into an advertised `kit`/`k` head
        // that runs nothing. It must stay non-ASCII and fail
        // `canonical` below instead.
        let name = name.strip_prefix('/').unwrap_or(name);
        if name.len() <= 65 && name.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(name.to_ascii_lowercase())
        } else {
            Cow::Borrowed(name)
        }
    }
    // A name/alias dispatch can reach as one head word (the plugin
    // registration canonical form, plus the built-in `?` help alias —
    // an alias only: a def *named* `?` is not a command dispatch can
    // run, and keeping it would steal help's alias below): anything
    // else normalised-but-unreachable (`my cmd`, `ns:cmd`,
    // a residual `/give`, non-ASCII) must not reach the wire.
    fn canonical(name: &str, alias: bool) -> bool {
        (alias && name == "?")
            || (!name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
    }
    // The built-in def a canonical alias head resolves to in
    // dispatch (see doc comment); `pl`/`?` keep their dedicated
    // handling below and are listed only so the owner checks
    // cover every head the handler rewrites.
    fn canonical_alias_owner(head: &str) -> Option<&'static str> {
        Some(match head {
            "teleport" => "tp",
            "gm" => "gamemode",
            "?" => "help",
            "experience" => "xp",
            "tell" | "w" => "msg",
            "tm" => "teammsg",
            "ver" | "about" => "version",
            "pl" => "plugins",
            "rl" => "reload",
            "alwaysday" => "daylock",
            _ => return None,
        })
    }
    // (is_extra, kept entry, raw aliases borrowed from the input
    // def — cloning every kept def's alias list only for the alias
    // pass to re-normalise and discard it was wasted allocation);
    // index maps normalised name -> kept position. Every internal
    // map/set below keys on the `Cow` `normalise` returns instead
    // of an owned `String`: an already-normalised spelling (the
    // registered/built-in common case) borrows the input def, so
    // keying on it allocates nothing, and only a short uppercase
    // spelling carries the lowercase copy `normalise` already
    // made. `Cow<str>` hashes and compares as the `str` it holds,
    // so a borrowed `kit` and an owned `kit` (from `KIT`) are the
    // same key, and lookups by `&str` work unchanged. Cloning each
    // name/alias into a fresh `String` key — on top of the copy
    // the output entry itself needs — was one allocation per kept
    // name and per claimed alias on every join/reload.
    let mut kept: Vec<(bool, AdvertisedMerge, &[String])> =
        Vec::with_capacity(base.len() + extra.len());
    let mut index: FxMap<Cow<'_, str>, usize> =
        HashMap::with_capacity_and_hasher(base.len() + extra.len(), BuildHasherDefault::default());
    // (is_extra, index, normalised name, raw aliases, unreachable
    // built-in) of every def that does not survive, for the alias
    // reservation below. The index orders extras against each
    // other as dispatch sees them; an unreachable built-in (see
    // doc comment) is one whose aliases dispatch never resolves
    // through it, unlike a dropped duplicate or a dropped extra. The name
    // is the `Cow` `normalise` returned — borrowed from the input def in
    // the already-normalised common case, so recording a dropped def
    // allocates no copy of its name; only a name taken from a kept entry
    // (the replaced `plugins`, a shadowed built-in) is owned.
    let mut dropped: Vec<(bool, usize, Cow<'_, str>, &[String], bool)> = Vec::new();
    // Normalised aliases of extras seen so far: dispatch takes the
    // first extra matching by name or alias, so these head words
    // already run an earlier def and shadow a later extra of that
    // name (see doc comment). The intercepted `plugins`/`pl` defs
    // are synthetic, not plugin commands, so their aliases dispatch
    // nowhere and shadow nothing.
    let mut extra_alias_heads: FxSet<Cow<'_, str>> = FxSet::default();
    // Whether any non-synthetic extra carries `?`: noted here,
    // where its aliases are already normalised, for the `?` claim
    // below. `?` is not canonical as a name, so it never enters
    // `extra_alias_heads` itself.
    let mut extra_carries_question = false;
    // Heads whose own def is dropped because a carrier's alias
    // shadows it (an extra below, a built-in further down): the
    // alias pass must keep such a head inside the carrier's alias
    // cap, or both the def and the head vanish from the table.
    let mut shadow_heads: FxSet<Cow<'_, str>> = FxSet::default();
    for (offset, is_extra, defs) in [(0, false, base), (base.len(), true, extra)] {
        for (i, def) in defs.iter().enumerate() {
            let name = normalise(&def.name);
            if is_extra {
                let shadowed = canonical(&name, false)
                    && name != "plugins"
                    && name != "pl"
                    && extra_alias_heads.contains(name.as_ref());
                if name != "plugins" && name != "pl" {
                    for alias in &def.aliases {
                        // Only a canonical alias can shadow a later
                        // extra: the lookup above queries this set
                        // with a canonical name alone. Indexing the
                        // rest cloned every non-canonical alias a
                        // def carried (unbounded in count and length
                        // for a def that bypassed registration) into
                        // the set on every join/reload, where it
                        // could never match. The length pre-check
                        // keeps `normalise` from lowercasing a huge
                        // alias that cannot be canonical either
                        // (64 chars, plus the optional leading `/`).
                        if alias.len() > 65 && alias.trim().len() > 65 {
                            continue;
                        }
                        let alias = normalise(alias);
                        if canonical(&alias, false) {
                            // One hash: pre-checking `contains`
                            // only saved an owned-key allocation
                            // the borrowed `Cow` key never makes.
                            extra_alias_heads.insert(alias);
                        } else if alias == "?" {
                            extra_carries_question = true;
                        }
                    }
                }
                if shadowed {
                    shadow_heads.insert(name.clone());

                    dropped.push((true, offset + i, name, &def.aliases, false));
                    continue;
                }
            }
            // `pl` is intercepted as the management command's alias
            // before plugin and built-in dispatch, so no def of that
            // name can ever run as advertised. A built-in def named
            // a canonical alias head (`tell`, `teleport`, ...) is
            // likewise unreachable: the handler rewrites the head
            // to the owner def before lookup. An extra def of that
            // name still runs — plugin dispatch comes first.
            if !canonical(&name, false)
                || name == "pl"
                || (!is_extra
                    && canonical_alias_owner(&name).is_some_and(|owner| owner != &*name))
            {
                // An extra dropped here still dispatches by alias
                // (`find_command` matches aliases whatever the
                // name), so only the built-in form is unreachable.
                // A name past the canonical length is retained as
                // empty: below it is only compared against
                // `plugins`/`pl`/`?` and kept built-in names (all
                // at most 64 chars), which it can never equal, so
                // copying and holding a huge non-canonical name
                // for the whole merge was pure overhead.
                let dropped_name = if name.len() > 64 {
                    Cow::Borrowed("")
                } else {
                    name
                };
                dropped.push((
                    is_extra,
                    offset + i,
                    dropped_name,
                    &def.aliases,
                    !is_extra,
                ));
                continue;
            }
            // Preserve the encoded level (see doc comment): no floor,
            // so everyone-level (0) plugin commands stay visible to
            // non-operators; op/nobody defs arrive at 1 and stay hidden.
            // The intercepted `plugins` entry is the exception: its
            // operator gate applies whichever table supplied the def.
            let permission = def.permission.min(4);
            let permission = if name == "plugins" {
                permission.max(1)
            } else {
                permission
            };
            // The entry API hashes the name once: `get` + `insert`
            // hashed every kept name twice, and the insert cloned
            // it into a second owned copy beside the output
            // entry's own. The `Cow` key moves in as-is (borrowed
            // in the common case); the output name is the one
            // owned copy. Aliases are filled by the alias pass
            // from the borrowed raw list.
            match index.entry(name) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let entry = AdvertisedMerge {
                        index: offset + i,
                        permission,
                        name: slot.key().as_ref().to_owned(),
                        aliases: Vec::new(),
                    };
                    slot.insert(kept.len());
                    kept.push((is_extra, entry, &def.aliases));
                }
                std::collections::hash_map::Entry::Occupied(slot) => {
                    let at = *slot.get();
                    if is_extra && !kept[at].0 && slot.key().as_ref() == "plugins" {
                        // The replaced built-in's aliases go through
                        // the same reservation below (`pl` itself is
                        // intercepted, so it is never reserved), but
                        // as an unreachable built-in: the intercept
                        // recognises only `plugins`/`pl`, so a
                        // non-`pl` alias it listed resolves through
                        // the canonical map to its kept carrier.
                        // Move the replaced entry's name out
                        // instead of cloning it: the entry itself
                        // is overwritten just below.
                        let replaced_index = kept[at].1.index;
                        let replaced_name = std::mem::take(&mut kept[at].1.name);
                        dropped.push((
                            false,
                            replaced_index,
                            Cow::Owned(replaced_name),
                            &base[replaced_index].aliases,
                            true,
                        ));
                        let permission = permission.max(kept[at].1.permission);
                        kept[at] = (
                            true,
                            AdvertisedMerge {
                                index: offset + i,
                                permission,
                                name: slot.key().as_ref().to_owned(),
                                aliases: Vec::new(),
                            },
                            &def.aliases,
                        );
                    } else {
                        // Any other duplicate is dropped (see doc comment).
                        // The index key clones as a `Cow`: borrowed
                        // in the common case, where an owned copy
                        // allocated for every duplicate dropped.
                        dropped.push((
                            is_extra,
                            offset + i,
                            slot.key().clone(),
                            &def.aliases,
                            false,
                        ));
                    }
                }
            }
        }
    }
    // A built-in head whose first matching extra def matches by
    // alias is shadowed in dispatch (see doc comment): drop the
    // built-in entry so the carrier can advertise the head, unless
    // the first match is the duplicate-name case, where the
    // built-in entry stays and the plugin stays namespaced. The
    // synthetic `plugins`/`pl` defs dispatch nowhere and shadow
    // nothing; intercepted alias heads likewise.
    // `index` already maps every kept name to its kept position
    // (no entry has been removed yet, and a replaced `plugins`
    // entry keeps its position), so a head is a kept built-in
    // exactly when its indexed entry is not an extra. Building a
    // separate set of the built-in names hashed and allocated
    // for every one of them on every join/reload, only to answer
    // the membership checks the index already answers.
    // Only a head some extra carries as an alias can be
    // shadowed, and `extra_alias_heads` already indexes exactly
    // those canonical alias heads, so the scan below only has
    // to decide their intersection with the kept built-ins
    // (`plugins`/`pl` alias heads are indexed there too, but
    // the scan never lets them shadow). With no candidate —
    // the common plugin set, whose aliases name no built-in —
    // re-normalising every extra name and alias only to find
    // nothing shadowed was wasted work on every join/reload;
    // with candidates, the scan stops once each is decided
    // instead of walking the whole extra table until every
    // built-in head has been matched by name or alias.
    let candidates: FxSet<&str> = extra_alias_heads
        .iter()
        .filter_map(|head| {
            let head = head.as_ref();
            (head != "plugins"
                && head != "pl"
                && index.get(head).is_some_and(|&at| !kept[at].0))
            .then_some(head)
        })
        .collect();
    if !candidates.is_empty() {
        let mut decided: FxSet<Cow<'_, str>> = FxSet::default();
        let mut shadowed: FxSet<Cow<'_, str>> = FxSet::default();
        for def in extra {
            let name = normalise(&def.name);
            if name == "plugins" || name == "pl" {
                continue;
            }
            if canonical(&name, false) && candidates.contains(name.as_ref()) {
                // One hash: insert is its own membership test.
                decided.insert(name.clone());
            }
            for alias in &def.aliases {
                // Only a canonical alias (at most 64 chars, plus
                // the optional leading `/`) can shadow a built-in
                // head; a longer one is skipped before it is
                // normalised or compared, as in the indexes above.
                if alias.len() > 65 && alias.trim().len() > 65 {
                    continue;
                }
                let alias = normalise(alias);
                if alias != name
                    && alias != "?"
                    && alias != "plugins"
                    && alias != "pl"
                    && canonical(&alias, true)
                    && candidates.contains(alias.as_ref())
                    && decided.insert(alias.clone())
                {
                    shadowed.insert(alias);
                }
            }
            if decided.len() == candidates.len() {
                break;
            }
        }
        if !shadowed.is_empty() {
            // Remove in place: building a retained copy allocated
            // a second kept table and moved every surviving entry
            // into it on every join/reload with a shadowed
            // built-in. `retain` visits in kept order, so the
            // dropped records below land in the same order the
            // copy loop pushed them.
            kept.retain(|(is_extra, def, _)| {
                if !is_extra && shadowed.contains(def.name.as_str()) {
                    // Its own aliases go through the reservation
                    // below as a dropped duplicate's do: an alias
                    // head still resolves through the canonical
                    // map to this command, so only a kept extra
                    // carrying it (plugin dispatch first) may
                    // advertise it.
                    dropped.push((
                        false,
                        def.index,
                        Cow::Owned(def.name.clone()),
                        &base[def.index].aliases,
                        false,
                    ));
                    false
                } else {
                    true
                }
            });
            // `index` already keys every kept name; pruning the
            // shadowed built-ins leaves exactly the kept-name set
            // the alias pass checks membership in below. Building
            // that set afresh cloned every kept name into a new
            // `HashSet` on every join/reload for no new
            // information. The values are stale kept positions
            // after this removal and are not read again. The
            // shadowed heads move into `shadow_heads` instead of
            // being cloned into it: an owned (uppercase-spelling)
            // head allocated a second copy.
            for name in shadowed {
                index.remove(name.as_ref());
                shadow_heads.insert(name);
            }
        }
    }
    // Alias pass after all names are known, so an alias cannot
    // shadow a command that appears later in the table either;
    // `index`'s keys are that kept-name set (see above).
    // Reserve dropped defs' aliases before any kept alias claims one
    // (see doc comment), exempting an alias dispatch reaches a kept
    // carrier of first.
    let mut claimed: FxSet<Cow<'_, str>> = FxSet::default();
    // Whether any dropped def carries an alias the reservation
    // below can actually claim: canonical, not the intercepted
    // `pl` (dispatch reaches the `plugins` entry first, so it is
    // never reserved), and not a dropped built-in's `?`. The
    // production table always drops at least one def — the
    // management `plugins` def replaces the built-in, whose only
    // alias is `pl` — so without this the carrier index below was
    // built over every kept alias on every join/reload and then
    // never queried. When there is none, the reservation loop's
    // only remaining effect is a dropped extra *named* `?`, handled
    // there, and the `?` carrier check scans the extras directly.
    // The carrier index is only ever queried for a reservable
    // dropped alias and for `?`, so when dropped aliases are few
    // against the kept table's, collect that queried set and index
    // carriers for it alone: indexing every kept alias built a map
    // entry per kept alias on every join/reload — a kept def
    // carrying unboundedly many aliases (bypassed registration)
    // bloated the index though almost none of it is ever looked
    // up. When dropped aliases are not few, collecting the set
    // and probing it per kept alias would cost more than it saves,
    // so the scan below only notes that a reservable alias exists
    // (stopping at the first) and the index stays unfiltered.
    let dropped_aliases: usize = dropped.iter().map(|d| d.3.len()).sum();
    let kept_aliases: usize = kept.iter().map(|k| k.2.len()).sum();
    let mut reservable: FxSet<Cow<'_, str>> = FxSet::default();
    let reservation_needed = if dropped_aliases.saturating_mul(4) < kept_aliases {
        for (dropped_is_extra, _, dropped_name, aliases, _) in &dropped {
            if *dropped_is_extra && matches!(dropped_name.as_ref(), "plugins" | "pl") {
                continue;
            }
            // Copy the slice reference out: reservable keys then
            // borrow the input defs, not this borrow of `dropped`.
            let aliases: &[String] = aliases;
            for alias in aliases {
                if alias.len() > 65 && alias.trim().len() > 65 {
                    continue;
                }
                let alias = normalise(alias);
                if alias != "pl" && (alias != "?" || *dropped_is_extra) && canonical(&alias, true) {
                    reservable.insert(alias);
                }
            }
        }
        let needed = !reservable.is_empty();
        if needed {
            // The `?` carrier check below queries the index too,
            // whether or not a dropped def carried the head.
            reservable.insert(Cow::Borrowed("?"));
        }
        needed
    } else {
        dropped.iter().any(
            |(dropped_is_extra, _, dropped_name, aliases, _)| {
                !(*dropped_is_extra && matches!(dropped_name.as_ref(), "plugins" | "pl"))
                    && aliases.iter().any(|alias| {
                        (alias.len() <= 65 || alias.trim().len() <= 65) && {
                            let alias = normalise(alias);
                            alias != "pl"
                                && (alias != "?" || *dropped_is_extra)
                                && canonical(&alias, true)
                        }
                    })
            },
        )
    };
    // Kept carriers per normalised alias, indexed once: the earliest
    // kept extra carrying it, and the kept built-in names carrying
    // it. Scanning every kept def (re-normalising every alias) for
    // every dropped alias made this pass quadratic in the advertised
    // table, which a large plugin set re-sends on every join/reload.
    // The synthetic `plugins` entry is no carrier (see below). The
    // built-in names are borrowed from `kept` in a small `Vec` (an
    // alias has a handful of built-in carriers at most): cloning
    // each name into a fresh `HashSet` per alias allocated twice
    // over for a membership check against one or two names.
    let mut carriers: FxMap<Cow<'_, str>, (Option<usize>, Vec<&str>)> =
        HashMap::with_capacity_and_hasher(reservable.len(), BuildHasherDefault::default());
    // With no reservation to make (the production shape above)
    // the index is never queried, so iterate an empty slice
    // instead of walking the whole kept table to skip every
    // entry in it.
    let carriers_source: &[_] = if reservation_needed { &kept[..] } else { &[] };
    for (kept_is_extra, kept_def, raw_aliases) in carriers_source {
        if kept_def.name == "plugins" {
            continue;
        }
        // Copy the slice reference out: carrier keys then borrow
        // the input defs, not this borrow of `kept`.
        let raw_aliases: &[String] = raw_aliases;
        for alias in raw_aliases {
            // Only a canonical alias is ever looked up here (the
            // `?` claim below and the dropped-alias reservation,
            // which itself requires a canonical alias), so a
            // non-canonical alias gets no carrier entry: indexing
            // it cloned it into the map on every join/reload for a
            // lookup that cannot happen. The length pre-check
            // keeps `normalise` from lowercasing a huge alias
            // that cannot be canonical either.
            if alias.len() > 65 && alias.trim().len() > 65 {
                continue;
            }
            let alias = normalise(alias);
            if !canonical(&alias, true) {
                continue;
            }
            // With a collected queried set (see above), an alias
            // outside it is never looked up in the index, so it
            // gets no entry: probing the small set replaces the
            // insert (and the index's growth to a slot per kept
            // alias) for every unqueried alias.
            if !reservable.is_empty() && !reservable.contains(alias.as_ref()) {
                continue;
            }
            // One lookup: the entry API hashes once, and the
            // borrowed `Cow` key it may drop allocates nothing
            // when the alias is already indexed (the owned
            // `String` key it replaced was cloned on every
            // kept alias, present or not).
            let carrier = carriers.entry(alias).or_default();
            if *kept_is_extra {
                carrier.0 = Some(carrier.0.map_or(kept_def.index, |i| i.min(kept_def.index)));
            } else if !carrier.1.contains(&kept_def.name.as_str()) {
                carrier.1.push(kept_def.name.as_str());
            }
        }
    }
    // A kept extra carrying `?` is what typing `?` runs (plugin
    // dispatch first), even though the alias pass below never
    // advertises `?` on it: claim the head so built-in help does
    // not advertise it either. The synthetic `plugins` entry is
    // no carrier above, so its aliases claim nothing. With no
    // reservation to make the carrier index was not built, so
    // the flag noted while the extras' aliases were first
    // normalised answers instead: re-scanning every kept extra's
    // aliases (trimming each) only to rediscover it was wasted
    // work on every join/reload in exactly that production
    // shape. The flag is exact there — a carrier that did not
    // survive would be a dropped extra carrying a reservable
    // `?`, which is precisely what `reservation_needed` being
    // false rules out, and the synthetic `plugins`/`pl` defs
    // never set it.
    let kept_extra_carries_question = if reservation_needed {
        carriers
            .get("?")
            .is_some_and(|(earliest_extra, _)| earliest_extra.is_some())
    } else {
        extra_carries_question
    };
    if kept_extra_carries_question {
        claimed.insert(Cow::Borrowed("?"));
    }
    for (dropped_is_extra, dropped_index, dropped_name, aliases, unreachable_builtin) in &dropped
    {
        let dropped_name: &str = dropped_name.as_ref();
        // No dropped alias can be reserved (see
        // `reservation_needed` above): only a dropped extra
        // *named* `?` still claims its head.
        if !reservation_needed {
            if *dropped_is_extra && dropped_name == "?" {
                claimed.insert(Cow::Borrowed("?"));
            }
            continue;
        }
        // The synthetic `plugins` def and an intercepted `pl` def
        // are not plugin commands (registration rejects both
        // names): their aliases dispatch nowhere, so a dropped
        // one reserves nothing — the same reason their aliases
        // never enter `extra_alias_heads` above and the kept
        // `plugins` entry is no carrier. Reserving them stripped
        // a real alias (a duplicate synthetic def carrying
        // `teleport` hid `tp`'s own alias from the client).
        if *dropped_is_extra && (dropped_name == "plugins" || dropped_name == "pl") {
            continue;
        }
        // A dropped extra *named* `?` still matches the head in
        // dispatch, so it reserves it like a dropped alias does.
        if *dropped_is_extra && dropped_name == "?" {
            claimed.insert(Cow::Borrowed("?"));
        }
        // Copy the slice reference out: claimed keys then borrow
        // the input defs, not this borrow of `dropped`.
        let aliases: &[String] = aliases;
        for alias in aliases {
            // Only a canonical alias can reserve a head (see the
            // claim below), so a longer one is skipped before it
            // is normalised or hashed into the carrier index,
            // whose keys are canonical aliases alone.
            if alias.len() > 65 && alias.trim().len() > 65 {
                continue;
            }
            let alias = normalise(alias);
            // Exempt only when dispatch reaches a kept carrier first
            // (see doc comment): plugin dispatch precedes the
            // built-in handler and takes the first matching extra,
            // so a dropped extra's alias stays reserved against a
            // kept built-in and against kept extras listed after it,
            // but not against a kept extra listed before it; a
            // dropped built-in's alias never blocks a kept extra.
            // Built-in against built-in keeps the same-name rule
            // for a dropped duplicate, whose listed alias may be
            // the canonical map's entry for that name; an
            // unreachable built-in (non-canonical/`pl`/replaced
            // `plugins`) owns no canonical entry, so a kept
            // built-in carrying the alias is its owner.
            // `pl` is intercepted with the management command before
            // any dispatch, so no dropped def reserves it against
            // the `plugins` entry (the only entry the alias pass
            // lets carry it). That entry is synthetic, not a plugin
            // command, so it is a dispatch-first carrier for no
            // other alias.
            let dispatch_reaches_kept_first = alias == "pl"
                || carriers.get(alias.as_ref()).is_some_and(|(earliest_extra, builtins)| {
                    match *dropped_is_extra {
                        // A kept extra listed before the dropped def
                        // is what typing the alias runs.
                        true => earliest_extra.is_some_and(|i| i < *dropped_index),
                        // Plugin dispatch precedes the built-in
                        // handler; built-in against built-in keeps
                        // the same-name rule.
                        false => {
                            earliest_extra.is_some()
                                || builtins.contains(&dropped_name)
                                || (*unreachable_builtin && !builtins.is_empty())
                                // A canonical alias head resolves to
                                // its owner def whatever dropped
                                // built-in listed it, so the owner
                                // carrying it is never reserved
                                // against.
                                || canonical_alias_owner(&alias)
                                    .is_some_and(|owner| builtins.contains(&owner))
                        }
                    }
                });
            // `?` is only the built-in help alias and registration
            // can never produce it for a plugin command, but a
            // dropped extra carrying it is still what typing `?`
            // runs, so it reserves the head against help; a dropped
            // built-in carrying it (a duplicate help) reserves
            // nothing, as the canonical map resolves it to help.
            if (alias != "?" || *dropped_is_extra)
                && canonical(&alias, true)
                && !dispatch_reaches_kept_first
            {
                // One hash: the borrowed key makes the old
                // `contains` pre-check pure overhead.
                claimed.insert(alias);
            }
        }
    }
    // Kept extras claim aliases before kept built-ins (plugin dispatch
    // runs first), each table in its own order; output order is the
    // kept order regardless.
    let mut out = kept;
    for extras_first in [true, false] {
        for (is_extra, def, raw_aliases) in &mut out {
            if *is_extra != extras_first {
                continue;
            }
            let mut advertisable = Vec::new();
            // Only the first 16 plain aliases can survive the cap
            // below (its limit is `max(16, prioritised count)`, so
            // plain aliases fill at most 16 slots, in list order);
            // prioritised heads all survive. A def that bypassed
            // registration may carry unboundedly many plain
            // aliases, and cloning every one into `advertisable`
            // only for the cap to discard all but 16 was wasted
            // allocation on every join/reload. Past-cap plain
            // aliases are still claimed below, so no later command
            // advertises a head dispatch resolves to this def.
            let prioritised = |alias: &str| {
                canonical_alias_owner(alias).is_some()
                    || (!shadow_heads.is_empty() && shadow_heads.contains(alias))
            };
            let mut plain_kept = 0usize;
            let mut prioritised_kept = 0usize;
            // Copy the slice reference out: claimed keys then
            // borrow the input defs, not this mutable borrow of
            // `out`, so they stay valid across later defs.
            let raw_aliases: &[String] = raw_aliases;
            for alias in raw_aliases.iter() {
                // Only a canonical alias is advertisable (see
                // below), so a longer one is skipped before it
                // is normalised or compared.
                if alias.len() > 65 && alias.trim().len() > 65 {
                    continue;
                }
                let alias = normalise(alias);
                // `plugins`/`pl` are intercepted before dispatch:
                // only the `plugins` entry itself may carry `pl`,
                // and that entry may carry no other alias (see
                // doc comment).
                let intercepted = (alias == "?" && (*is_extra || def.name != "help"))
                    || alias == "plugins"
                    || (alias == "pl" && def.name != "plugins")
                    || (def.name == "plugins" && alias != "pl")
                    // A built-in alias dispatch can reach is
                    // exactly a canonical alias head on its owner
                    // def: the handler canonicalises the typed
                    // head, then looks the def up by name, so a
                    // non-owner carrier's head runs the owner and
                    // an alias outside the table (`plug` on
                    // `warp`) runs nothing. The strip must not
                    // claim the head, so the owner listed later
                    // still advertises it. An extra carrier is
                    // exempt: plugin dispatch matches any alias
                    // and runs first.
                    || (!*is_extra
                        && canonical_alias_owner(&alias) != Some(def.name.as_str()));
                if !canonical(&alias, true)
                    || intercepted
                    || index.contains_key(alias.as_ref())
                {
                    continue;
                }
                // One hash: insert is its own membership test, so
                // a `contains` pre-check only hashed the alias
                // twice. The claimed key clones the `Cow` (a
                // pointer copy when borrowed); the advertisable
                // list below takes the one owned copy. Keying
                // `claimed` on an owned `String` allocated the
                // same alias twice per kept alias.
                if !claimed.insert(alias.clone()) {
                    continue;
                }
                if prioritised(&alias) {
                    prioritised_kept += 1;
                    advertisable.push(alias.into_owned());
                } else if plain_kept < 16 {
                    plain_kept += 1;
                    advertisable.push(alias.into_owned());
                }
            }
            // Plugin registration caps a command at 16 aliases; a
            // def that bypassed it must not bloat the packet with
            // more. Every advertisable alias stays claimed above
            // (dispatch may still resolve it to this def), so no
            // later command advertises one past the cap either.
            // A head another def was dropped for
            // (see `shadow_heads`) and a canonical alias head
            // keep a slot ahead of plain aliases: `tell` on `msg`
            // or `?` on `help` was stripped from every non-owner
            // carrier in reliance on the owner advertising it,
            // and `tell` on an extra carrier was claimed ahead
            // of the owner (plugin dispatch runs first), stripping
            // the owner's own alias in reliance on the carrier
            // advertising it. Taking the first 16 in list order
            // dropped exactly those heads when they sat past the
            // cap, leaving no entry advertising a head dispatch
            // runs — and capping the prioritised heads themselves
            // at 16 did the same when more than 16 defs were
            // dropped for one carrier's aliases, so the limit
            // grows to fit every prioritised head and only plain
            // aliases are capped. A non-owner built-in carrier
            // never reaches this list (its canonical head is
            // stripped above),
            // so any canonical head here is the owner's or an
            // extra carrier's.
            if advertisable.len() > 16 {
                // The limit above is `max(prioritised_kept, 16)`:
                // every prioritised head survives and plain aliases
                // fill the remaining slots in list order, so one
                // in-place pass with a plain allowance selects
                // exactly that set in the original order. Building
                // a selected-index set and a second `Vec` (and
                // re-counting the prioritised heads) only to
                // re-derive it allocated twice per over-cap def on
                // every join/reload.
                let mut plain_allowance = 16usize.saturating_sub(prioritised_kept);
                advertisable.retain(|alias| {
                    if prioritised(alias) {
                        true
                    } else if plain_allowance > 0 {
                        plain_allowance -= 1;
                        true
                    } else {
                        false
                    }
                });
            }
            def.aliases = advertisable;
        }
    }
    out.into_iter().map(|(_, d, _)| d).collect()
}

/// SuggestionProviders by id (`SuggestionProviders.getProvider`).
#[cfg(test)]
fn provider(id: &str) -> Option<Suggests> {
    match id {
        "minecraft:ask_server" => Some(Suggests::AskServer),
        "minecraft:summonable_entities" => Some(Suggests::SummonableEntities),
        _ => None,
    }
}

/// The longest registry id kept, and how many distinct ones: a game knows a few hundred
/// registries, with ids far shorter.
#[cfg(test)]
const MAX_NAME: usize = 256;
#[cfg(test)]
const MAX_NAMES: usize = 1024;

/// A registry name kept for the life of the game (argument types hold
/// `&'static str`): each distinct name is stored once. The names come from the server's command
/// tree, so a server sending trees of new 32 KiB names packet after packet leaked memory until
/// the client ran out: a name too long, not a resource location, or past [`MAX_NAMES`] is kept
/// as "" instead (no suggestions for that argument), where vanilla's tree frees its keys anyway.
#[cfg(test)]
fn intern(name: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut names = NAMES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    intern_in(&mut names, name)
}
#[cfg(test)]
fn intern_in(names: &mut HashSet<&'static str>, name: &str) -> &'static str {
    if let Some(&n) = names.get(name) {
        return n;
    }
    let resource_location = name
        .bytes()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/' | b':'));
    if name.len() > MAX_NAME || !resource_location || names.len() >= MAX_NAMES {
        return "";
    }
    let n: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(n);
    n
}

/// The argument type a parser and its properties describe
/// (ArgumentTypeInfo.Template.instantiate).
#[cfg(test)]
fn argument_type(id: i32, props: &[u8]) -> ArgType {
    let Some(name) = usize::try_from(id).ok().and_then(|i| ARGUMENT_TYPES.get(i)) else {
        return ArgType::Word;
    };
    let p = ArgumentProperties::decode(id, props).unwrap_or(ArgumentProperties::None);
    let registry = || match &p {
        ArgumentProperties::Registry(r) => intern(r),
        _ => "",
    };
    match *name {
        "brigadier:bool" => ArgType::Bool,
        "brigadier:integer" => match p {
            ArgumentProperties::Integer { min, max } => ArgType::Integer {
                min: min.unwrap_or(i32::MIN),
                max: max.unwrap_or(i32::MAX),
            },
            _ => ArgType::Integer {
                min: i32::MIN,
                max: i32::MAX,
            },
        },
        // No long type of its own: a double over the same bounds reads
        // the same digits.
        "brigadier:long" => match p {
            ArgumentProperties::Long { min, max } => ArgType::Double {
                min: min.map_or(f64::MIN, |v| v as f64),
                max: max.map_or(f64::MAX, |v| v as f64),
            },
            _ => ArgType::Double {
                min: f64::MIN,
                max: f64::MAX,
            },
        },
        "brigadier:float" => match p {
            ArgumentProperties::Float { min, max } => ArgType::Float {
                min: min.unwrap_or(f32::MIN),
                max: max.unwrap_or(f32::MAX),
            },
            _ => ArgType::Float {
                min: f32::MIN,
                max: f32::MAX,
            },
        },
        "brigadier:double" => match p {
            ArgumentProperties::Double { min, max } => ArgType::Double {
                min: min.unwrap_or(f64::MIN),
                max: max.unwrap_or(f64::MAX),
            },
            _ => ArgType::Double {
                min: f64::MIN,
                max: f64::MAX,
            },
        },
        "brigadier:string" => match p {
            ArgumentProperties::String(1) => ArgType::Str,
            ArgumentProperties::String(2) => ArgType::Greedy,
            _ => ArgType::Word,
        },
        "minecraft:entity" => match p {
            ArgumentProperties::Entity {
                single,
                players_only,
            } => ArgType::Entity {
                single,
                players: players_only,
            },
            _ => ArgType::Entity {
                single: false,
                players: false,
            },
        },
        "minecraft:game_profile" => ArgType::GameProfile,
        "minecraft:block_pos" => ArgType::BlockPos,
        "minecraft:column_pos" => ArgType::ColumnPos,
        "minecraft:vec3" => ArgType::Vec3 { center: true },
        "minecraft:vec2" => ArgType::Vec2,
        "minecraft:block_state" => ArgType::BlockState,
        "minecraft:block_predicate" => ArgType::BlockPredicate,
        "minecraft:item_stack" => ArgType::Item,
        "minecraft:item_predicate" => ArgType::ItemPredicate,
        "minecraft:team_color" => ArgType::TeamColor,
        "minecraft:hex_color" => ArgType::HexColor,
        "minecraft:component" => ArgType::Component,
        "minecraft:style" => ArgType::Style,
        "minecraft:message" => ArgType::Message,
        "minecraft:nbt_compound_tag" => ArgType::Nbt,
        "minecraft:nbt_tag" => ArgType::NbtTag,
        "minecraft:nbt_path" => ArgType::NbtPath,
        "minecraft:objective" => ArgType::Objective,
        "minecraft:objective_criteria" => ArgType::Criteria,
        "minecraft:operation" => ArgType::Operation,
        "minecraft:particle" => ArgType::Particle,
        "minecraft:angle" => ArgType::Angle,
        "minecraft:rotation" => ArgType::Rotation,
        "minecraft:scoreboard_slot" => ArgType::ScoreboardSlot,
        "minecraft:score_holder" => ArgType::ScoreHolder {
            multiple: matches!(p, ArgumentProperties::ScoreHolder { multiple: true }),
        },
        "minecraft:swizzle" => ArgType::Swizzle,
        "minecraft:team" => ArgType::Team,
        "minecraft:item_slot" => ArgType::Slot,
        "minecraft:item_slots" => ArgType::Slots,
        // ResourceLocationArgument is the free Identifier type, not a
        // registry-backed Id: it parses to Arg::Str (canonicalised, empty
        // path allowed) with no list to suggest from. Id("none") wrongly
        // yielded Arg::Resource for an unmatched server/mod node.
        "minecraft:resource_location" => ArgType::Identifier,
        "minecraft:function" => ArgType::Function,
        "minecraft:entity_anchor" => ArgType::Anchor,
        "minecraft:int_range" => ArgType::IntRange,
        "minecraft:float_range" => ArgType::FloatRange,
        "minecraft:dimension" => ArgType::Dimension,
        "minecraft:gamemode" => ArgType::GameMode,
        "minecraft:time" => ArgType::Time {
            min: match p {
                ArgumentProperties::Time { min } => min,
                _ => 0,
            },
        },
        "minecraft:resource_or_tag" => ArgType::ResOrTag(registry()),
        "minecraft:resource_or_tag_key" => ArgType::ResOrTagKey(registry()),
        "minecraft:resource" => ArgType::Res(registry()),
        "minecraft:resource_key" => ArgType::ResKey(registry()),
        "minecraft:resource_selector" => ArgType::ResourceSelector(registry()),
        "minecraft:template_mirror" => ArgType::Enum(&["none", "front_back", "left_right"]),
        "minecraft:template_rotation" => {
            ArgType::Enum(&["none", "clockwise_90", "180", "counterclockwise_90"])
        }
        "minecraft:heightmap" => ArgType::Enum(&[
            "world_surface",
            "motion_blocking",
            "motion_blocking_no_leaves",
            "ocean_floor",
        ]),
        "minecraft:swing_animation" => ArgType::Enum(&["none", "whack", "stab"]),
        "minecraft:loot_table" => ArgType::ResourceOrId("minecraft:loot_table"),
        "minecraft:loot_predicate" => ArgType::ResourceOrId("minecraft:predicate"),
        "minecraft:loot_modifier" => ArgType::ResourceOrId("minecraft:item_modifier"),
        "minecraft:context_float_provider" => {
            ArgType::ResourceOrId("minecraft:context_float_provider")
        }
        "minecraft:context_int_provider" => ArgType::ResourceOrId("minecraft:context_int_provider"),
        "minecraft:slot_source" => ArgType::SlotSource,
        "minecraft:dialog" => ArgType::ResourceOrId("minecraft:dialog"),
        "minecraft:feature" => ArgType::ResourceOrId("minecraft:worldgen/feature"),
        "minecraft:uuid" => ArgType::Uuid,
        _ => ArgType::Word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_registry_names_are_kept_within_bounds() {
        // A set of its own: the game's is shared with every other test.
        let mut names = HashSet::new();
        let item = intern_in(&mut names, "minecraft:item");
        assert_eq!(item, "minecraft:item");
        assert!(std::ptr::eq(item, intern_in(&mut names, "minecraft:item")));
        // Too long, or not a resource location: not kept.
        assert_eq!(intern_in(&mut names, &"a".repeat(32767)), "");
        assert_eq!(intern_in(&mut names, "Not A Registry"), "");
        // However many distinct names a server sends, the set stops growing.
        for i in 0..2 * MAX_NAMES {
            intern_in(&mut names, &format!("evil:registry_{i}"));
        }
        assert_eq!(names.len(), MAX_NAMES);
        assert_eq!(intern_in(&mut names, "evil:one_more_after_the_cap"), "");
        assert!(
            std::ptr::eq(item, intern_in(&mut names, "minecraft:item")),
            "kept names stay"
        );
    }
    use horizon_protocol::{
        buf::{Codec, Reader, Writer},
        packets::play::CommandNode,
    };

    fn literal(name: &str, children: Vec<i32>, executable: bool) -> CommandNode {
        CommandNode {
            kind: 1,
            executable,
            restricted: false,
            children,
            redirect: None,
            name: name.into(),
            parser: None,
            suggestions: None,
        }
    }

    fn argument(name: &str, parser: &str, props: Vec<u8>, executable: bool) -> CommandNode {
        let id = ARGUMENT_TYPES.iter().position(|p| *p == parser).unwrap() as i32;
        CommandNode {
            kind: 2,
            executable,
            restricted: false,
            children: Vec::new(),
            redirect: None,
            name: name.into(),
            parser: Some((id, props)),
            suggestions: Some("minecraft:ask_server".into()),
        }
    }

    /// A tree with the root last (as vanilla's numbering need not put it
    /// first), a vanilla command and one the client does not know.
    fn packet() -> Commands {
        let mut range = Writer::new();
        range.u8(3);
        range.i32(1);
        range.i32(64);
        Commands {
            nodes: vec![
                literal("give", vec![2], false),
                literal("warp", vec![3], false),
                argument("targets", "minecraft:entity", vec![2], false),
                argument("count", "brigadier:integer", range.data, true),
                CommandNode {
                    kind: 0,
                    executable: false,
                    restricted: false,
                    children: vec![0, 1],
                    redirect: None,
                    name: String::new(),
                    parser: None,
                    suggestions: None,
                },
            ],
            root: 4,
        }
    }

    /// `stop` runs but is restricted, `say <message>` signs, `list` is plain.
    fn tree_for_checks() -> Dispatcher {
        let mut stop = literal("stop", Vec::new(), true);
        stop.restricted = true;
        let tree = Commands {
            nodes: vec![
                stop,
                literal("say", vec![2], false),
                argument("message", "minecraft:message", Vec::new(), true),
                literal("list", Vec::new(), true),
                CommandNode {
                    kind: 0,
                    executable: false,
                    restricted: false,
                    children: vec![0, 1, 3],
                    redirect: None,
                    name: String::new(),
                    parser: None,
                    suggestions: None,
                },
            ],
            root: 4,
        };
        from_packet(&tree, &Dispatcher::new())
    }

    #[test]
    fn is_valid_needs_a_whole_command_that_runs() {
        let tree = tree_for_checks();
        let reg = crate::Registries::default();
        assert!(tree.parse("list", &reg).is_valid());
        assert!(tree.parse("say hello", &reg).is_valid());
        // Unknown, stopping short of a command, and with something left over.
        assert!(!tree.parse("nosuchcommand", &reg).is_valid());
        assert!(!tree.parse("say", &reg).is_valid());
        assert!(!tree.parse("list extra", &reg).is_valid());
    }

    #[test]
    fn without_restricted_drops_only_restricted_nodes() {
        let tree = tree_for_checks();
        let reg = crate::Registries::default();
        assert!(tree.parse("stop", &reg).is_valid());
        let restricted = tree.without_restricted();
        assert!(!restricted.parse("stop", &reg).is_valid());
        assert!(restricted.parse("list", &reg).is_valid());
        assert!(restricted.parse("say hello", &reg).is_valid());
    }

    fn root(children: Vec<i32>) -> CommandNode {
        CommandNode {
            kind: 0,
            executable: false,
            restricted: false,
            children,
            redirect: None,
            name: String::new(),
            parser: None,
            suggestions: None,
        }
    }

    #[test]
    fn a_tree_without_its_root_has_no_commands() {
        let reg = crate::Registries::default();
        let empty = from_packet(
            &Commands {
                nodes: Vec::new(),
                root: 0,
            },
            &Dispatcher::new(),
        );
        assert!(matches!(empty.nodes[0].kind, NodeKind::Root));
        assert!(!empty.parse("list", &reg).is_valid());
        // A root outside the tree, either way: node 0 stands in for it.
        for outside in [-1, 2, i32::MAX] {
            let nodes = vec![root(vec![1]), literal("list", Vec::new(), true)];
            let d = from_packet(
                &Commands {
                    nodes,
                    root: outside,
                },
                &Dispatcher::new(),
            );
            assert!(d.parse("list", &reg).is_valid(), "root {outside}");
        }
    }

    #[test]
    fn a_malformed_local_tree_matches_nothing_instead_of_panicking() {
        let reg = crate::Registries::default();
        let tree = Commands {
            nodes: vec![root(vec![1]), literal("list", Vec::new(), true)],
            root: 0,
        };
        // No local root at all, and a local root listing a child past
        // the end of its tree: the packet tree stands on its own.
        let mut dangling = Dispatcher::new();
        dangling.nodes[0].children = vec![99];
        for local in [Dispatcher { nodes: Vec::new() }, dangling] {
            let d = from_packet(&tree, &local);
            assert!(d.parse("list", &reg).is_valid());
        }
    }

    /// `a a a …`, `len` literals below `chain`, the last one runs.
    fn chain(len: usize) -> Dispatcher {
        let mut nodes = vec![root(vec![1]), literal("chain", vec![2], false)];
        for i in 0..len {
            let last = i + 1 == len;
            let next = if last { vec![] } else { vec![(i + 3) as i32] };
            nodes.push(literal("a", next, last));
        }
        from_packet(&Commands { nodes, root: 0 }, &Dispatcher::new())
    }

    #[test]
    fn a_usage_line_stops_down_a_long_chain() {
        let usage = |d: &Dispatcher| d.smart_usage(0, 0).remove(0).1;
        assert_eq!(usage(&chain(3)), "chain a a a");
        // Brigadier recursed once per node: 300,000 of them overflowed a stack of this size,
        // and joined each level's text to the rest, quadratic in the length.
        let long = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || usage(&chain(300_000)))
            .unwrap()
            .join()
            .unwrap();
        let expected = format!("chain{} ...", " a".repeat(crate::MAX_USAGE_CHAIN - 1));
        assert_eq!(long, expected);
    }

    /// `levels` levels of two word arguments, each leading to both of the next level.
    fn shared_levels(levels: usize) -> Dispatcher {
        let mut nodes = vec![root(vec![1]), literal("p", vec![2, 3], false)];
        for level in 0..levels {
            let last = level + 1 == levels;
            let next = if last {
                vec![]
            } else {
                let first = (2 * level + 4) as i32;
                vec![first, first + 1]
            };
            for name in ["x", "y"] {
                let mut node = argument(name, "brigadier:string", vec![0], last);
                node.children = next.clone();
                nodes.push(node);
            }
        }
        from_packet(&Commands { nodes, root: 0 }, &Dispatcher::new())
    }

    #[test]
    fn a_parse_stops_after_a_bounded_number_of_tries() {
        let reg = crate::Registries::default();
        let parse = |levels: usize| {
            let input = format!("p{}", " w".repeat(levels));
            let (parse, visits) = shared_levels(levels).parse_counted(&input, 0, &reg);
            (parse.is_valid(), visits)
        };
        // Every branch is tried: `p` and 2 + 4 + … + 2^levels arguments, each looked at once
        // by its parent's selection and once tried.
        assert_eq!(parse(10), (true, 2 * ((1 << 11) - 1)));
        assert_eq!(parse(14), (true, 2 * ((1 << 15) - 1)));
        // 2^41 tries without the budget; past it the command does not parse.
        let (valid, visits) = parse(40);
        assert!(!valid);
        assert!(visits <= crate::MAX_PARSE_VISITS + 64, "{visits}");
    }

    #[test]
    fn looking_at_children_counts_against_the_parse_budget() {
        // `p` has `wide` word arguments that all lead to one shared argument with `wide`
        // literal children. `p a b missing` reaches the shared argument once per branch, and
        // each time looks at all of its literals to find none that matches, so the tries alone
        // stay near 2 * `wide` while the looking is `wide` squared.
        let wide = 1_000;
        let shared = wide + 2;
        let mut nodes = vec![
            root(vec![1]),
            literal("p", (2..shared as i32).collect(), false),
        ];
        for i in 0..wide {
            let mut node = argument(&format!("w{i}"), "brigadier:string", vec![0], false);
            node.children = vec![shared as i32];
            nodes.push(node);
        }
        let first_literal = shared as i32 + 1;
        let mut middle = argument("s", "brigadier:string", vec![0], false);
        middle.children = (first_literal..first_literal + wide as i32).collect();
        nodes.push(middle);
        for i in 0..wide {
            nodes.push(literal(&format!("l{i}"), vec![], true));
        }
        let tree = from_packet(&Commands { nodes, root: 0 }, &Dispatcher::new());
        let reg = crate::Registries::default();
        let (parse, visits) = tree.parse_counted("p a b missing", 0, &reg);
        assert!(!parse.is_valid());
        assert!(visits > crate::MAX_PARSE_VISITS, "{visits}");
        assert!(visits <= crate::MAX_PARSE_VISITS + wide, "{visits}");
    }

    #[test]
    fn argument_nodes_round_trip() {
        let p = packet();
        let mut w = Writer::new();
        Commands::write(&p, &mut w);
        let back = Commands::read(&mut Reader::new(&w.data)).unwrap();
        assert_eq!(back, p);
    }

    /// What a client signs (SignableCommand.of over the server's tree): the
    /// message arguments of vanilla's /msg and of a command the client does
    /// not know, and nothing for a command without one.
    #[test]
    fn signable_arguments_of_a_server_tree() {
        let mut shout = argument("text", "minecraft:message", vec![], true);
        shout.suggestions = None;
        let mut targets = argument("targets", "minecraft:entity", vec![0], false);
        targets.children = vec![2];
        let packet = Commands {
            nodes: vec![
                literal("msg", vec![1], false),
                targets,
                argument("message", "minecraft:message", vec![], true),
                literal("shout", vec![4], false),
                shout,
                literal("spawn", vec![], true),
                CommandNode {
                    kind: 0,
                    executable: false,
                    restricted: false,
                    children: vec![0, 3, 5],
                    redirect: None,
                    name: String::new(),
                    parser: None,
                    suggestions: None,
                },
            ],
            root: 6,
        };
        let d = from_packet(&packet, super::super::vanilla::dispatcher());
        let reg = crate::Registries::default();
        let signable = |command: &str| d.parse(command, &reg).signable_arguments(&d);
        assert_eq!(
            signable("msg Steve hi there @a"),
            vec![("message".to_owned(), "hi there @a".to_owned())]
        );
        assert_eq!(
            signable("shout hello"),
            vec![("text".to_owned(), "hello".to_owned())]
        );
        assert!(signable("spawn").is_empty());
        assert!(signable("unknown words").is_empty());
    }

    #[test]
    fn server_tree_becomes_a_dispatcher() {
        let local = super::super::vanilla::dispatcher();
        let d = from_packet(&packet(), local);
        assert!(matches!(d.nodes[0].kind, NodeKind::Root));
        let warp = d.find("warp").expect("warp");
        let count = d.nodes[warp].children[0];
        match &d.nodes[count].kind {
            NodeKind::Argument {
                ty: ArgType::Integer { min, max },
                ..
            } => assert_eq!((*min, *max), (1, 64)),
            other => panic!("count is {other:?}"),
        }
        assert_eq!(d.nodes[count].command, Some(SERVER_COMMAND));
        // `give <targets>` is vanilla's: it keeps the client's type.
        let give = d.find("give").expect("give");
        let targets = d.nodes[give].children[0];
        assert!(matches!(
            d.nodes[targets].kind,
            NodeKind::Argument {
                ty: ArgType::Entity {
                    single: false,
                    players: true
                },
                ..
            }
        ));
    }

    #[test]
    fn a_shared_node_still_borrows_from_its_vanilla_parent() {
        // `targets` is shared: reached first under the unknown `warp`, then
        // under vanilla `give`, whose local node lends players-only. The
        // root also lists `warp` twice; the duplicate child collapses.
        let tree = Commands {
            nodes: vec![
                literal("warp", vec![2], false),
                literal("give", vec![2], false),
                argument("targets", "minecraft:entity", vec![0], true),
                root(vec![0, 0, 1]),
            ],
            root: 3,
        };
        let d = from_packet(&tree, super::super::vanilla::dispatcher());
        assert_eq!(d.nodes[0].children.len(), 2);
        let give = d.find("give").expect("give");
        let targets = d.nodes[give].children[0];
        assert!(matches!(
            d.nodes[targets].kind,
            NodeKind::Argument {
                ty: ArgType::Entity {
                    single: false,
                    players: true
                },
                ..
            }
        ));
    }

    #[test]
    fn same_named_children_merge_as_add_child_merges_them() {
        // One command listed in two entries: the first `warp` has `a`, the
        // second runs itself and has `b`, and each has an `x` with its own
        // leaf. Brigadier keys children by name, so the tree has one
        // `warp` (executable, from the second entry) with `a`, `b` and one
        // merged `x` holding both leaves — not two `warp`s usage repeats
        // and parses re-try.
        let tree = Commands {
            nodes: vec![
                literal("warp", vec![2, 4], false),
                literal("warp", vec![3, 6], true),
                literal("a", Vec::new(), true),
                literal("b", Vec::new(), true),
                literal("x", vec![5], false),
                literal("p", Vec::new(), true),
                literal("x", vec![7], false),
                literal("q", Vec::new(), true),
                // The duplicate entry stays reachable where else it is
                // listed: merging must not empty it.
                literal("other", vec![1], false),
                root(vec![0, 1, 8]),
            ],
            root: 9,
        };
        let d = from_packet(&tree, &Dispatcher::new());
        assert_eq!(d.nodes[0].children.len(), 2, "one warp, one other");
        let warp = d.find("warp").expect("warp");
        assert_eq!(d.nodes[warp].command, Some(SERVER_COMMAND));
        assert_eq!(d.nodes[warp].children.len(), 3, "a, b and one x");
        let reg = crate::Registries::default();
        for command in ["warp", "warp a", "warp b", "warp x p", "warp x q", "other warp b"] {
            assert!(d.parse(command, &reg).is_valid(), "{command}");
        }
        assert!(!d.parse("warp x", &reg).is_valid());
    }

    #[test]
    fn a_literal_and_argument_of_one_name_merge_to_the_first() {
        // Children are keyed by name alone: the argument `go` behind the
        // literal `go` is merged away (its command taken), not tried as a
        // second branch.
        let tree = Commands {
            nodes: vec![
                literal("go", Vec::new(), false),
                argument("go", "brigadier:string", vec![0], true),
                root(vec![0, 1]),
            ],
            root: 2,
        };
        let d = from_packet(&tree, &Dispatcher::new());
        assert_eq!(d.nodes[0].children.len(), 1);
        let reg = crate::Registries::default();
        assert!(d.parse("go", &reg).is_valid(), "the merged command runs");
        assert!(!d.parse("go somewhere", &reg).is_valid());
    }

    #[test]
    fn a_redirect_only_subtree_still_borrows_from_the_local_tree() {
        // `msg` is not listed under the root: it and its arguments are
        // reachable only through the `tell` alias redirect. The packet's
        // entity properties say any entity; vanilla `msg <targets>` is
        // players-only, which only the local match lends.
        let mut tell = literal("tell", Vec::new(), false);
        tell.redirect = Some(1);
        let mut targets = argument("targets", "minecraft:entity", vec![0], false);
        targets.children = vec![3];
        let tree = Commands {
            nodes: vec![
                tell,
                literal("msg", vec![2], false),
                targets,
                argument("message", "minecraft:message", Vec::new(), true),
                root(vec![0]),
            ],
            root: 4,
        };
        let d = from_packet(&tree, super::super::vanilla::dispatcher());
        let tell = d.find("tell").expect("tell");
        let msg = d.nodes[tell].redirect.expect("tell redirects to msg");
        let targets = d.nodes[msg].children[0];
        assert!(matches!(
            d.nodes[targets].kind,
            NodeKind::Argument {
                ty: ArgType::Entity {
                    single: false,
                    players: true
                },
                ..
            }
        ));
        let reg = crate::Registries::default();
        assert!(d.parse("tell Steve hi there", &reg).is_valid());

        // The same subtree behind an alias the local tree does not know
        // borrows nothing: the parser's properties stand.
        let mut warp = literal("warp", Vec::new(), false);
        warp.redirect = Some(1);
        let tree = Commands {
            nodes: vec![
                warp,
                literal("msg", vec![2], false),
                argument("targets", "minecraft:entity", vec![0], true),
                root(vec![0]),
            ],
            root: 3,
        };
        let d = from_packet(&tree, super::super::vanilla::dispatcher());
        let warp = d.find("warp").expect("warp");
        let msg = d.nodes[warp].redirect.expect("warp redirects to msg");
        let targets = d.nodes[msg].children[0];
        assert!(matches!(
            d.nodes[targets].kind,
            NodeKind::Argument {
                ty: ArgType::Entity {
                    single: false,
                    players: false
                },
                ..
            }
        ));
    }

    #[test]
    fn a_flattened_alias_continues_at_the_local_redirect_target() {
        // The server flattened `tell` into direct children where the local
        // `tell` redirects to `msg`; the arguments still borrow `msg`'s.
        let mut targets = argument("targets", "minecraft:entity", vec![0], false);
        targets.children = vec![2];
        let tree = Commands {
            nodes: vec![
                literal("tell", vec![1], false),
                targets,
                argument("message", "minecraft:message", Vec::new(), true),
                root(vec![0]),
            ],
            root: 3,
        };
        let d = from_packet(&tree, super::super::vanilla::dispatcher());
        let tell = d.find("tell").expect("tell");
        let targets = d.nodes[tell].children[0];
        assert!(matches!(
            d.nodes[targets].kind,
            NodeKind::Argument {
                ty: ArgType::Entity {
                    single: false,
                    players: true
                },
                ..
            }
        ));
    }

    #[test]
    fn redirect_cycles_terminate() {
        // `a` and `b` redirect to each other (and `a` to itself through
        // `b`): building the dispatcher must finish, matched or not.
        let mut a = literal("a", Vec::new(), false);
        a.redirect = Some(1);
        let mut b = literal("b", Vec::new(), false);
        b.redirect = Some(0);
        let tree = Commands {
            nodes: vec![a, b, root(vec![0])],
            root: 2,
        };
        let d = from_packet(&tree, super::super::vanilla::dispatcher());
        assert_eq!(d.nodes.len(), 3);
        assert!(d.find("a").is_some());
    }

    #[test]
    fn a_server_resource_location_is_a_free_identifier() {
        // Unmatched (mod) node: parser minecraft:resource_location must
        // become ArgType::Identifier, parsing to canonical Arg::Str —
        // not Id("none")/Arg::Resource.
        let tree = Commands {
            nodes: vec![
                literal("probe", vec![1], false),
                argument("value", "minecraft:resource_location", vec![], true),
                root(vec![0]),
            ],
            root: 2,
        };
        let d = from_packet(&tree, &Dispatcher::new());
        let probe = d.find("probe").expect("probe");
        let value = d.nodes[probe].children[0];
        assert!(matches!(
            d.nodes[value].kind,
            NodeKind::Argument {
                ty: ArgType::Identifier,
                ..
            }
        ));
        let reg = crate::Registries::default();
        let (context, _) = d
            .parse("probe custom:path/thing", &reg)
            .executable()
            .unwrap();
        assert_eq!(
            context.get("value"),
            Some(&crate::Arg::Str("custom:path/thing".into()))
        );
        // Bare path canonicalises to the minecraft namespace.
        let (context, _) = d.parse("probe thing", &reg).executable().unwrap();
        assert_eq!(
            context.get("value"),
            Some(&crate::Arg::Str("minecraft:thing".into()))
        );
        assert!(!d.parse("probe ns:Upper", &reg).is_valid());
    }

    #[test]
    fn an_explicit_provider_the_client_cannot_run_borrows_nothing() {
        // `summon <entity>` locally suggests summonable entities. A server
        // tree naming its own provider for that node — a vanilla one with
        // no variant here, or a mod's unknown id — keeps that provider
        // (demoted to no candidates), never the local node's list. Only a
        // node sent with no provider borrows the local one.
        let entity = |suggestions: Option<&str>| {
            let mut w = Writer::new();
            w.string("minecraft:entity_type");
            let mut e = argument("entity", "minecraft:resource", w.data, true);
            e.suggestions = suggestions.map(str::to_owned);
            e
        };
        let suggests_of = |suggestions: Option<&str>| {
            let tree = Commands {
                nodes: vec![
                    literal("summon", vec![1], false),
                    entity(suggestions),
                    root(vec![0]),
                ],
                root: 2,
            };
            let d = from_packet(&tree, super::super::vanilla::dispatcher());
            let summon = d.find("summon").expect("summon");
            d.nodes[d.nodes[summon].children[0]].suggests.clone()
        };
        assert_eq!(
            suggests_of(None),
            Some(Suggests::SummonableEntities),
            "no provider sent: the local node lends its own"
        );
        for explicit in [
            "minecraft:all_recipes",
            "minecraft:available_sounds",
            "examplemod:custom_provider",
        ] {
            assert_eq!(
                suggests_of(Some(explicit)),
                Some(Suggests::Nothing),
                "{explicit} must not borrow summonable entities"
            );
        }
        assert_eq!(
            suggests_of(Some("minecraft:ask_server")),
            Some(Suggests::AskServer)
        );
    }

    #[test]
    fn advertised_merge_dedups_and_keeps_plugin_permission() {
        let def = |name: &str, permission: u8, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        let merged = merge_advertised_commands(
            &[
                def("plugins", 1, &["pl"]),
                def("give", 1, &[]),
                def("me", 0, &[]),
            ],
            &[
                // Management /plugins replaces the built-in in place,
                // never downgrading its op gate.
                def("plugins", 0, &["pl"]),
                // A plugin command never shadows a built-in.
                def("give", 0, &["g"]),
                def("hello", 0, &["hi"]),
                // Duplicate of the kept hello, carrying its alias too:
                // dispatch reaches the kept entry first, so `hi` stays.
                def("HELLO", 0, &["hi"]),
                def("/Warp", 9, &[]),
                // `g` is the dropped plugin /give's alias: dispatch
                // still resolves it there, so kit must not claim it.
                def("kit", 0, &["give", "pl", "kit", "g", "k", "K"]),
                // A dropped duplicate's new alias stays reserved too.
                def("warp", 0, &["w"]),
                def("home", 0, &["w", "h"]),
                def("  ", 0, &[]),
                def("/", 0, &[]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["plugins", "give", "me", "hello", "warp", "kit", "home"]
        );
        // Kept indices count through base then extra: /plugins is the
        // extra (management) def at the built-in's position.
        assert_eq!(merged[0].index, 3);
        assert_eq!(merged[0].permission, 1);
        assert_eq!(merged[0].aliases, vec!["pl".to_string()]);
        assert_eq!(merged[1].index, 1);
        assert!(merged[1].aliases.is_empty());
        // Everyone-level stays 0, out-of-range clamps to 4, colliding
        // aliases (command name, earlier alias, own name, case twin) drop.
        assert_eq!(merged[3].permission, 0);
        assert_eq!(merged[3].aliases, vec!["hi".to_string()]);
        assert_eq!(merged[4].permission, 4);
        assert_eq!(merged[5].aliases, vec!["k".to_string()]);
        assert_eq!(merged[6].aliases, vec!["h".to_string()]);

        // A /plugins replacement that does not carry `pl` still
        // reserves it: the server intercepts `pl` with the management
        // command, so no later command may advertise it.
        let merged = merge_advertised_commands(
            &[def("plugins", 1, &["pl"])],
            &[def("plugins", 1, &[]), def("kit", 0, &["pl", "k"])],
        );
        assert_eq!(merged.len(), 2);
        assert!(merged[0].aliases.is_empty());
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);

        // Plugin dispatch runs before the built-in handler, so alias
        // ownership follows it: a dropped plugin `/give` alias `g`
        // stays reserved even though the kept built-in carries `g`
        // too (typing `g` runs the plugin command), and a kept
        // plugin alias claims `gm` ahead of the built-in carrying it.
        // `pl` as a name, and `pl`/`plugins` as another command's
        // aliases, are intercepted and never advertised.
        let merged = merge_advertised_commands(
            &[def("gamemode", 1, &["gm"]), def("give", 1, &["g"])],
            &[
                def("give", 0, &["g"]),
                def("kit", 0, &["gm"]),
                def("pl", 0, &[]),
                def("other", 0, &["pl", "plugins", "o"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["gamemode", "give", "kit", "other"]);
        assert!(merged[0].aliases.is_empty(), "kit claimed gm first");
        assert!(merged[1].aliases.is_empty(), "dropped plugin g reserved");
        assert_eq!(merged[2].aliases, vec!["gm".to_string()]);
        assert_eq!(merged[3].aliases, vec!["o".to_string()]);

        // The intercepted `plugins` gate floors at 1 whichever table
        // supplied the def, even with no counterpart to replace.
        for merged in [
            merge_advertised_commands(&[def("plugins", 0, &["pl"])], &[]),
            merge_advertised_commands(&[], &[def("plugins", 0, &["pl"])]),
        ] {
            assert_eq!(merged.len(), 1);
            assert_eq!(merged[0].permission, 1);
            assert_eq!(merged[0].aliases, vec!["pl".to_string()]);
        }

        // The intercept recognises exactly `plugins`/`pl`, so the
        // `plugins` entry carries no other alias whichever table
        // supplied it; a stripped alias stays free for a real
        // plugin command dispatch does resolve it to.
        for merged in [
            merge_advertised_commands(
                &[def("plugins", 1, &["pl", "plug", "mgmt"])],
                &[def("kit", 0, &["plug", "k"])],
            ),
            merge_advertised_commands(
                &[def("plugins", 1, &["pl"])],
                &[
                    def("plugins", 1, &["pl", "plug", "mgmt"]),
                    def("kit", 0, &["plug", "k"]),
                ],
            ),
        ] {
            let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
            assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
            assert_eq!(
                by_name("kit").aliases,
                vec!["plug".to_string(), "k".to_string()]
            );
        }

        // Extra against extra, dispatch order decides the alias:
        // `find_command` takes the first extra matching by name or
        // alias, so a kept extra listed before a dropped def
        // carrying the same alias is what typing it runs, and keeps
        // advertising it; listed after, the dropped def runs and
        // the alias stays reserved. A dropped def's `pl` never
        // strips the intercepted alias from the `plugins` entry.
        let merged = merge_advertised_commands(
            &[def("give", 1, &[]), def("plugins", 1, &["pl"])],
            &[def("hello", 0, &["hi"]), def("give", 0, &["hi", "pl"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("hello").aliases, vec!["hi".to_string()]);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        let merged = merge_advertised_commands(
            &[def("give", 1, &[])],
            &[def("give", 0, &["hi"]), def("hello", 0, &["hi"])],
        );
        let hello = merged.iter().find(|d| d.name == "hello").unwrap();
        assert!(hello.aliases.is_empty(), "dropped give runs on hi");

        // Non-canonical names/aliases dispatch can never reach as one
        // head word are not advertised; the dropped def's canonical
        // alias stays reserved and its non-canonical one reserves
        // nothing. `?` as an extra def *name* is likewise dropped
        // (it is help's alias, not a command), its alias staying
        // reserved like any dropped def's — and the `?` head itself
        // stays reserved too, since dispatch would run that def for
        // it, so help does not advertise it.
        let merged = merge_advertised_commands(
            &[def("help", 0, &["?"])],
            &[
                def("my cmd", 0, &["mc", "ns:mc"]),
                def("ns:warp", 0, &[]),
                def("/ /warp", 0, &[]),
                def("?", 0, &["qq"]),
                def("kit", 0, &["mc", "ns:mc", "qq", "k"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["help", "kit"]);
        assert!(merged[0].aliases.is_empty(), "dropped ? def runs on ?");
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);

        // Only one leading slash is the typed prefix, and `?`
        // belongs to built-in help alone: neither `//warp`/`/ warp`
        // nor a plugin `?` alias is advertised — and the kept
        // plugin carrying `?` is what typing it runs, so help
        // does not advertise the head either.
        let merged = merge_advertised_commands(
            &[def("help", 0, &["?"])],
            &[
                def("//warp", 0, &[]),
                def("/ warp", 0, &[]),
                def("kit", 0, &["?", "k"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["help", "kit"]);
        assert!(merged[0].aliases.is_empty(), "kept kit runs on ?");
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);

        // Registration caps a command at 16 aliases: a def past
        // the cap advertises only the first 16, and the rest stay
        // claimed so a later command cannot advertise an alias
        // dispatch may still resolve to the capped def.
        let many: Vec<String> = (0..20).map(|i| format!("a{i}")).collect();
        let merged = merge_advertised_commands(
            &[],
            &[
                AdvertisedCommand {
                    name: "kit".into(),
                    permission: 0,
                    aliases: many,
                },
                def("home", 0, &["a19", "h"]),
            ],
        );
        assert_eq!(merged[0].aliases.len(), 16);
        assert_eq!(merged[0].aliases[15], "a15");
        assert_eq!(merged[1].aliases, vec!["h".to_string()]);

        // Dispatch takes the first extra matching by name or alias,
        // so an extra named what an earlier extra carries as an
        // alias never runs under its own name: it is dropped as
        // shadowed (its aliases reserved like any dropped def's)
        // and the earlier carrier advertises the head word. The
        // shadowing alias counts even on a def dropped for
        // shadowing a built-in, since dispatch still reaches it.
        let merged = merge_advertised_commands(
            &[def("give", 1, &[])],
            &[
                def("kit", 0, &["warp"]),
                def("warp", 0, &["w2"]),
                def("home", 0, &["w2", "h"]),
                def("give", 0, &["spawn"]),
                def("spawn", 0, &["s"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["give", "kit", "home"]);
        assert_eq!(merged[1].aliases, vec!["warp".to_string()]);
        assert_eq!(merged[2].aliases, vec!["h".to_string()]);

        // A dropped synthetic/intercepted extra def reserves none
        // of its aliases: they dispatch nowhere, so a duplicate
        // `plugins` def and a `pl` def carrying `teleport` must
        // not strip `tp`'s own alias from the advertised table.
        let merged = merge_advertised_commands(
            &[def("tp", 1, &["teleport"])],
            &[
                def("plugins", 1, &["pl", "teleport"]),
                def("plugins", 1, &["pl", "teleport"]),
                def("pl", 0, &["teleport"]),
                def("kit", 0, &["warp"]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["warp".to_string()]);

        // A built-in dropped as unreachable reserves no alias a
        // kept built-in carries: an intercepted `pl` def's
        // `teleport` resolves through the canonical map to `tp`,
        // never through the dropped def, so `tp` keeps
        // advertising its own alias. `plug`/`hm` sit outside the
        // canonical table, so the handler's by-name lookup never
        // resolves them to `warp`/`home` either: not advertised,
        // reservation or not (see the block below).
        let merged = merge_advertised_commands(
            &[
                def("plugins", 1, &["plug"]),
                def("warp", 0, &["plug"]),
                def("tp", 1, &["teleport"]),
                def("pl", 0, &["teleport"]),
                def("my cmd", 0, &["hm"]),
                def("home", 0, &["hm"]),
            ],
            &[def("plugins", 1, &["pl"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert!(by_name("warp").aliases.is_empty(), "plug runs nothing");
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);
        assert!(by_name("home").aliases.is_empty(), "hm runs nothing");

        // A built-in alias outside the canonical table is not
        // advertised — typing it canonicalises to itself and the
        // by-name lookup finds no def — and stripping it claims
        // nothing, so a plugin def carrying the same alias still
        // advertises it (`find_command` matches any alias). The
        // owner's own canonical aliases stay.
        let merged = merge_advertised_commands(
            &[
                def("warp", 0, &["plug"]),
                def("give", 1, &["g"]),
                def("msg", 0, &["tell", "w"]),
            ],
            &[def("kit", 0, &["plug", "k"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("warp").aliases.is_empty(), "plug runs nothing");
        assert!(by_name("give").aliases.is_empty(), "g runs nothing");
        assert_eq!(
            by_name("msg").aliases,
            vec!["tell".to_string(), "w".to_string()]
        );
        assert_eq!(
            by_name("kit").aliases,
            vec!["plug".to_string(), "k".to_string()]
        );

        // A plugin alias shadows a built-in name in dispatch
        // (plugin dispatch runs first), so the built-in entry is
        // dropped and the carrier advertises the head: `me` runs
        // kit, `msg` runs the dropped plugin give, and neither
        // built-in's overloads are offered for those heads. The
        // dropped msg's `tell` alias still yields to a kept extra
        // carrying it, which is what typing `tell` runs.
        let merged = merge_advertised_commands(
            &[
                def("me", 0, &[]),
                def("msg", 0, &["tell", "w"]),
                def("give", 1, &[]),
            ],
            &[
                def("kit", 0, &["me"]),
                def("give", 0, &["msg"]),
                def("home", 0, &["tell"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["give", "kit", "home"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("kit").aliases, vec!["me".to_string()]);
        assert_eq!(by_name("home").aliases, vec!["tell".to_string()]);
        assert!(by_name("give").aliases.is_empty());

        // The first extra matching the head decides: an alias
        // carrier listed before a same-named plugin shadows the
        // built-in (and the plugin, as above), while the
        // duplicate-name-first case keeps the built-in entry.
        let merged = merge_advertised_commands(
            &[def("give", 1, &[])],
            &[def("kit", 0, &["give"]), def("give", 0, &["g"])],
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "kit");
        assert_eq!(merged[0].aliases, vec!["give".to_string()]);

        // The built-in handler canonicalises the typed head
        // (`tell`/`w` -> `msg`, `teleport` -> `tp`, `experience`
        // -> `xp`) before lookup, so a built-in def named such a
        // head is unreachable and dropped, only the owner def
        // advertises the head as an alias (a non-owner carrier
        // listed first is stripped without claiming it), and a
        // dropped duplicate built-in listing the head never
        // reserves it against the owner. An extra def named the
        // head still runs — plugin dispatch comes first — and
        // claims the head ahead of the owner.
        let merged = merge_advertised_commands(
            &[
                def("warp", 0, &["tell"]),
                def("msg", 0, &["tell", "w"]),
                def("tell", 0, &["t2"]),
                def("experience", 1, &[]),
                def("xp", 1, &["experience"]),
                def("home", 0, &[]),
                def("home", 0, &["teleport"]),
                def("tp", 1, &["teleport"]),
            ],
            &[def("w", 0, &[])],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["warp", "msg", "xp", "home", "tp", "w"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("warp").aliases.is_empty(), "tell runs msg, not warp");
        assert_eq!(by_name("msg").aliases, vec!["tell".to_string()]);
        assert_eq!(by_name("xp").aliases, vec!["experience".to_string()]);
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);

        // Unicode lowercasing maps the Kelvin sign (U+212A) to
        // `k`: a def named/aliased with it is non-canonical and
        // dispatch can never reach it, so it must not normalise
        // into an advertised `kit`/`k` head (nor reserve `k`
        // against the real kit) — ASCII-only lowercasing keeps
        // it non-ASCII and dropped/stripped.
        let merged = merge_advertised_commands(
            &[],
            &[
                def("\u{212A}it", 0, &["\u{212A}"]),
                def("warp", 0, &["\u{212A}"]),
                def("kit", 0, &["k"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["warp", "kit"]);
        assert_eq!(merged[1].index, 2, "the real kit, not the Kelvin def");
        assert!(merged[0].aliases.is_empty(), "Kelvin alias not advertised as k");
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);
    }

    #[test]
    fn advertised_merge_alias_cap_keeps_shadowed_and_owned_heads() {
        let def = |name: &str, aliases: Vec<String>| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases,
        };
        // `kit` carries 18 aliases: its `me` alias shadows the
        // built-in and its `warp` alias shadows the later extra,
        // so both defs are dropped in reliance on `kit`
        // advertising those heads. Taking the first 16 aliases
        // in list order advertised neither head, leaving no
        // entry for a head dispatch runs as `kit`.
        let mut kit_aliases: Vec<String> = (0..16).map(|i| format!("a{i}")).collect();
        kit_aliases.push("me".into());
        kit_aliases.push("warp".into());
        let merged = merge_advertised_commands(
            &[def("me", Vec::new())],
            &[def("kit", kit_aliases), def("warp", Vec::new())],
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "kit");
        assert_eq!(merged[0].aliases.len(), 16);
        let mut expected: Vec<String> = (0..14).map(|i| format!("a{i}")).collect();
        expected.push("me".into());
        expected.push("warp".into());
        assert_eq!(merged[0].aliases, expected);

        // The same reliance holds for a canonical alias head:
        // `tell` is stripped from the non-owner `warp` because
        // `msg` owns it. A built-in's plain aliases are dead
        // heads (the handler canonicalises, then looks up by
        // name), so however many precede it, `msg` advertises
        // exactly its owned head.
        let mut msg_aliases: Vec<String> = (0..16).map(|i| format!("a{i}")).collect();
        msg_aliases.push("tell".into());
        let merged = merge_advertised_commands(
            &[def("msg", msg_aliases), def("warp", vec!["tell".into()])],
            &[],
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].aliases, vec!["tell".to_string()]);
        assert!(merged[1].aliases.is_empty(), "tell runs msg, not warp");

        // The same reliance holds when an extra carrier claims a
        // canonical alias head ahead of its owner: plugin dispatch
        // runs first, so `tell` runs `kit` and `msg`'s own `tell`
        // alias is stripped because `kit` claimed the head. Past
        // the cap `kit` must keep `tell` ahead of its plain
        // aliases, or no entry advertises a head dispatch runs
        // as `kit` (`msg` keeps only `w`, which nobody claimed).
        let mut kit_aliases: Vec<String> = (0..16).map(|i| format!("a{i}")).collect();
        kit_aliases.push("tell".into());
        let merged = merge_advertised_commands(
            &[def("msg", vec!["tell".into(), "w".into()])],
            &[def("kit", kit_aliases)],
        );
        assert_eq!(merged.len(), 2);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("kit").aliases.len(), 16);
        assert_eq!(by_name("kit").aliases[15], "tell");
        assert!(!by_name("kit").aliases.contains(&"a15".to_string()));
        assert_eq!(by_name("msg").aliases, vec!["w".to_string()]);

        // More than 16 prioritised heads: every built-in below
        // is dropped in reliance on `kit` advertising its name
        // as an alias, so the cap must grow to fit all 17 heads
        // (only the plain alias past them is capped) — capping
        // the prioritised heads at 16 left the last head with
        // no entry advertising it, though dispatch runs `kit`.
        let shadowed: Vec<String> = (0..17).map(|i| format!("cmd{i}")).collect();
        let base: Vec<AdvertisedCommand> =
            shadowed.iter().map(|n| def(n, Vec::new())).collect();
        let mut kit_aliases = shadowed.clone();
        kit_aliases.push("plain".into());
        let merged = merge_advertised_commands(&base, &[def("kit", kit_aliases)]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].aliases, shadowed);
    }

    #[test]
    fn advertised_merge_alias_cap_bounds_plain_alias_storage() {
        let def = |name: &str, aliases: Vec<String>| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases,
        };
        // Only the first 16 plain aliases are stored for the cap
        // (a bypassed def's unbounded plain list must not be
        // cloned whole on every join/reload), but a prioritised
        // head past them is still kept, and a plain alias past
        // the cap stays claimed: `home` must not advertise
        // `a150`, which dispatch resolves to `kit`.
        let mut kit_aliases: Vec<String> = (0..200).map(|i| format!("a{i}")).collect();
        kit_aliases.push("tell".into());
        let merged = merge_advertised_commands(
            &[def("msg", vec!["tell".into(), "w".into()])],
            &[
                def("kit", kit_aliases),
                def("home", vec!["a150".into(), "tell".into(), "h".into()]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        let mut expected: Vec<String> = (0..15).map(|i| format!("a{i}")).collect();
        expected.push("tell".into());
        assert_eq!(by_name("kit").aliases, expected);
        assert_eq!(by_name("msg").aliases, vec!["w".to_string()]);
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);

        // More prioritised heads than the cap, all past a long
        // plain list: every shadowed head survives, no plain
        // alias does, and the plain aliases stay claimed.
        let shadowed: Vec<String> = (0..20).map(|i| format!("cmd{i}")).collect();
        let base: Vec<AdvertisedCommand> =
            shadowed.iter().map(|n| def(n, Vec::new())).collect();
        let mut kit_aliases: Vec<String> = (0..100).map(|i| format!("a{i}")).collect();
        kit_aliases.extend(shadowed.iter().cloned());
        kit_aliases.push("zz".into());
        let merged = merge_advertised_commands(
            &base,
            &[
                def("kit", kit_aliases),
                def("home", vec!["a50".into(), "zz".into(), "h".into()]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(by_name("kit").aliases, shadowed);
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);
    }

    #[test]
    fn advertised_merge_alias_cap_interleaved_heads_keep_order_and_claims() {
        let def = |name: &str, aliases: Vec<String>| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases,
        };
        // Prioritised heads interleaved with plain aliases:
        // `me` shadows the built-in and `warp` shadows the later
        // extra, so both survive the cap, plain aliases fill the
        // other 14 slots in list order (before and after each
        // head), and a plain alias past the allowance (`a15`)
        // stays claimed, so `home` must not advertise it.
        let mut kit_aliases: Vec<String> = (0..10).map(|i| format!("a{i}")).collect();
        kit_aliases.push("me".into());
        kit_aliases.extend((10..20).map(|i| format!("a{i}")));
        kit_aliases.push("warp".into());
        kit_aliases.push("a20".into());
        let merged = merge_advertised_commands(
            &[def("me", Vec::new())],
            &[
                def("kit", kit_aliases),
                def("warp", Vec::new()),
                def("home", vec!["a15".into(), "h".into()]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        let mut expected: Vec<String> = (0..10).map(|i| format!("a{i}")).collect();
        expected.push("me".into());
        expected.extend((10..14).map(|i| format!("a{i}")));
        expected.push("warp".into());
        assert_eq!(by_name("kit").aliases, expected);
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);
        assert!(merged.iter().all(|d| d.name != "me" && d.name != "warp"));
    }

    #[test]
    fn advertised_merge_borrowed_aliases_keep_their_reservations() {
        let def = |name: &str, permission: u8, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        let merged = merge_advertised_commands(
            &[
                def("plugins", 1, &["pl"]),
                def("tp", 1, &["teleport"]),
                def("me", 0, &[]),
            ],
            &[
                // Replaces the built-in; its non-`pl` alias is stripped
                // without claiming the head.
                def("plugins", 0, &["pl", "teleport"]),
                // `/ME` normalises to the built-in head it shadows in
                // dispatch, and `warp` shadows the later extra def.
                def("kit", 0, &["/ME", "warp"]),
                def("warp", 0, &["w2"]),
                // `w2` stays reserved for the dropped warp; `teleport`
                // is claimed ahead of its built-in owner.
                def("home", 0, &["w2", "h", "teleport"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "tp", "kit", "home"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").permission, 1);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert!(by_name("tp").aliases.is_empty(), "home claimed teleport");
        assert_eq!(
            by_name("kit").aliases,
            vec!["me".to_string(), "warp".to_string()]
        );
        assert_eq!(
            by_name("home").aliases,
            vec!["h".to_string(), "teleport".to_string()]
        );
    }

    #[test]
    fn advertised_merge_alias_name_collision_uses_the_kept_table() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // The alias pass reuses the first pass's name index as its
        // kept-name set instead of cloning every kept name into a
        // fresh set, so a built-in dropped as shadowed must leave
        // that set: `me` runs `kit` and is advertised on it, while
        // `give` is still a kept command name (the same-named
        // plugin def matches it first, so the built-in stays) and
        // no alias may claim it.
        let merged = merge_advertised_commands(
            &[def("me", &[]), def("give", &[])],
            &[def("give", &["g"]), def("kit", &["me", "give", "k"])],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["give", "kit"]);
        assert_eq!(
            merged[1].aliases,
            vec!["me".to_string(), "k".to_string()],
            "shadowed me is claimable, kept give is not"
        );
        // The duplicate-name-first case keeps the built-in, so its
        // name stays in the set and the same alias is stripped.
        let merged = merge_advertised_commands(
            &[def("give", &[])],
            &[def("give", &["g"]), def("kit", &["give", "k"])],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["give", "kit"]);
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);
    }

    #[test]
    fn advertised_merge_noncanonical_aliases_stay_out_of_the_alias_indexes() {
        let def = |name: &str, aliases: Vec<String>| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases,
        };
        // Only a canonical alias can shadow a later extra or
        // reserve a head, so the alias indexes skip the rest
        // instead of cloning them on every join/reload: `kit`'s
        // non-canonical and over-long aliases shadow neither
        // `warp` nor anything else, while its canonical `spawn`
        // alias still shadows the later `spawn` def, and the
        // dropped plugin `give`'s canonical `hi` alias still
        // reserves the head against `hello`. The `?` carrier
        // lookup is canonical-as-alias, so a kept extra carrying
        // `?` still strips help's alias.
        let merged = merge_advertised_commands(
            &[
                def("help", vec!["?".into()]),
                def("give", Vec::new()),
            ],
            &[
                def(
                    "kit",
                    vec![
                        "warp!".into(),
                        "A".repeat(10_000),
                        "spawn".into(),
                        "?".into(),
                        "k".into(),
                    ],
                ),
                def("warp", Vec::new()),
                def("spawn", Vec::new()),
                def("give", vec!["hi!".into(), "hi".into()]),
                def("hello", vec!["hi!".into(), "hi".into(), "h".into()]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["help", "give", "kit", "warp", "hello"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("help").aliases.is_empty(), "kept kit runs on ?");
        assert_eq!(
            by_name("kit").aliases,
            vec!["spawn".to_string(), "k".to_string()]
        );
        assert_eq!(by_name("hello").aliases, vec!["h".to_string()]);
    }

    #[test]
    fn advertised_merge_huge_names_and_aliases_stay_out_of_the_merge() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // A def that bypassed registration can carry a name or
        // alias of unbounded length. Past the canonical length
        // (64, plus the optional leading `/`) it can neither be
        // advertised nor shadow/reserve a head, so the merge
        // must not lowercase-copy, hash or retain it on every
        // join/reload — the length guards already on the alias
        // indexes now cover the shadow, reservation and alias
        // passes and `normalise` itself. The huge def's
        // canonical alias still reserves its head, the huge
        // aliases shadow and reserve nothing, and the canonical
        // aliases around them behave as before.
        let huge_name = "B".repeat(10_000);
        let huge_alias = "A".repeat(10_000);
        let merged = merge_advertised_commands(
            &[
                def("help", &["?"]),
                def("tp", &["teleport"]),
                def("give", &[]),
                def("warp", &[]),
            ],
            &[
                def(&huge_name, &["hi"]),
                def("kit", &[&huge_alias, "hi", "k", "spawn"]),
                def("spawn", &[]),
                def("give", &[&huge_alias, "g2"]),
                def("home", &["g2", "h"]),
                def("other", &[&huge_alias, "o"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["help", "tp", "give", "warp", "kit", "home", "other"]
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("help").aliases, vec!["?".to_string()]);
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);
        assert_eq!(
            by_name("kit").aliases,
            vec!["k".to_string(), "spawn".to_string()],
            "hi stays reserved for the huge-named def"
        );
        assert_eq!(
            by_name("home").aliases,
            vec!["h".to_string()],
            "g2 stays reserved for the dropped give"
        );
        assert_eq!(by_name("other").aliases, vec!["o".to_string()]);

        // The boundary itself is untouched: a 64-char uppercase
        // name and alias (the alias also in `/`-prefixed form)
        // still normalise and advertise, while a 65-char name
        // is dropped and its canonical alias still reserves.
        let name64 = "C".repeat(64);
        let alias64 = "D".repeat(64);
        let slash_alias64 = format!("/{}", "E".repeat(64));
        let name65 = "F".repeat(65);
        let merged = merge_advertised_commands(
            &[],
            &[
                def(&name64, &[&alias64, &slash_alias64]),
                def(&name65, &["ff"]),
                def("kit", &["ff", "k"]),
            ],
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "c".repeat(64));
        assert_eq!(
            merged[0].aliases,
            vec!["d".repeat(64), "e".repeat(64)]
        );
        assert_eq!(merged[1].name, "kit");
        assert_eq!(merged[1].aliases, vec!["k".to_string()]);
    }

    #[test]
    fn advertised_merge_carrier_index_keeps_owner_and_earliest_extra_exemptions() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // The carrier index borrows built-in names instead of
        // cloning them into a set per alias, so its exemptions
        // must hold with several built-in carriers of one head:
        // `tell` is carried by two non-owners and its owner `msg`
        // (listed twice there), and the dropped duplicate `home`
        // listing it reserves nothing against any of them; the
        // same dropped def's `teleport` and the unreachable `pl`
        // def's `teleport`/`gm` likewise reserve nothing against
        // their owners. On the extra side the earliest kept
        // carrier decides: `hello` (listing `hi` twice) precedes
        // the dropped plugin `give` carrying `hi`, so `hello`
        // keeps advertising it and the later `kit` does not.
        let merged = merge_advertised_commands(
            &[
                def("warp", &["tell"]),
                def("msg", &["tell", "w", "tell"]),
                def("home", &["tell"]),
                def("home", &["tell", "teleport"]),
                def("tp", &["teleport"]),
                def("pl", &["teleport", "gm"]),
                def("gamemode", &["gm"]),
                def("give", &[]),
            ],
            &[
                def("hello", &["hi", "hi"]),
                def("give", &["hi"]),
                def("kit", &["hi", "k"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["warp", "msg", "home", "tp", "gamemode", "give", "hello", "kit"]
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("warp").aliases.is_empty(), "tell runs msg, not warp");
        assert_eq!(
            by_name("msg").aliases,
            vec!["tell".to_string(), "w".to_string()]
        );
        assert!(by_name("home").aliases.is_empty(), "tell runs msg, not home");
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);
        assert_eq!(by_name("gamemode").aliases, vec!["gm".to_string()]);
        assert_eq!(by_name("hello").aliases, vec!["hi".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);
    }

    #[test]
    fn advertised_merge_carrier_index_only_indexes_queried_aliases() {
        let def = |name: &str, aliases: Vec<String>| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases,
        };
        // Few dropped aliases against a kept table carrying
        // hundreds: the carrier index is built for the queried
        // aliases alone (the reservable dropped aliases plus
        // `?`), so every exemption that index answers must hold
        // through the filter — `early` is carried by the kept
        // `kit` listed before the dropped plugin `give`, so it
        // stays advertised on `kit`; `zz` is carried only after
        // it, so it stays reserved against `other`; `tell` is
        // listed by the dropped duplicate `home` but carried by
        // its owner `msg`, which keeps advertising it; and the
        // kept `kit` carrying `?` (no dropped def does) still
        // strips help's head through the index's `?` entry.
        let mut kit_aliases = vec!["early".to_string()];
        kit_aliases.extend((0..200).map(|i| format!("a{i}")));
        kit_aliases.push("?".into());
        let merged = merge_advertised_commands(
            &[
                def("help", vec!["?".into()]),
                def("give", Vec::new()),
                def("msg", vec!["tell".into(), "w".into()]),
                def("home", Vec::new()),
                def("home", vec!["tell".into()]),
            ],
            &[
                def("kit", kit_aliases),
                def("give", vec!["early".into(), "zz".into()]),
                def("other", vec!["early".into(), "zz".into(), "h".into()]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["help", "give", "msg", "home", "kit", "other"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("help").aliases.is_empty(), "kept kit runs on ?");
        assert_eq!(
            by_name("msg").aliases,
            vec!["tell".to_string(), "w".to_string()]
        );
        let mut expected = vec!["early".to_string()];
        expected.extend((0..15).map(|i| format!("a{i}")));
        assert_eq!(by_name("kit").aliases, expected);
        assert_eq!(by_name("other").aliases, vec!["h".to_string()]);

        // Dropped aliases not few against the kept table: the
        // index stays unfiltered and the same exemptions hold —
        // each `p{i}` is carried by a kept extra listed before
        // the dropped def carrying them all, so every plug keeps
        // its alias, while `zz`, carried only after it, stays
        // reserved against `home`.
        let mut extra: Vec<AdvertisedCommand> = (0..20)
            .map(|i| def(&format!("plug{i}"), vec![format!("p{i}")]))
            .collect();
        let mut dropped_aliases: Vec<String> = (0..20).map(|i| format!("p{i}")).collect();
        dropped_aliases.push("zz".into());
        extra.push(def("give", dropped_aliases));
        extra.push(def("home", vec!["p0".into(), "zz".into(), "h".into()]));
        let merged = merge_advertised_commands(&[def("give", Vec::new())], &extra);
        assert_eq!(merged.len(), 22);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plug0").aliases, vec!["p0".to_string()]);
        assert_eq!(by_name("plug19").aliases, vec!["p19".to_string()]);
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);
    }

    #[test]
    fn advertised_merge_many_commands_keep_their_heads() {
        // The merge's internal maps/sets hash with FxHash instead
        // of SipHash (their keys are the server's own names and
        // aliases): a table large enough to grow every one of
        // them — name index, extra-alias and shadow heads,
        // carrier index, claimed/reserved aliases — must merge
        // exactly as before, heads and reservations included.
        let def = |name: String, permission: u8, aliases: Vec<String>| AdvertisedCommand {
            name,
            permission,
            aliases,
        };
        let mut base = vec![
            def("plugins".into(), 1, vec!["pl".into()]),
            def("help".into(), 0, vec!["?".into()]),
            def("msg".into(), 0, vec!["tell".into(), "w".into()]),
        ];
        for i in 0..60 {
            // A built-in's plain alias is a dead head (see above).
            base.push(def(format!("cmd{i}"), 0, vec![format!("c{i}")]));
        }
        let mut extra = vec![
            def("plugins".into(), 0, vec!["pl".into()]),
            // `cmd7` shadows the built-in, `warp` the later extra.
            def(
                "kit".into(),
                0,
                vec!["cmd7".into(), "warp".into(), "k".into()],
            ),
            def("warp".into(), 0, vec!["w2".into()]),
            // Duplicate of the built-in: dropped, `dup` reserved.
            def("cmd3".into(), 0, vec!["dup".into()]),
        ];
        for i in 0..60 {
            extra.push(def(
                format!("plug{i}"),
                0,
                vec![format!("p{i}"), format!("q{i}")],
            ));
        }
        // `dup` stays reserved for the dropped def, `p0` is
        // claimed by plug0 ahead of it, `w2` for the dropped warp.
        extra.push(def(
            "home".into(),
            0,
            vec!["dup".into(), "p0".into(), "w2".into(), "h".into()],
        ));
        let merged = merge_advertised_commands(&base, &extra);
        // 63 built-ins less the shadowed cmd7, plus kit, the 60
        // plugs and home; plugins replaces in place.
        assert_eq!(merged.len(), 124);
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(&names[..4], ["plugins", "help", "msg", "cmd0"]);
        assert!(!names.contains(&"cmd7"), "shadowed built-in dropped");
        assert!(!names.contains(&"warp"), "shadowed extra dropped");
        assert_eq!(names[names.len() - 1], "home");
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").permission, 1);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert_eq!(by_name("help").aliases, vec!["?".to_string()]);
        assert_eq!(
            by_name("msg").aliases,
            vec!["tell".to_string(), "w".to_string()]
        );
        assert!(by_name("cmd0").aliases.is_empty(), "c0 runs nothing");
        assert_eq!(
            by_name("kit").aliases,
            vec!["cmd7".to_string(), "warp".to_string(), "k".to_string()]
        );
        assert_eq!(
            by_name("plug59").aliases,
            vec!["p59".to_string(), "q59".to_string()]
        );
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);
    }

    #[test]
    fn advertised_merge_shadow_scan_reuses_the_name_index() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // The shadow scan answers "kept built-in?" from the name
        // index and the kept entry's extra flag instead of a
        // fresh set of built-in names, so the three indexed
        // cases must stay distinct: `me` is a kept built-in and
        // kit's alias shadows it, `give` is a kept built-in the
        // same-named plugin def matched first (so it stays, and
        // kit's later alias cannot claim it), and `warp` is a
        // kept extra, whose name no alias may claim either. The
        // replaced `plugins` entry is indexed as an extra at the
        // built-in's position and counts as no built-in.
        let merged = merge_advertised_commands(
            &[
                def("plugins", &["pl"]),
                def("me", &[]),
                def("give", &[]),
            ],
            &[
                def("plugins", &["pl"]),
                def("give", &["g"]),
                def("warp", &[]),
                def("kit", &["me", "warp", "give", "k"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "give", "warp", "kit"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").permission, 1);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert_eq!(
            by_name("kit").aliases,
            vec!["me".to_string(), "k".to_string()],
            "shadowed me is claimable, kept warp/give are not"
        );

        // No kept built-in at all (the only base entry was
        // replaced): the scan is skipped, and an extra alias
        // shadowing a later extra still drops that extra in
        // favour of the carrier advertising the head.
        let merged = merge_advertised_commands(
            &[def("plugins", &["pl"])],
            &[
                def("plugins", &["pl"]),
                def("kit", &["warp", "k"]),
                def("warp", &[]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "kit"]);
        assert_eq!(
            merged[1].aliases,
            vec!["warp".to_string(), "k".to_string()]
        );
    }

    #[test]
    fn advertised_merge_without_reservable_dropped_alias_keeps_question_rules() {
        let def = |name: &str, permission: u8, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // The production shape: the management `plugins` def
        // replaces the built-in, whose only alias `pl` is
        // intercepted and never reserved, so no dropped alias
        // needs the carrier index. The kept table must merge
        // exactly as with it — and a `?` listed on the synthetic
        // `plugins` entry claims nothing, so help keeps its head.
        let merged = merge_advertised_commands(
            &[
                def("plugins", 1, &["pl"]),
                def("help", 0, &["?"]),
                def("msg", 0, &["tell", "w"]),
                def("tp", 1, &["teleport"]),
            ],
            &[def("plugins", 1, &["pl", "?"]), def("kit", 0, &["k"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert_eq!(by_name("help").aliases, vec!["?".to_string()]);
        assert_eq!(
            by_name("msg").aliases,
            vec!["tell".to_string(), "w".to_string()]
        );
        assert_eq!(by_name("tp").aliases, vec!["teleport".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);

        // Still no reservable dropped alias, but a kept extra
        // carries `?` (in `/`-prefixed form): typing it runs
        // that def, so help must not advertise the head.
        let merged = merge_advertised_commands(
            &[def("plugins", 1, &["pl"]), def("help", 0, &["?"])],
            &[def("plugins", 1, &["pl"]), def("kit", 0, &["/?", "k"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert!(by_name("help").aliases.is_empty(), "kept kit runs on ?");
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);

        // A dropped extra *named* `?` whose aliases reserve
        // nothing (`pl` intercepted, `ns:qq` non-canonical)
        // still claims the head dispatch runs it for.
        let merged = merge_advertised_commands(
            &[def("plugins", 1, &["pl"]), def("help", 0, &["?"])],
            &[
                def("plugins", 1, &["pl"]),
                def("?", 0, &["pl", "ns:qq"]),
                def("kit", 0, &["qq", "k"]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("help").aliases.is_empty(), "dropped ? runs on ?");
        assert_eq!(
            by_name("kit").aliases,
            vec!["qq".to_string(), "k".to_string()]
        );

        // A reservable alias behind a `pl` in the same dropped
        // def still reserves its head: the scan must not stop
        // at the intercepted alias.
        let merged = merge_advertised_commands(
            &[def("plugins", 1, &["pl"]), def("give", 1, &[])],
            &[
                def("plugins", 1, &["pl"]),
                def("give", 0, &["pl", "g"]),
                def("kit", 0, &["g", "k"]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);

        // An intercepted `pl` def carrying `?` claims nothing
        // either: it is synthetic like `plugins`, dispatch
        // reaches it for neither head, and no dropped alias
        // here is reservable, so help keeps its head.
        let merged = merge_advertised_commands(
            &[def("plugins", 1, &["pl"]), def("help", 0, &["?"])],
            &[
                def("plugins", 1, &["pl"]),
                def("pl", 0, &["?"]),
                def("kit", 0, &["k"]),
            ],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("help").aliases, vec!["?".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);

        // A dropped duplicate extra carrying `?` is the
        // opposite case: typing `?` runs it (plugin dispatch
        // first), so the head stays claimed against help even
        // though its carrier never reaches the table.
        let merged = merge_advertised_commands(
            &[def("help", 0, &["?"]), def("give", 1, &[])],
            &[def("give", 0, &["?"]), def("kit", 0, &["k"])],
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert!(by_name("help").aliases.is_empty(), "dropped give runs on ?");
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);
    }

    #[test]
    fn advertised_merge_spellings_of_one_head_share_one_key() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // The internal indexes key on the normalised `Cow`
        // (borrowed for an already-normalised spelling, owned
        // lowercase for an uppercase one), so every spelling of
        // one head must land on the same key in each of them:
        // `kit` duplicates `KIT` in the name index, `g` is
        // shadowed by `KIT`'s `/G` alias head, `GIVE` shadows
        // the built-in `give` and keeps its head (and the
        // dropped built-in's `gv`, via the carrier index), and
        // the dropped duplicate's `k2` stays reserved against
        // the later `K2` carrier.
        let merged = merge_advertised_commands(
            &[
                def("help", &["?"]),
                def("msg", &["tell"]),
                def("give", &["gv"]),
            ],
            &[
                def("KIT", &["/G"]),
                def("kit", &["k2"]),
                def("kit2", &["GIVE", "gv", "K2"]),
                def("g", &[]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["help", "msg", "kit", "kit2"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("help").aliases, vec!["?".to_string()]);
        assert_eq!(by_name("msg").aliases, vec!["tell".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["g".to_string()]);
        assert_eq!(
            by_name("kit2").aliases,
            vec!["give".to_string(), "gv".to_string()],
            "shadowed give/gv kept, reserved k2 not advertised as K2"
        );
    }

    #[test]
    fn advertised_merge_shadowed_builtins_leave_the_kept_table_in_place() {
        let def = |name: &str, permission: u8, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // Dropped defs record their normalised name as the `Cow`
        // `normalise` returned (borrowed, not a fresh `String`),
        // shadowed built-ins leave the kept table in place
        // instead of through a retained copy, and their heads
        // move into the shadow set instead of being cloned:
        // `me` (shadowed through the uppercase `ME` spelling, an
        // owned head) and `warp` leave from between the surviving
        // built-ins without disturbing their order, the carrier
        // keeps both heads, and every dropped form — the
        // shadowed extra `warp`, the duplicate `give`, the
        // non-canonical `bad name`, the replaced `plugins` —
        // reserves exactly as before. The shadowed built-ins'
        // own aliases (`m1`, `w1`) stay advertisable on the kept
        // extra carrying them: plugin dispatch reaches it first.
        let merged = merge_advertised_commands(
            &[
                def("plugins", 1, &["pl"]),
                def("me", 0, &["m1"]),
                def("give", 1, &[]),
                def("warp", 0, &["w1"]),
                def("home", 0, &["h"]),
            ],
            &[
                def("plugins", 0, &["pl"]),
                def("kit", 0, &["ME", "warp", "k"]),
                def("warp", 0, &["w2"]),
                def("give", 0, &["g"]),
                def("bad name", 0, &["zz"]),
                def("other", 0, &["m1", "w1", "w2", "g", "zz", "o"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "give", "home", "kit", "other"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("plugins").permission, 1);
        assert_eq!(by_name("plugins").aliases, vec!["pl".to_string()]);
        assert!(by_name("give").aliases.is_empty());
        assert!(by_name("home").aliases.is_empty(), "h runs nothing");
        assert_eq!(
            by_name("kit").aliases,
            vec!["me".to_string(), "warp".to_string(), "k".to_string()]
        );
        assert_eq!(
            by_name("other").aliases,
            vec!["m1".to_string(), "w1".to_string(), "o".to_string()],
            "w2, g and zz stay reserved for their dropped defs"
        );
    }

    #[test]
    fn advertised_merge_shadow_scan_only_decides_alias_candidates() {
        let def = |name: &str, aliases: &[&str]| AdvertisedCommand {
            name: name.into(),
            permission: 0,
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        // No extra alias names a kept built-in, so there is no
        // shadow candidate and the scan is skipped entirely:
        // every built-in stays and plain extra aliases claim
        // as usual.
        let merged = merge_advertised_commands(
            &[
                def("plugins", &["pl"]),
                def("help", &["?"]),
                def("msg", &["tell", "w"]),
            ],
            &[
                def("plugins", &["pl"]),
                def("kit", &["k"]),
                def("home", &["h", "house"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "help", "msg", "kit", "home"]);
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(by_name("msg").aliases, vec!["tell".to_string(), "w".to_string()]);
        assert_eq!(by_name("kit").aliases, vec!["k".to_string()]);
        assert_eq!(
            by_name("home").aliases,
            vec!["h".to_string(), "house".to_string()]
        );

        // `me` and `give` are the only candidates (extra alias
        // heads naming kept built-ins): kit's alias decides
        // `me` first, so it is shadowed and kit advertises the
        // head; the same-named `give` def decides `give`
        // before other's alias, so the built-in stays and
        // other cannot claim it. Defs after both candidates
        // are decided still merge normally.
        let merged = merge_advertised_commands(
            &[
                def("plugins", &["pl"]),
                def("me", &[]),
                def("give", &[]),
                def("help", &["?"]),
            ],
            &[
                def("plugins", &["pl"]),
                def("kit", &["ME", "k"]),
                def("give", &["g"]),
                def("other", &["give", "o"]),
                def("warp", &["w2"]),
                def("home", &["h"]),
            ],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["plugins", "give", "help", "kit", "other", "warp", "home"]
        );
        let by_name = |name: &str| merged.iter().find(|d| d.name == name).unwrap();
        assert_eq!(
            by_name("kit").aliases,
            vec!["me".to_string(), "k".to_string()]
        );
        assert_eq!(by_name("other").aliases, vec!["o".to_string()]);
        assert_eq!(by_name("warp").aliases, vec!["w2".to_string()]);
        assert_eq!(by_name("home").aliases, vec!["h".to_string()]);

        // Intercepted alias heads are never candidates: an
        // extra carrying `plugins`/`pl` as aliases does not
        // shadow the kept built-in `plugins` entry.
        let merged = merge_advertised_commands(
            &[def("plugins", &["pl"]), def("help", &["?"])],
            &[def("kit", &["plugins", "pl", "k"])],
        );
        let names: Vec<&str> = merged.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["plugins", "help", "kit"]);
        assert_eq!(merged[0].aliases, vec!["pl".to_string()]);
        assert_eq!(merged[2].aliases, vec!["k".to_string()]);
    }

    #[test]
    fn every_argument_type_decodes() {
        for (id, name) in ARGUMENT_TYPES.iter().enumerate() {
            let mut w = Writer::new();
            match *name {
                "brigadier:integer" | "brigadier:long" | "brigadier:float" | "brigadier:double" => {
                    w.u8(0)
                }
                "brigadier:string" => w.varint(2),
                "minecraft:entity" | "minecraft:score_holder" => w.u8(1),
                "minecraft:time" => w.i32(0),
                n if n.starts_with("minecraft:resource") && n != "minecraft:resource_location" => {
                    w.string("minecraft:item")
                }
                _ => {}
            }
            let mut r = Reader::new(&w.data);
            ArgumentProperties::read(&mut r, id as i32).unwrap();
            assert_eq!(r.remaining(), 0, "{name}");
            let _ = argument_type(id as i32, &w.data);
        }
    }
}
