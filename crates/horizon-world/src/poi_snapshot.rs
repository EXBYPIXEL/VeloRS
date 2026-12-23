//! World-owned POI identities and compiled custom block-state membership.
//!
//! Horizon copy, harmonized for Bedrock. Production wiring today is the
//! two classification entries, both classifying through an empty prepared
//! snapshot because Bedrock has no custom-profession registry yet:
//! [`PoiSnapshot::classify_bedrock_state`] (the live Bedrock adapter's
//! block lookup) and [`PoiSnapshot::classify_bedrock_block`] (via
//! `poi::bedrock_poi_for_state`, the generated-structure POI scan). That
//! routes every live POI lookup through this module's single owner (saved
//! vanilla/mod-extended types first, then compiled custom membership)
//! instead of a second direct `vanilla_poi` call at either site; no
//! production caller reaches `vanilla_poi`/`saved_poi` directly.
//!
//! [`PoiSnapshot::prepare`], [`PoiSnapshot::resolve`],
//! [`PoiSnapshot::name`], and `PoiIdentity`'s ticket/range/job queries
//! have no production caller yet: they are the registry-facing surface a
//! future custom-profession registry feeds, kept `pub` (demoting them
//! would only trade the surface for `dead_code` warnings) and exercised
//! by this module's tests. When that registry lands, its prepared
//! snapshot replaces the empty one at the same call sites and custom
//! identities flow through unchanged. The compile/classify internals
//! (`add`, `classify`, `custom`) are crate-private.
use super::{
    PoiType, describe, normalized, saved_poi, valid_state_name, valid_state_properties,
};
use crate::chunk::BlockState;
use std::collections::{BTreeMap, HashMap};

/// A POI identity scoped to one prepared snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoiIdentity {
    Vanilla(PoiType),
    Custom(u32),
}
impl From<PoiType> for PoiIdentity {
    fn from(value: PoiType) -> Self {
        Self::Vanilla(value)
    }
}
impl PoiIdentity {
    pub fn is_job(self) -> bool {
        match self {
            Self::Vanilla(p) => p.is_job(),
            Self::Custom(_) => true,
        }
    }
    pub fn max_tickets(self) -> usize {
        match self {
            Self::Vanilla(p) => p.max_tickets(),
            Self::Custom(_) => 1,
        }
    }
    pub fn valid_range(self) -> i32 {
        match self {
            Self::Vanilla(p) => p.valid_range(),
            Self::Custom(_) => 1,
        }
    }
    /// The vanilla type, if this identity is one. Bedrock's live POI
    /// registry is still keyed by vanilla types, so its adapter projects
    /// through this instead of matching on the identity itself.
    pub fn vanilla(self) -> Option<PoiType> {
        match self {
            Self::Vanilla(p) => Some(p),
            Self::Custom(_) => None,
        }
    }
}

