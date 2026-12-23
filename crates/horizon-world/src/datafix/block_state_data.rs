//! `BlockStateData`: the table that maps the 1.12 block states (`blockId << 4 | data`)
//! to 1.13 block states, and the 1.12 `Name` + `Properties` tags to those ids.
//! The table is vanilla's `register` calls, one line each in call order, from the
//! prepared resources (`tables::tables().block_state_data`, exported from the
//! player's jar). A line is tab separated: the 1.12 id (`blockId << 4 | data`), the
//! 1.13 state's name and properties, then the name and properties of each 1.12 state
//! that maps to it; properties are `key=value` joined by `;`, sorted by key.
//!
//! Vanilla keeps one tag object per `register` call (and per defaulted id) and
//! `ChunkPalettedStorageFix` compares them by identity, so a state is an
//! *instance* here: `register` calls make instances, ids without a call share
//! the instance of the first call for their block.
//!
//! Bedrock harmonization: a legacy state arriving from the Bedrock side may
//! spell the name bare (`stone`, no namespace) and carry typed property
//! values instead of Java's strings. A Bedrock byte is ambiguous on its own
//! (boolean `0`/`1` or an integer state), so a tag lookup resolves it
//! against the table's registered states for that name rather than guessing.
//! A state the table does not know is returned exactly as given.
//!
//! Wiring (live tree, verified by grep, not a PASS claim): this module is
//! private to `datafix` (`mod block_state_data;` in `datafix/mod.rs`), so
//! every item below is `pub(super)` at most. Production callers are
//! `fixes_flat` (`upgrade_block_state_tag`/`get_tag`/`upgrade_block_name`/
//! `upgrade_block_id`, registered via `fixes_flat::register` in
//! `datafix::fixes()` and run by `datafix::update`), `chunk_flatten`
//! (`data().instances`, `Data::instance`, `State::new`/`property`/`to_tag`,
//! reached from `fixes_flat`'s chunk fix), and `datafix::native_upgrade_block_state`
//! (`upgrade_state`; itself only exercised by `datafix/tests.rs` so far).
//! `datafix::update` reaches production through `update_structure`
//! (structure template loading) and the `optimize-world` CLI path.
//! `State::from_tag` and `Data::state` have no caller outside this file
//! (tests/internal only) and stay private. No second 1.12->1.13 block-state
//! table exists in the tree: this is the single owner.
use std::collections::HashMap;
use std::sync::OnceLock;

use super::dynamic::{as_str, key, string};
use horizon_core::nbt::{Compound, Tag};

/// A block state: name and properties sorted by key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct State {
    pub(super) name: String,
    pub(super) props: Vec<(String, String)>,
}

/// Properties sorted by key, a repeated key keeping its last value (the
/// map a Java/Bedrock state tag holds), so equal states compare equal
/// however their properties were written.
fn normalize_props(mut props: Vec<(String, String)>) -> Vec<(String, String)> {
    props.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out: Vec<(String, String)> = Vec::with_capacity(props.len());
    for (k, v) in props {
        match out.last_mut() {
            Some((last, value)) if *last == k => *value = v,
            _ => out.push((k, v)),
        }
    }
    out
}

