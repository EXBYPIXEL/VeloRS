//! One block entity's or entity's saved data upgraded on its own, for callers that hold it outside a chunk (a mod
//! reading a schematic or an old structure): the fixes the chunk loaders run on it, between a depth check of the
//! input and one of the result.
//!
//! Bedrock harmonization: the encodability bound is `horizon_core::nbt`'s writer-depth owner (the same accounting
//! the Bedrock/Java NBT writers use, synthetic mixed-list wrappers included), not a second local walk, and refused
//! trees are released through its iterative `discard_tag`. An `End` below the root — a value no NBT writer can
//! encode, and one a real read never produces — is refused by name instead of being carried through the fixes.
//!
//! Honest liveness: this module has no production caller in the Bedrock server yet. Saved Bedrock entities and
//! block entities are velors' own records, and Java chunk/structure data is upgraded whole by
//! [`super::update_chunk`]/[`super::update_structure`]; routing those through the single-value fixes would
//! double-fix them. The integrator wiring is a plugin/mod import path that holds one lone Java entity, block
//! entity or block state outside a chunk: it should call these entry points and delete any local conversion in
//! the same change. Until then this is copied, harmonized and tested, but not completely fully live.
use super::{CURRENT, Ty, key, schema, update};
use horizon_core::nbt::{Compound, JavaString, Tag, discard_tag, within_writer_depth};

/// The deepest nesting accepted: a list or compound at depth `MAX_DEPTH` (the root compound is at 0) is refused.
/// The depth cap of every NBT read the game makes (`nbt::Limits`, vanilla's `NbtAccounter` default of 512), counted
/// on the encoded form: the compound the NBT writer puts around an element of a mixed list is a level of its own,
/// so such an element sits two levels below its list. There is no size cap: vanilla puts no quota on saved data
/// and never limits fixing or writing it.
pub const MAX_DEPTH: usize = 512;

/// Why a value was not upgraded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpgradeError {
    /// The data version is below zero.
    NegativeVersion(i32),
    /// The data version is newer than the game's ([`CURRENT`]): the fixes only go forward.
    FutureVersion(i32),
    /// The input has a list or compound [`MAX_DEPTH`] levels deep or more, as encoded: refused before any fix.
    TooDeep,
    /// The fixes made the value deeper (1.9's `Riding` to `Passengers` doubles a chain's depth) and the result has a
    /// list or compound [`MAX_DEPTH`] levels deep or more, as encoded: no NBT read, vanilla's included, could take
    /// it back.
    UpgradedTooDeep,
    /// The input holds an `End` below the root compound: no NBT writer can encode it as a value, so it cannot be
    /// saved data and is refused before any fix.
    Unencodable,
    /// The fixes produced an `End` below the root compound: the result could not be written back.
    UpgradedUnencodable,
}

impl std::fmt::Display for UpgradeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NegativeVersion(v) => write!(f, "data version {v} is negative"),
            Self::FutureVersion(v) => {
                write!(f, "data version {v} is newer than the game's ({CURRENT})")
            }
            Self::TooDeep => write!(f, "the data nests {MAX_DEPTH} levels deep or more"),
            Self::UpgradedTooDeep => {
                write!(f, "the upgraded data nests {MAX_DEPTH} levels deep or more")
            }
            Self::Unencodable => write!(f, "the data holds an End tag below its root"),
            Self::UpgradedUnencodable => {
                write!(f, "the upgraded data holds an End tag below its root")
            }
        }
    }
}

impl std::error::Error for UpgradeError {}

/// One block entity's NBT saved at `data_version`, upgraded as the chunk loader upgrades the block entities of a
/// chunk of that version: each block entity type's fixes, up to [`CURRENT`]. Data of the current version comes back
/// as it is, and so does a block entity whose `id` that version doesn't know, as a chunk keeps it. Fixes of the
/// whole chunk (the blocks around it, the removal of bed block entities) have no chunk to act on and don't run. A
/// tag the fixes can't read comes back as it was saved. Refused before any fix runs: a negative or future version,
/// and a value with a list or compound [`MAX_DEPTH`] deep ([`UpgradeError::TooDeep`]); after the fixes, a result
/// that deep ([`UpgradeError::UpgradedTooDeep`]).
pub fn upgrade_block_entity(data_version: i32, tag: Compound) -> Result<Compound, UpgradeError> {
    let tag = checked(data_version, tag)?;
    let id = Tag::compound([(
        "id",
        tag.get(&JavaString::from("id"))
            .cloned()
            .unwrap_or(Tag::End),
    )]);
    // Before 1.13 the known types come from the fixers' tables too: a failure there keeps the data, as a fix's would.
    let known =
        std::panic::catch_unwind(|| schema::block_entity_known(&id, key(data_version as u32, 0)));
    if known.unwrap_or(false) {
        upgraded(Ty::BlockEntity, tag, data_version)
    } else {
        Ok(tag)
    }
}