/// Custom membership is resolved before publication, never on a villager tick.
#[derive(Debug, Default)]
pub struct PoiSnapshot {
    names: Vec<String>,
    by_name: HashMap<String, u32>,
    states: BTreeMap<BlockState, PoiIdentity>,
}
impl PoiSnapshot {
    /// Compile all custom types in canonical order before assigning their slots.
    pub fn prepare(mut types: Vec<(String, Vec<BlockState>)>) -> Result<Self, String> {
        types.sort_by(|a, b| a.0.cmp(&b.0));
        let mut snapshot = Self::default();
        for (name, states) in types {
            snapshot.add(&name, states)?;
        }
        Ok(snapshot)
    }
    pub fn resolve(&self, name: &str) -> Option<PoiIdentity> {
        PoiType::from_id(name)
            .map(PoiIdentity::Vanilla)
            .or_else(|| self.by_name.get(name).copied().map(PoiIdentity::Custom))
    }
    pub fn name(&self, poi: PoiIdentity) -> Option<&str> {
        match poi {
            PoiIdentity::Vanilla(p) => Some(p.id()),
            PoiIdentity::Custom(i) => self.names.get(i as usize).map(String::as_str),
        }
    }
    pub(crate) fn custom(&self, state: &BlockState) -> Option<PoiIdentity> {
        if self.states.is_empty() {
            None
        } else if state.name.contains(':') {
            self.states.get(state).copied()
        } else {
            // Membership is keyed by the canonical state (see `add`), so
            // a bare name looks up its `minecraft:` spelling, exactly as
            // `vanilla_poi` and the extension table read it. Looking it
            // up must not clone the whole state — properties included —
            // just to spell the name out: `BlockState` orders by name,
            // then properties, and empty properties order first, so the
            // states registered under the spelled-out name are the
            // contiguous run starting at that bound; compare properties
            // by reference along it (the extension table's lookup).
            let start = BlockState {
                name: format!("minecraft:{}", state.name),
                properties: Default::default(),
            };
            self.states
                .range(start..)
                .take_while(|(key, _)| {
                    key.name.strip_prefix("minecraft:") == Some(state.name.as_str())
                })
                .find(|(key, _)| key.properties == state.properties)
                .map(|(_, poi)| *poi)
        }
    }
    pub(crate) fn classify(&self, state: &BlockState) -> Option<PoiIdentity> {
        saved_poi(state)
            .map(PoiIdentity::Vanilla)
            .or_else(|| self.custom(state))
    }
    /// Production Bedrock classification: no custom-profession registry
    /// exists on the Bedrock side yet, so this is [`Self::classify`] on an
    /// empty prepared snapshot — saved vanilla types and mod extensions of
    /// them (`saved_poi`) are the whole membership, exactly as a prepared
    /// snapshot with no custom types would answer.
    ///
    /// Bedrock spellings are harmonized to the Java/Horizon state first,
    /// here in the single owner, so a raw Bedrock state classifies the
    /// same as the registry-translated one the adapter hands in: lit
    /// furnace forms are the Java lit state (`lit=true`) of the base
    /// block, `portal` is `nether_portal`, the placed
    /// `stonecutter_block` is `stonecutter`, the single aux-colour
    /// `bed` is a Java bed (a home only at its head half: Bedrock's
    /// `head_piece_bit` becomes Java's `part`, which `saved_poi`
    /// enforces), and a bare name is the `minecraft:` name. Other
    /// properties ride along unchanged. A foreign-namespace state is
    /// not renamed; it still reaches `classify`, so a mod extension
    /// registered for that exact state keeps answering. The same
    /// holds for a renamed state the harmonized spelling does not
    /// classify (a bed foot, a bare non-vanilla name): the exact
    /// original state is then consulted, so an extension registered
    /// for it is not lost to the renaming — while a harmonized
    /// vanilla type still wins over such an extension, vanilla first
    /// as everywhere else.
    pub fn classify_bedrock_state(state: &BlockState) -> Option<PoiIdentity> {
        match bedrock_java_state(state) {
            Some(normalized) => Self::default()
                .classify(&normalized)
                .or_else(|| Self::default().classify(state)),
            None => Self::default().classify(state),
        }
    }
    /// [`Self::classify_bedrock_state`] for a Bedrock (or Java template)
    /// block name plus the caller's bed-part check (`head_piece_bit` on
    /// Bedrock, the template's `part` property). Bare and `minecraft:`
    /// names only: a foreign namespace is not a vanilla block, however
    /// it is spelled, and answers `None` without consulting extensions.
    /// This is the entry the generated-structure POI scan uses, so it
    /// and the live adapter share this one classification owner instead
    /// of a second alias table calling `vanilla_poi` directly.
    pub fn classify_bedrock_block(
        block: &str,
        bed_part: Option<&str>,
    ) -> Option<PoiIdentity> {
        let short = match block.strip_prefix("minecraft:") {
            Some(short) => short,
            None if !block.contains(':') => block,
            None => return None,
        };
        let mut properties = crate::block_state_properties::BlockProperties::new();
        if let Some(part) = bed_part {
            properties.insert("part".to_string(), part.to_string());
        }
        Self::classify_bedrock_state(&BlockState {
            name: format!("minecraft:{short}"),
            properties,
        })
    }
    pub(crate) fn add(
        &mut self,
        name: &str,
        states: impl IntoIterator<Item = BlockState>,
    ) -> Result<(), String> {
        // A custom identity's name is its saved registry id, so it must
        // be a well-formed namespaced id outside the reserved vanilla
        // namespace. Checking only the exact `minecraft:` prefix let a
        // bare `home` (the default-namespace spelling of the vanilla
        // type), `Minecraft:home`, and malformed names mint custom
        // identities that collide with vanilla or can never round-trip
        // through registry-id parsing.
        let Some((namespace, path)) = name.split_once(':') else {
            return Err(format!("invalid POI {name}"));
        };
        if namespace == "minecraft" {
            return Err(format!("reserved POI {name}"));
        }
        let valid_namespace = !namespace.is_empty()
            && namespace
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
        let valid_path = !path.is_empty()
            && path.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b"/._-".contains(&b)
            });
        if !valid_namespace || !valid_path {
            return Err(format!("invalid POI {name}"));
        }
        // Validate every state before mutating: a refused `add` must not
        // leave a half-registered name or some of its states behind in a
        // snapshot that is already published. States are stored under
        // their canonical spelling (a bare name is the `minecraft:`
        // name) and must be real saved block states, the same checks
        // the extension table applies: keying membership by the exact
        // spelling let `bench` and `minecraft:bench` belong to two
        // custom types at once (vanilla's state-to-type map has one
        // owner per block state), and a malformed spelling such as
        // `Minecraft:bell` or `red_bed[part=Head]` slipped past
        // vanilla's ownership and minted a POI for a state that can
        // never occur.
        let states: Vec<BlockState> =
            states.into_iter().map(normalized).collect();
        for state in &states {
            if !valid_state_name(&state.name) || !valid_state_properties(state) {
                return Err(format!(
                    "invalid block state {} not added to {name}",
                    describe(state)
                ));
            }
        }
        let index = match self.by_name.get(name) {
            Some(index) => *index,
            None => u32::try_from(self.names.len()).map_err(|_| "POI slots exhausted")?,
        };
        let identity = PoiIdentity::Custom(index);
        for state in &states {
            if let Some(old) = self.classify(state)
                && old != identity
            {
                return Err(format!(
                    "{} already belongs to {}",
                    state.name,
                    self.name(old).unwrap_or("unknown POI")
                ));
            }
        }
        if !self.by_name.contains_key(name) {
            self.names.push(name.into());
            self.by_name.insert(name.into(), index);
        }
        for state in states {
            self.states.insert(state, identity);
        }
        Ok(())
    }
}