/// The table's spelling of a legacy name: bare names take the `minecraft:`
/// namespace, as `Identifier.parse` and Bedrock's own ids do. A foreign
/// namespace is left alone, never guessed vanilla.
fn canonical_name(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

impl State {
    pub(super) fn new(name: &str, props: &[(&str, &str)]) -> Self {
        Self {
            name: name.to_owned(),
            props: normalize_props(
                props
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            ),
        }
    }
    /// This state in the table's spelling, for lookup only.
    fn canonical(&self) -> Self {
        Self {
            name: canonical_name(&self.name),
            props: normalize_props(self.props.clone()),
        }
    }
    pub(super) fn property(&self, name: &str) -> &str {
        self.props
            .iter()
            .find(|(k, _)| k == name)
            .map_or("", |(_, v)| v)
    }
    /// The NBT tag: `{Name}` or `{Name, Properties}`.
    pub(super) fn to_tag(&self) -> Tag {
        let mut tag = Tag::compound([("Name", string(&self.name))]);
        if !self.props.is_empty() {
            let mut props = Compound::new();
            for (k, v) in &self.props {
                props.insert(key(k), string(v));
            }
            super::dynamic::set(&mut tag, "Properties", Tag::Compound(props));
        }
        tag
    }
    /// A tag read back as a state (`Name` and an optional `Properties`).
    /// Java writes property values as strings; Bedrock writes them typed.
    /// Without the table to disambiguate, a byte `0`/`1` reads as a boolean
    /// here and any other byte as the integer state it is; the upgrade
    /// lookup below resolves both readings against the registered states.
    fn from_tag(tag: &Tag) -> Option<Self> {
        let (name, typed) = tag_parts(tag)?;
        let mut props = Vec::with_capacity(typed.len());
        for (k, v) in &typed {
            let value = match v {
                Tag::String(_) => as_str(Some(v))?,
                Tag::Byte(0) => "false".to_owned(),
                Tag::Byte(1) => "true".to_owned(),
                Tag::Byte(n) => n.to_string(),
                Tag::Short(n) => n.to_string(),
                Tag::Int(n) => n.to_string(),
                Tag::Long(n) => n.to_string(),
                _ => return None,
            };
            props.push((k.clone(), value));
        }
        Some(Self {
            name,
            props: normalize_props(props),
        })
    }
}

/// The name and typed properties of a state tag, exactly as written.
fn tag_parts(tag: &Tag) -> Option<(String, Vec<(String, Tag)>)> {
    let Tag::Compound(c) = tag else {
        return None;
    };
    let name = as_str(c.get(&key("Name")))?;
    let mut props = Vec::new();
    let mut expected = 1;
    if let Some(p) = c.get(&key("Properties")) {
        expected += 1;
        let Tag::Compound(p) = p else {
            return None;
        };
        for (k, v) in p {
            props.push((k.to_string_lossy(), v.clone()));
        }
    }
    if c.len() != expected {
        return None;
    }
    Some((name, props))
}

/// Whether a typed Bedrock property value is the table's string value:
/// a byte answers to its boolean spelling (`0`/`1`) and to its integer
/// spelling alike, so the registered state decides which one it was.
fn typed_value_matches(value: &Tag, registered: &str) -> bool {
    match value {
        Tag::String(_) => as_str(Some(value)).is_some_and(|s| s == registered),
        Tag::Byte(0) => registered == "false" || registered == "0",
        Tag::Byte(1) => registered == "true" || registered == "1",
        Tag::Byte(n) => registered == n.to_string(),
        Tag::Short(n) => registered == n.to_string(),
        Tag::Int(n) => registered == n.to_string(),
        Tag::Long(n) => registered == n.to_string(),
        _ => false,
    }
}

pub(super) struct Data {
    /// One entry per `register` call.
    pub(super) instances: Vec<State>,
    /// `MAP`: the instance of each id (after the defaulting of `finalizeMaps`).
    map: Vec<Option<u32>>,
    id_by_old: HashMap<State, i32>,
    id_by_old_name: HashMap<String, i32>,
    /// Every registered legacy state by name, in `register` order: the
    /// candidates a typed Bedrock tag is resolved against.
    old_by_name: HashMap<String, Vec<(State, i32)>>,
}

fn parse_props(s: &str) -> Vec<(String, String)> {
    if s.is_empty() {
        return Vec::new();
    }
    normalize_props(
        s.split(';')
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                (k.to_owned(), v.to_owned())
            })
            .collect(),
    )
}

pub(super) fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut map: Vec<Option<u32>> = vec![None; 4096];
        let mut defaults: Vec<Option<u32>> = vec![None; 256];
        let mut instances = Vec::new();
        let mut id_by_old = HashMap::new();
        let mut id_by_old_name: HashMap<String, i32> = HashMap::new();
        let mut old_by_name: HashMap<String, Vec<(State, i32)>> = HashMap::new();
        for line in super::tables::tables().block_state_data {
            let f: Vec<&str> = line.split('\t').collect();
            let id: usize = f[0].parse().expect("id");
            let instance = instances.len() as u32;
            instances.push(State {
                name: f[1].to_owned(),
                props: parse_props(f.get(2).copied().unwrap_or("")),
            });
            map[id] = Some(instance);
            if defaults[id >> 4].is_none() {
                defaults[id >> 4] = Some(instance);
            }
            for pair in f[3..].chunks(2) {
                let old = State {
                    name: pair[0].to_owned(),
                    props: parse_props(pair.get(1).copied().unwrap_or("")),
                };
                id_by_old_name.entry(old.name.clone()).or_insert(id as i32);
                old_by_name
                    .entry(old.name.clone())
                    .or_default()
                    .push((old.clone(), id as i32));
                id_by_old.insert(old, id as i32);
            }
        }
        for (i, slot) in map.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = defaults[i >> 4];
            }
        }
        Data {
            instances,
            map,
            id_by_old,
            id_by_old_name,
            old_by_name,
        }
    })
}