/// One block state's NBT (`Name`, `Properties`) saved at `data_version`, upgraded as the datafixers upgrade a block
/// state of a chunk of that version: every fix registered for block states from that version up to [`CURRENT`], so a
/// state from before the flattening ([`super::FLATTENING`]) takes its 1.13 name and properties from `BlockStateData` and
/// then the later fixes apply (`grass_path` to `dirt_path`, and 26.1's `Name`/`Properties` to `id`/`properties`). A state the fixes don't change, or can't read, comes
/// back as it was saved. Data of the current version comes back as it is. Refused as [`upgrade_block_entity`]
/// refuses a version or a depth, and a result that deep.
pub fn upgrade_block_state(data_version: i32, tag: Compound) -> Result<Compound, UpgradeError> {
    let tag = checked(data_version, tag)?;
    upgraded(Ty::BlockState, tag, data_version)
}

/// One entity's NBT saved at `data_version`, upgraded as the entity chunk loader upgrades the entities of a chunk of
/// that version: each entity type's fixes, its passengers' included, up to [`CURRENT`]. Data of the current version
/// comes back as it is; a tag the fixes can't read comes back as it was saved. Refused as
/// [`upgrade_block_entity`] refuses.
pub fn upgrade_entity(data_version: i32, tag: Compound) -> Result<Compound, UpgradeError> {
    let tag = checked(data_version, tag)?;
    upgraded(Ty::EntityTree, tag, data_version)
}

/// `tag` when its version can be upgraded from, it is within [`MAX_DEPTH`] as the NBT writer encodes it (the
/// `horizon_core::nbt` owner walk, synthetic mixed-list wrappers included) and it holds no `End` below the root.
/// A refused value is released without recursion, as a value too deep could not be dropped otherwise.
fn checked(data_version: i32, tag: Compound) -> Result<Compound, UpgradeError> {
    let refusal = if data_version < 0 {
        Some(UpgradeError::NegativeVersion(data_version))
    } else if data_version > CURRENT {
        Some(UpgradeError::FutureVersion(data_version))
    } else {
        None
    };
    let tag = Tag::Compound(tag);
    let refusal = refusal.or_else(|| {
        encodability_refusal(&tag, UpgradeError::Unencodable, UpgradeError::TooDeep)
    });
    match (refusal, tag) {
        (None, Tag::Compound(tag)) => Ok(tag),
        (Some(error), tag) => {
            discard_tag(tag);
            Err(error)
        }
        (None, _) => unreachable!("the checked value is a compound"),
    }
}

/// [`update`] of one value of type `root` up to [`CURRENT`]. A value the fixes fail on (a legacy fixer's panic on
/// data it can't read) comes back as it was saved; the input check has already kept anything too deep away. A
/// result past [`MAX_DEPTH`], or holding an `End` below the root, is refused and released without recursion.
fn upgraded(root: Ty, tag: Compound, data_version: i32) -> Result<Compound, UpgradeError> {
    if data_version == CURRENT {
        return Ok(tag);
    }
    let mut value = Tag::Compound(tag.clone());
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        update(root, &mut value, data_version, CURRENT);
    }))
    .is_ok();
    match value {
        Tag::Compound(upgraded) if done => {
            discard_tag(Tag::Compound(tag));
            let upgraded = Tag::Compound(upgraded);
            let refusal = encodability_refusal(
                &upgraded,
                UpgradeError::UpgradedUnencodable,
                UpgradeError::UpgradedTooDeep,
            );
            match (refusal, upgraded) {
                (None, Tag::Compound(upgraded)) => Ok(upgraded),
                (Some(error), upgraded) => {
                    discard_tag(upgraded);
                    Err(error)
                }
                (None, _) => unreachable!("the upgraded value is a compound"),
            }
        }
        value => {
            discard_tag(value);
            Ok(tag)
        }
    }
}

/// Why `root` cannot be written back, if it cannot: the writer-depth owner walk decides, and only a refusal
/// pays for the naming scan below, so encodable data is walked once, not twice.
fn encodability_refusal(
    root: &Tag,
    unencodable: UpgradeError,
    too_deep: UpgradeError,
) -> Option<UpgradeError> {
    if within_writer_depth(root, MAX_DEPTH) {
        None
    } else if contains_end_below_root(root) {
        Some(unencodable)
    } else {
        Some(too_deep)
    }
}