/// The Java/Horizon state a Bedrock-spelled state harmonizes to, or
/// `None` when the state is already Java-spelled (or foreign-namespace)
/// and needs no renaming. See [`PoiSnapshot::classify_bedrock_state`].
fn bedrock_java_state(state: &BlockState) -> Option<BlockState> {
    let short = match state.name.strip_prefix("minecraft:") {
        Some(short) => short,
        None if !state.name.contains(':') => state.name.as_str(),
        None => return None,
    };
    let java = match short {
        "lit_blast_furnace" => "blast_furnace",
        "lit_smoker" => "smoker",
        "portal" => "nether_portal",
        "stonecutter_block" => "stonecutter",
        // Aux-colour bed: colour lives in Bedrock aux/meta, so any Java
        // bed id does; the head half (translated below) decides home.
        "bed" => "red_bed",
        // Already Java-spelled; only a bare name needs the namespace.
        other if state.name.starts_with("minecraft:") => return None,
        other => other,
    };
    let mut properties = state.properties.clone();
    match short {
        // The lit forms are the base block's `lit=true` Java state,
        // whatever a stray `lit` property on the Bedrock spelling says.
        "lit_blast_furnace" | "lit_smoker" => {
            properties.insert("lit".to_string(), "true".to_string());
        }
        // Bedrock carries the bed half in `head_piece_bit`; Java in
        // `part`. Translate it (an explicit `part` already present
        // wins), or a raw Bedrock bed head never reads as a home.
        "bed" => {
            if let Some(bit) = properties.remove("head_piece_bit")
                && !properties.contains_key("part")
            {
                let part = match bit.as_str() {
                    "1" | "true" => Some("head"),
                    "0" | "false" => Some("foot"),
                    _ => None,
                };
                if let Some(part) = part {
                    properties.insert("part".to_string(), part.to_string());
                }
            }
        }
        _ => {}
    }
    Some(BlockState {
        name: format!("minecraft:{java}"),
        properties,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str, properties: &[(&str, &str)]) -> BlockState {
        BlockState {
            name: name.into(),
            properties: properties
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn bedrock_classification_uses_the_snapshot_owner() {
        // The live Bedrock adapter synthesizes `red_bed` + `part=head`
        // behind its bed-head check; the foot half is not a POI.
        let head = state("minecraft:red_bed", &[("part", "head")]);
        let foot = state("minecraft:red_bed", &[("part", "foot")]);
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&head),
            Some(PoiIdentity::Vanilla(PoiType::Home))
        );
        assert_eq!(PoiSnapshot::classify_bedrock_state(&foot), None);
        let bell = PoiSnapshot::classify_bedrock_state(&state("minecraft:bell", &[]))
            .expect("bell is the meeting POI");
        assert_eq!(bell.vanilla(), Some(PoiType::Meeting));
        assert_eq!(bell.max_tickets(), 32);
        assert_eq!(bell.valid_range(), 6);
        assert!(!bell.is_job());
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state("minecraft:stone", &[])),
            None
        );
        assert_eq!(PoiIdentity::Custom(0).vanilla(), None);
        // Raw Bedrock spellings classify through the same owner, not
        // only the adapter's registry-translated states.
        for (raw, poi) in [
            ("minecraft:lit_blast_furnace", PoiType::Armorer),
            ("minecraft:lit_smoker", PoiType::Butcher),
            ("minecraft:portal", PoiType::NetherPortal),
            ("minecraft:stonecutter_block", PoiType::Mason),
            ("bell", PoiType::Meeting),
        ] {
            assert_eq!(
                PoiSnapshot::classify_bedrock_state(&state(raw, &[])),
                Some(PoiIdentity::Vanilla(poi)),
                "{raw}"
            );
        }
        // The aux-colour Bedrock bed is a home only at its head half.
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state(
                "minecraft:bed",
                &[("part", "head")]
            )),
            Some(PoiIdentity::Vanilla(PoiType::Home))
        );
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state(
                "minecraft:bed",
                &[("part", "foot")]
            )),
            None
        );
        // The name entry the structure scan uses: strict namespace,
        // template `part` honoured, aliases shared with the state entry.
        assert_eq!(
            PoiSnapshot::classify_bedrock_block("minecraft:bed", Some("head")),
            Some(PoiIdentity::Vanilla(PoiType::Home))
        );
        assert_eq!(
            PoiSnapshot::classify_bedrock_block("red_bed", Some("foot")),
            None
        );
        assert_eq!(
            PoiSnapshot::classify_bedrock_block("minecraft:portal", None),
            Some(PoiIdentity::Vanilla(PoiType::NetherPortal))
        );
        assert_eq!(PoiSnapshot::classify_bedrock_block("custom:bell", None), None);
        assert_eq!(
            PoiSnapshot::classify_bedrock_block("custom:bed", Some("head")),
            None
        );
        // A raw Bedrock bed carries its half in `head_piece_bit`, not
        // `part`: the head bit alone must read as a home, the foot
        // bit must not, and an explicit `part` wins over the bit.
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state(
                "minecraft:bed",
                &[("head_piece_bit", "1")]
            )),
            Some(PoiIdentity::Vanilla(PoiType::Home))
        );
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state(
                "minecraft:bed",
                &[("head_piece_bit", "0")]
            )),
            None
        );
        assert_eq!(
            PoiSnapshot::classify_bedrock_state(&state(
                "bed",
                &[("head_piece_bit", "1"), ("part", "foot")]
            )),
            None
        );
    }

    #[test]
    fn bedrock_renaming_keeps_exact_state_extensions() {
        use super::super::{PoiExtension, with_extensions};
        // Extensions registered for the exact Bedrock/bare spelling
        // survive the renaming when the harmonized state does not
        // classify; a harmonized vanilla type still wins over one.
        with_extensions(
            vec![
                PoiExtension {
                    state: state(
                        "minecraft:bed",
                        &[("color", "14"), ("part", "foot")],
                    ),
                    poi: "minecraft:home".into(),
                },
                PoiExtension {
                    state: state("hay_block", &[]),
                    poi: "minecraft:home".into(),
                },
                PoiExtension {
                    state: state("minecraft:lit_blast_furnace", &[]),
                    poi: "minecraft:home".into(),
                },
            ],
            |refusals| {
                assert!(refusals.is_empty(), "{refusals:?}");
                assert_eq!(
                    PoiSnapshot::classify_bedrock_state(&state(
                        "minecraft:bed",
                        &[("color", "14"), ("part", "foot")]
                    )),
                    Some(PoiIdentity::Vanilla(PoiType::Home))
                );
                assert_eq!(
                    PoiSnapshot::classify_bedrock_state(&state("hay_block", &[])),
                    Some(PoiIdentity::Vanilla(PoiType::Home))
                );
                assert_eq!(
                    PoiSnapshot::classify_bedrock_state(&state(
                        "minecraft:lit_blast_furnace",
                        &[]
                    )),
                    Some(PoiIdentity::Vanilla(PoiType::Armorer))
                );
            },
        );
    }

    #[test]
    fn a_refused_add_leaves_the_snapshot_unchanged() {
        let mut snapshot = PoiSnapshot::default();
        // The second state already belongs to vanilla (bell = meeting),
        // so the whole add is refused: neither the name nor the first
        // state may stay registered.
        let refused = snapshot.add(
            "test:workshop",
            [
                state("test:bench", &[]),
                state("minecraft:bell", &[]),
            ],
        );
        assert!(refused.is_err());
        assert_eq!(snapshot.resolve("test:workshop"), None);
        assert_eq!(snapshot.custom(&state("test:bench", &[])), None);
        // Reserved vanilla names are refused the same way.
        assert!(snapshot.add("minecraft:home", [state("test:bench", &[])]).is_err());
        assert_eq!(snapshot.custom(&state("test:bench", &[])), None);
        // A clean add afterwards still takes the first custom slot.
        snapshot.add("test:workshop", [state("test:bench", &[])]).unwrap();
        assert_eq!(snapshot.resolve("test:workshop"), Some(PoiIdentity::Custom(0)));
        assert_eq!(
            snapshot.classify(&state("test:bench", &[])),
            Some(PoiIdentity::Custom(0))
        );
        assert_eq!(snapshot.name(PoiIdentity::Custom(0)), Some("test:workshop"));
    }
    #[test]
    fn malformed_or_reserved_custom_names_are_refused() {
        let mut snapshot = PoiSnapshot::default();
        // Bare `home` is the default-namespace spelling of the vanilla
        // type, and the rest are not well-formed registry ids; none may
        // mint a custom identity or claim the bench state.
        for name in [
            "home",
            "Minecraft:home",
            "",
            "test:",
            ":workshop",
            "test:work:shop",
            "Test:workshop",
            "test:Work Shop",
        ] {
            assert!(
                snapshot.add(name, [state("test:bench", &[])]).is_err(),
                "{name:?}"
            );
            assert_eq!(snapshot.resolve(name), None, "{name:?}");
            assert_eq!(snapshot.custom(&state("test:bench", &[])), None);
        }
        // A well-formed namespaced id still takes the first slot.
        snapshot
            .add("test:work-shop_1.2/x", [state("test:bench", &[])])
            .unwrap();
        assert_eq!(
            snapshot.resolve("test:work-shop_1.2/x"),
            Some(PoiIdentity::Custom(0))
        );
    }
    #[test]
    fn custom_membership_uses_canonical_valid_states() {
        let mut snapshot = PoiSnapshot::default();
        // Malformed spellings slip past vanilla's ownership (`Minecraft:`
        // reads as a foreign namespace, `part=Head` is not the bed head),
        // so none may mint a custom identity or claim its state.
        for bad in [
            state("Minecraft:bell", &[]),
            state("minecraft:red_bed", &[("part", "Head")]),
            state("test:Bench", &[]),
            state("test:bench", &[("Part", "head")]),
            state("", &[]),
        ] {
            assert!(
                snapshot.add("test:bad", [bad.clone()]).is_err(),
                "{}",
                bad.name
            );
            assert_eq!(snapshot.classify(&bad), None, "{}", bad.name);
        }
        assert_eq!(snapshot.resolve("test:bad"), None);
        // A bare name is the `minecraft:` name: registering `bench`
        // claims `minecraft:bench`, both spellings classify to the one
        // owner, and no second custom type may claim the same state
        // under the other spelling.
        snapshot.add("test:workshop", [state("bench", &[])]).unwrap();
        assert_eq!(
            snapshot.classify(&state("bench", &[])),
            Some(PoiIdentity::Custom(0))
        );
        assert_eq!(
            snapshot.classify(&state("minecraft:bench", &[])),
            Some(PoiIdentity::Custom(0))
        );
        assert!(
            snapshot
                .add("other:shop", [state("minecraft:bench", &[])])
                .is_err()
        );
        assert_eq!(snapshot.resolve("other:shop"), None);
        assert_eq!(
            snapshot.classify(&state("minecraft:bench", &[])),
            Some(PoiIdentity::Custom(0))
        );
    }
    #[test]
    fn custom_poi_slots_are_canonical() {
        for names in [["test:z", "other:a"], ["other:a", "test:z"]] {
            let snapshot = PoiSnapshot::prepare(
                names
                    .into_iter()
                    .map(|name| {
                        (
                            name.into(),
                            vec![BlockState {
                                name: name.into(),
                                properties: Default::default(),
                            }],
                        )
                    })
                    .collect(),
            )
            .unwrap();
            assert_eq!(snapshot.resolve("other:a"), Some(PoiIdentity::Custom(0)));
            assert_eq!(snapshot.resolve("test:z"), Some(PoiIdentity::Custom(1)));
            assert_eq!(
                snapshot.custom(&BlockState {
                    name: "test:z".into(),
                    properties: Default::default()
                }),
                Some(PoiIdentity::Custom(1))
            );
        }
    }
    #[test]
    fn bare_custom_lookup_distinguishes_property_variants() {
        // The bare-name lookup scans the contiguous run registered
        // under the spelled-out name, comparing properties by
        // reference: variants of one block owned by different custom
        // types must each answer their own owner, an unregistered
        // variant (or the property-less state) must answer `None`,
        // and a longer name sharing the prefix must not leak in.
        let mut snapshot = PoiSnapshot::default();
        snapshot
            .add("test:on", [state("bench", &[("mode", "on")])])
            .unwrap();
        snapshot
            .add("test:off", [state("minecraft:bench", &[("mode", "off")])])
            .unwrap();
        snapshot
            .add("test:other", [state("bench2", &[("mode", "on")])])
            .unwrap();
        assert_eq!(
            snapshot.classify(&state("bench", &[("mode", "on")])),
            Some(PoiIdentity::Custom(0))
        );
        assert_eq!(
            snapshot.classify(&state("bench", &[("mode", "off")])),
            Some(PoiIdentity::Custom(1))
        );
        assert_eq!(
            snapshot.classify(&state("minecraft:bench", &[("mode", "on")])),
            Some(PoiIdentity::Custom(0))
        );
        assert_eq!(snapshot.classify(&state("bench", &[("mode", "dim")])), None);
        assert_eq!(snapshot.classify(&state("bench", &[])), None);
        assert_eq!(
            snapshot.classify(&state("bench2", &[("mode", "on")])),
            Some(PoiIdentity::Custom(2))
        );
        assert_eq!(snapshot.classify(&state("bench2", &[("mode", "off")])), None);
    }
}