impl Data {
    /// `getTag(id)` as an instance.
    pub(super) fn instance(&self, id: i32) -> u32 {
        let slot = usize::try_from(id)
            .ok()
            .filter(|i| *i < 4096)
            .and_then(|i| self.map[i]);
        slot.or(self.map[0]).expect("air is registered")
    }
    fn state(&self, instance: u32) -> &State {
        &self.instances[instance as usize]
    }
    /// The registered state a legacy id maps to, if the table has one.
    fn upgraded_id(&self, id: i32) -> Option<&State> {
        let i = usize::try_from(id).ok().filter(|i| *i < 4096)?;
        self.map[i].map(|inst| self.state(inst))
    }
    /// The registered state a legacy state maps to, if the table has one.
    fn upgraded_state(&self, old: &State) -> Option<&State> {
        self.upgraded_id(*self.id_by_old.get(&old.canonical())?)
    }
    /// The registered state a legacy tag maps to, if the table has one.
    /// Typed Bedrock values are matched against each registered state of
    /// that name, so a byte state (`direction: 2`, or `1` where the table
    /// spells the value `"1"`, not `"true"`) upgrades instead of being
    /// rejected or misread as a boolean. Candidates are searched in
    /// reverse `register` order: vanilla's old-state map is a `put` per
    /// call, so a legacy state registered twice resolves to its last
    /// registration — the same winner `id_by_old` (and thus
    /// `upgraded_state`) already picks. A first-match search would make
    /// the tag and state upgrade paths disagree on such a state.
    fn upgraded_tag(&self, old: &Tag) -> Option<&State> {
        let (name, typed) = tag_parts(old)?;
        let candidates = self.old_by_name.get(&canonical_name(&name))?;
        let (_, id) = candidates.iter().rev().find(|(state, _)| {
            state.props.len() == typed.len()
                && state.props.iter().all(|(k, registered)| {
                    typed
                        .iter()
                        .find(|(tk, _)| tk == k)
                        .is_some_and(|(_, v)| typed_value_matches(v, registered))
                })
        })?;
        self.upgraded_id(*id)
    }
}

/// `BlockStateData.getTag`.
pub(super) fn get_tag(id: i32) -> Tag {
    let d = data();
    d.state(d.instance(id)).to_tag()
}

/// `BlockStateData.upgradeBlockStateTag`.
pub(super) fn upgrade_block_state_tag(old: &Tag) -> Tag {
    match data().upgraded_tag(old) {
        Some(state) => state.to_tag(),
        None => old.clone(),
    }
}

/// `BlockStateData.upgradeBlockStateTag` on a state given as a `State`: the 1.13 state a
/// 1.12 one becomes, or the state itself when the table has none.
pub(super) fn upgrade_state(old: &State) -> State {
    data()
        .upgraded_state(old)
        .cloned()
        .unwrap_or_else(|| old.clone())
}

/// `BlockStateData.upgradeBlock(String)`.
pub(super) fn upgrade_block_name(old: &str) -> String {
    let d = data();
    match d
        .id_by_old_name
        .get(&canonical_name(old))
        .and_then(|&id| d.upgraded_id(id))
    {
        Some(state) => state.name.clone(),
        None => old.to_owned(),
    }
}