/// Whether any value below the root compound is an `End`, walked without recursion. The writer-depth owner
/// refuses such a tree too; this only tells that refusal apart from a depth refusal so each is named honestly.
/// The scan does not descend into a container at [`MAX_DEPTH`] or deeper: an `End` only down there is past
/// the depth cap already, so the refusal is the depth one, and naming it must not walk a chain of any
/// length that the depth owner itself refused after [`MAX_DEPTH`] levels. Depths are the encoded ones the
/// owner counts, not the naive tree depths: an element of a mixed list (or a one-key empty-name compound
/// in a compound list) sits below the synthetic wrapper compound the writer puts around it, two levels
/// below its list, so an `End` reached only through such wrappers past the cap is a depth refusal too.
fn contains_end_below_root(root: &Tag) -> bool {
    if !matches!(root, Tag::Compound(_)) {
        return false;
    }
    let mut stack: Vec<(&Tag, usize)> = vec![(root, 0)];
    while let Some((value, depth)) = stack.pop() {
        if depth >= MAX_DEPTH {
            continue;
        }
        match value {
            Tag::List(items) => {
                if items.iter().any(|item| matches!(item, Tag::End)) {
                    return true;
                }
                // The writer encodes a mixed list as a compound list (id 10), wrapping every
                // element that is not a compound, and every one-key empty-name compound.
                let first = items.first().map_or(0, Tag::id);
                let compound_list = first == 10 || items.iter().any(|item| item.id() != first);
                for item in items {
                    let wrapper = matches!(
                        item,
                        Tag::Compound(c)
                            if c.len() == 1 && c.contains_key(&JavaString::default())
                    );
                    let step = if compound_list && (item.id() != 10 || wrapper) {
                        2
                    } else {
                        1
                    };
                    stack.push((item, depth + step));
                }
            }
            Tag::Compound(entries) => {
                if entries.values().any(|item| matches!(item, Tag::End)) {
                    return true;
                }
                stack.extend(entries.values().map(|item| (item, depth + 1)));
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod block_state_guard_tests {
    //! `upgrade_block_state` with literal values: the refusals and a post-flattening rename. The mapping of a pre-1.13
    //! state needs the fixers' resources and is not covered here.
    use super::{UpgradeError, upgrade_block_state};
    use horizon_core::nbt::{Compound, JavaString, Tag, parse_snbt};

    fn state() -> Compound {
        match parse_snbt("{Name: \"minecraft:stone\"}").unwrap().0 {
            Tag::Compound(c) => c,
            other => panic!("expected a compound, got {other:?}"),
        }
    }

    #[test]
    fn a_negative_version_is_refused_by_name() {
        assert_eq!(
            upgrade_block_state(-1, state()),
            Err(UpgradeError::NegativeVersion(-1))
        );
    }

    #[test]
    fn a_future_version_is_refused_by_name() {
        assert_eq!(
            upgrade_block_state(5024, state()),
            Err(UpgradeError::FutureVersion(5024))
        );
    }

    #[test]
    fn an_end_below_the_root_is_refused_by_name() {
        // Even at the current version: no writer could encode this back.
        let mut tag = state();
        tag.insert(JavaString::from("junk"), Tag::End);
        assert_eq!(
            upgrade_block_state(5023, tag),
            Err(UpgradeError::Unencodable)
        );
        let nested = match parse_snbt("{Name: \"minecraft:stone\", Properties: {}}")
            .unwrap()
            .0
        {
            Tag::Compound(mut c) => {
                if let Some(Tag::Compound(props)) =
                    c.get_mut(&JavaString::from("Properties"))
                {
                    props.insert(JavaString::from("facing"), Tag::List(vec![Tag::End]));
                }
                c
            }
            other => panic!("expected a compound, got {other:?}"),
        };
        assert_eq!(
            upgrade_block_state(2586, nested),
            Err(UpgradeError::Unencodable)
        );
    }

    #[test]
    fn an_end_past_the_depth_cap_is_refused_as_too_deep() {
        // The End sits inside a compound far past MAX_DEPTH: the depth refusal is the honest name, and
        // naming it does not walk the whole chain looking for the End.
        let mut tag = Compound::new();
        tag.insert(JavaString::from("junk"), Tag::End);
        for _ in 0..600 {
            let mut outer = Compound::new();
            outer.insert(JavaString::from("x"), Tag::Compound(tag));
            tag = outer;
        }
        assert_eq!(
            upgrade_block_state(5023, tag),
            Err(UpgradeError::TooDeep)
        );
    }

    #[test]
    fn an_end_past_the_encoded_cap_in_mixed_lists_is_refused_as_too_deep() {
        // Each mixed list puts its next element two encoded levels down (the synthetic wrapper
        // compound, then the element), so 300 of them put the End's compound past MAX_DEPTH as
        // encoded even though it is only about 300 levels down the naive tree: the depth refusal
        // is the honest name, not the unencodable one.
        let mut value = Tag::compound([("junk", Tag::End)]);
        for _ in 0..300 {
            value = Tag::List(vec![Tag::Byte(0), value]);
        }
        let mut tag = Compound::new();
        tag.insert(JavaString::from("x"), value);
        assert_eq!(
            upgrade_block_state(5023, tag),
            Err(UpgradeError::TooDeep)
        );
    }

    #[test]
    fn the_current_version_comes_back_unchanged() {
        assert_eq!(upgrade_block_state(5023, state()), Ok(state()));
    }

    #[test]
    fn a_flattened_state_gets_the_later_fixes() {
        let path = match parse_snbt("{Name: \"minecraft:grass_path\"}").unwrap().0 {
            Tag::Compound(c) => c,
            other => panic!("expected a compound, got {other:?}"),
        };
        let upgraded = upgrade_block_state(2586, path).unwrap();
        assert_eq!(
            upgraded.get(&JavaString::from("id")),
            Some(&Tag::String("minecraft:dirt_path".into()))
        );
    }
}