/// `BlockStateData.upgradeBlock(int)`.
pub(super) fn upgrade_block_id(id: i32) -> String {
    data()
        .upgraded_id(id)
        .map_or_else(|| "minecraft:air".to_owned(), |s| s.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_spelling_canonicalizes_for_lookup() {
        // Bare name, unsorted and repeated properties: the table's spelling.
        let old = State {
            name: "stone".to_owned(),
            props: vec![
                ("variant".to_owned(), "stone".to_owned()),
                ("variant".to_owned(), "granite".to_owned()),
            ],
        };
        assert_eq!(
            old.canonical(),
            State::new("minecraft:stone", &[("variant", "granite")])
        );
        // A foreign namespace is never guessed vanilla.
        assert_eq!(canonical_name("custom:stone"), "custom:stone");
        assert_eq!(canonical_name("stone"), "minecraft:stone");
    }

    #[test]
    fn typed_bedrock_properties_read_as_the_string_form() {
        let mut props = Compound::new();
        props.insert(key("open"), Tag::Byte(1));
        props.insert(key("facing_direction"), Tag::Int(5));
        let tag = Tag::compound([
            ("Name", string("oak_door")),
            ("Properties", Tag::Compound(props)),
        ]);
        assert_eq!(
            State::from_tag(&tag),
            Some(State::new(
                "oak_door",
                &[("facing_direction", "5"), ("open", "true")]
            ))
        );
        // A byte past the boolean range is an integer state, not junk:
        // Bedrock writes e.g. `direction` as a byte.
        let mut byte_int = Compound::new();
        byte_int.insert(key("direction"), Tag::Byte(2));
        let tag = Tag::compound([
            ("Name", string("oak_door")),
            ("Properties", Tag::Compound(byte_int)),
        ]);
        assert_eq!(
            State::from_tag(&tag),
            Some(State::new("oak_door", &[("direction", "2")]))
        );
    }

    #[test]
    fn typed_byte_resolves_against_the_registered_state() {
        // The table spells one legacy value `"1"` (an integer state) and
        // another `"true"` (a boolean); a Bedrock byte 1 must upgrade to
        // whichever the registered state for that name actually says.
        let mut map: Vec<Option<u32>> = vec![None; 4096];
        map[16] = Some(0);
        map[32] = Some(1);
        map[48] = Some(2);
        let data = Data {
            instances: vec![
                State::new("minecraft:lever", &[("powered", "true")]),
                State::new("minecraft:stairs", &[("facing", "east")]),
                State::new("minecraft:stairs", &[("facing", "south")]),
            ],
            map,
            id_by_old: HashMap::new(),
            id_by_old_name: HashMap::new(),
            old_by_name: HashMap::from([
                (
                    "minecraft:lever".to_owned(),
                    vec![(State::new("minecraft:lever", &[("powered", "true")]), 16)],
                ),
                (
                    "minecraft:stairs".to_owned(),
                    vec![
                        (State::new("minecraft:stairs", &[("direction", "1")]), 32),
                        (State::new("minecraft:stairs", &[("direction", "2")]), 48),
                    ],
                ),
            ]),
        };
        let tag = |name: &str, prop: &str, value: i8| {
            let mut props = Compound::new();
            props.insert(key(prop), Tag::Byte(value));
            Tag::compound([
                ("Name", string(name)),
                ("Properties", Tag::Compound(props)),
            ])
        };
        assert_eq!(
            data.upgraded_tag(&tag("lever", "powered", 1)),
            Some(&State::new("minecraft:lever", &[("powered", "true")]))
        );
        assert_eq!(
            data.upgraded_tag(&tag("stairs", "direction", 1)),
            Some(&State::new("minecraft:stairs", &[("facing", "east")]))
        );
        assert_eq!(
            data.upgraded_tag(&tag("stairs", "direction", 2)),
            Some(&State::new("minecraft:stairs", &[("facing", "south")]))
        );
        // A value no registered state carries stays unknown, not guessed.
        assert_eq!(data.upgraded_tag(&tag("stairs", "direction", 3)), None);
    }

    #[test]
    fn reregistered_legacy_state_last_registration_wins_on_both_paths() {
        // The same legacy state registered twice: `data()` builds
        // `id_by_old` by insertion, so the state path resolves to the
        // last registration (id 32). The tag path must agree, not stop
        // at the first candidate in `old_by_name`.
        let old = State::new("minecraft:lever", &[("powered", "true")]);
        let mut map: Vec<Option<u32>> = vec![None; 4096];
        map[16] = Some(0);
        map[32] = Some(1);
        let data = Data {
            instances: vec![
                State::new("minecraft:lever", &[("powered", "true")]),
                State::new("minecraft:redstone_torch", &[("lit", "true")]),
            ],
            map,
            id_by_old: HashMap::from([(old.clone(), 32)]),
            id_by_old_name: HashMap::new(),
            old_by_name: HashMap::from([(
                "minecraft:lever".to_owned(),
                vec![(old.clone(), 16), (old.clone(), 32)],
            )]),
        };
        let mut props = Compound::new();
        props.insert(key("powered"), string("true"));
        let tag = Tag::compound([
            ("Name", string("minecraft:lever")),
            ("Properties", Tag::Compound(props)),
        ]);
        let last = State::new("minecraft:redstone_torch", &[("lit", "true")]);
        assert_eq!(data.upgraded_state(&old), Some(&last));
        assert_eq!(data.upgraded_tag(&tag), Some(&last));
    }
}
