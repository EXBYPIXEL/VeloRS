//! Version-pinned registered item identities and the component projection used
//! by duration/durability queries. Unrepresented components remain outside this
//! catalog; importing defaults does not implement their gameplay or codecs.
//!
//! Bedrock harmonization: no Java item export (`duration_impl`/`release_impl`
//! rows) ships in this tree, so [`bedrock_definition`] builds the same
//! [`ItemDefinition`] from Bedrock-boundary component facts, classifying the
//! duration/release implementation by item identity exactly as the export
//! rows would (bow/crossbow/trident hold 72000, bundle/brush 200, spyglass
//! 1200, ender eye 0, goat horn reads its instrument, everything else reads
//! its components; only the crossbow releases on use-stop). The Java export
//! reader ([`ItemUseCatalog::from_json`]) is retained verbatim for a loaded
//! export; Bedrock callers supply no Java registry id, so a Bedrock
//! definition's [`ItemId`] is 0 and must not be read as a registry position.
use crate::{DATA_VERSION, compression::invalid, item_durability::DurabilityStack};
use serde_json::Value;
use std::{collections::BTreeMap, io};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemId(u32);
impl ItemId {
    pub fn raw(self) -> u32 {
        self.0
    }
}
#[derive(Clone, Copy, Debug)]
enum Duration {
    Components,
    Constant(i32),
    Instrument,
}
#[derive(Clone, Copy, Debug)]
pub struct UseComponents {
    pub max_stack_size: Option<i32>,
    pub max_damage: Option<i32>,
    pub damage: Option<i32>,
    pub unbreakable: bool,
    pub consume_seconds: Option<f32>,
    pub block_delay_seconds: Option<f32>,
    pub kinetic_weapon: bool,
    pub instrument_seconds: Option<f32>,
}
impl Default for UseComponents {
    fn default() -> Self {
        Self {
            max_stack_size: None,
            max_damage: None,
            damage: None,
            unbreakable: false,
            consume_seconds: None,
            block_delay_seconds: None,
            kinetic_weapon: false,
            instrument_seconds: None,
        }
    }
}
#[derive(Debug)]
pub struct ItemDefinition {
    id: ItemId,
    name: String,
    duration: Duration,
    crossbow_release: bool,
    pub defaults: UseComponents,
}
impl ItemDefinition {
    pub fn id(&self) -> ItemId {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn stack(&self, count: i32) -> ItemUseStack<'_> {
        ItemUseStack {
            definition: self,
            count,
            components: self.defaults,
        }
    }
}
#[derive(Clone, Debug)]
pub struct ItemUseStack<'a> {
    definition: &'a ItemDefinition,
    pub count: i32,
    pub components: UseComponents,
}
impl ItemUseStack<'_> {
    pub fn definition(&self) -> &ItemDefinition {
        self.definition
    }
    pub fn is_empty(&self) -> bool {
        self.count <= 0 || self.definition.name == "minecraft:air"
    }
    pub fn max_stack_size(&self) -> i32 {
        if self.is_empty() {
            1
        } else {
            self.components
                .max_stack_size
                .filter(|v| *v > 0)
                .unwrap_or(1)
        }
    }
    pub fn durability(&self) -> DurabilityStack {
        DurabilityStack {
            count: self.count,
            air: self.definition.name == "minecraft:air",
            max_damage: self.components.max_damage,
            damage: self.components.damage,
            unbreakable: self.components.unbreakable,
        }
    }
    pub fn is_stackable(&self) -> bool {
        let d = self.durability();
        self.max_stack_size() > 1 && (!d.is_damageable() || !d.is_damaged())
    }
    pub fn use_duration(&self) -> i32 {
        if self.is_empty() {
            return 0;
        }
        duration_ticks(self.definition.duration, &self.components)
    }
    pub fn use_on_release(&self) -> bool {
        !self.is_empty() && self.definition.crossbow_release
    }
}

/// Held-use ticks for a non-empty stack: the one conversion shared by
/// [`ItemUseStack::use_duration`] and the allocation-free Bedrock
/// query, so the two paths cannot drift.
fn duration_ticks(duration: Duration, components: &UseComponents) -> i32 {
    // Horizon's codecs only admit finite, non-negative
    // seconds; a corrupt Bedrock-boundary value must not
    // yield a negative held-use duration (the live eating
    // state would complete instantly) nor a saturated
    // i32::MAX hold that never completes. Saturation is not
    // limited to infinity: a huge finite value (whose tick
    // count reaches 2^31, which is also what `i32::MAX as
    // f32` rounds to) saturates the `as i32` cast the same
    // way, so the tick count itself is range-checked.
    // Every representable tick count converts exactly as
    // before.
    let ticks_or_zero = |ticks: f32| {
        if ticks.is_finite() && ticks >= 0.0 && ticks < i32::MAX as f32 {
            ticks as i32
        } else {
            0
        }
    };
    match duration {
        Duration::Constant(value) => value,
        Duration::Instrument => components
            .instrument_seconds
            .map_or(0, |v| ticks_or_zero((v * 20.0).floor())),
        Duration::Components => {
            if let Some(seconds) = components.consume_seconds {
                ticks_or_zero(seconds * 20.0)
            } else if components
                .block_delay_seconds
                // Presence alone is not the component fact:
                // the export reader only admits finite,
                // non-negative delay seconds, so a corrupt
                // Bedrock-boundary delay must not grant the
                // shield hold either.
                .is_some_and(|v| v.is_finite() && v >= 0.0)
                || components.kinetic_weapon
            {
                72000
            } else {
                0
            }
        }
    }
}
#[derive(Debug)]
pub struct ItemUseCatalog {
    items: Vec<ItemDefinition>,
    names: BTreeMap<String, ItemId>,
}
fn string<'a>(v: &'a Value, key: &str) -> io::Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| invalid(format!("missing item export string {key}")))
}
fn optional_int(v: &Value, key: &str) -> io::Result<Option<i32>> {
    v.get(key)
        .map(|v| {
            v.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| invalid(format!("invalid item integer {key}")))
        })
        .transpose()
}
fn number(v: &Value, key: &str, default: f32) -> io::Result<f32> {
    // A present-but-non-object component (e.g. `"minecraft:consumable":
    // true`) is a malformed export, not an absent field: `Value::get`
    // on it would silently fall back to the default seconds.
    if !v.is_object() {
        return Err(invalid(format!("item component for {key} is not an object")));
    }
    v.get(key).map_or(Ok(default), |v| {
        v.as_f64()
            .map(|n| n as f32)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .ok_or_else(|| invalid(format!("invalid item number {key}")))
    })
}
impl ItemUseCatalog {
    pub fn from_json(value: &Value) -> io::Result<Self> {
        if value["schema"].as_i64() != Some(1)
            || value["DataVersion"].as_i64() != Some(i64::from(DATA_VERSION))
        {
            return Err(invalid("item catalog version mismatch"));
        }
        let rows = value["items"]
            .as_array()
            .ok_or_else(|| invalid("missing item catalog entries"))?;
        let instruments = value["instruments"]
            .as_object()
            .ok_or_else(|| invalid("missing item instruments"))?;
        let mut items = Vec::with_capacity(rows.len());
        let mut names = BTreeMap::new();
        for (index, row) in rows.iter().enumerate() {
            let raw = u32::try_from(index).map_err(|_| invalid("item catalog too large"))?;
            if row["id"].as_u64() != Some(u64::from(raw)) {
                return Err(invalid("non-contiguous item catalog ID"));
            }
            let name = string(row, "name")?;
            if crate::worldgen::tags::identifier(name).ok().as_deref() != Some(name) {
                return Err(invalid("noncanonical item identifier"));
            }
            let id = ItemId(raw);
            if names.insert(name.to_owned(), id).is_some() {
                return Err(invalid("duplicate item identifier"));
            }
            let duration = match string(row, "duration_impl")? {
                "Item" => Duration::Components,
                "BowItem" | "CrossbowItem" | "TridentItem" => Duration::Constant(72000),
                "BundleItem" | "BrushItem" => Duration::Constant(200),
                "SpyglassItem" => Duration::Constant(1200),
                "EnderEyeItem" => Duration::Constant(0),
                "InstrumentItem" => Duration::Instrument,
                _ => return Err(invalid("unsupported item duration implementation")),
            };
            let crossbow_release = match string(row, "release_impl")? {
                "Item" => false,
                "CrossbowItem" => true,
                _ => return Err(invalid("unsupported release implementation")),
            };
            let c = row
                .get("components")
                .filter(|c| c.is_object())
                .ok_or_else(|| invalid("missing item component defaults"))?;
            let instrument_seconds = c
                .get("minecraft:instrument")
                .map(|v| {
                    let name = v
                        .as_str()
                        .ok_or_else(|| invalid("expected exported instrument reference"))?;
                    let bits = instruments
                        .get(name)
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("unknown item instrument"))?;
                    u32::from_str_radix(bits, 16)
                        .map(f32::from_bits)
                        .ok()
                        .filter(|v| v.is_finite() && *v >= 0.0)
                        .ok_or_else(|| invalid("invalid instrument duration bits"))
                })
                .transpose()?;
            let defaults = UseComponents {
                max_stack_size: optional_int(c, "minecraft:max_stack_size")?,
                max_damage: optional_int(c, "minecraft:max_damage")?,
                damage: optional_int(c, "minecraft:damage")?,
                unbreakable: c.get("minecraft:unbreakable").is_some(),
                consume_seconds: c
                    .get("minecraft:consumable")
                    .map(|v| number(v, "consume_seconds", 1.6))
                    .transpose()?,
                block_delay_seconds: c
                    .get("minecraft:blocks_attacks")
                    .map(|v| number(v, "block_delay_seconds", 0.0))
                    .transpose()?,
                kinetic_weapon: c.get("minecraft:kinetic_weapon").is_some(),
                instrument_seconds,
            };
            if defaults.max_stack_size.is_some_and(|v| v <= 0)
                || defaults.max_damage.is_some_and(|v| v < 0)
                || defaults.damage.is_some_and(|v| v < 0)
            {
                return Err(invalid("item component value out of range"));
            }
            items.push(ItemDefinition {
                id,
                name: name.to_owned(),
                duration,
                crossbow_release,
                defaults,
            });
        }
        if items.first().is_none_or(|i| i.name != "minecraft:air") {
            return Err(invalid("item registry must start with air"));
        }
        Ok(Self { items, names })
    }
    pub fn get(&self, id: ItemId) -> Option<&ItemDefinition> {
        self.items.get(id.0 as usize)
    }
    pub fn by_name(&self, name: &str) -> Option<&ItemDefinition> {
        self.get(*self.names.get(name)?)
    }
    pub fn items(&self) -> &[ItemDefinition] {
        &self.items
    }
}

/// Whether `state` (the text after the `[`, closing bracket
/// included) is a well-formed registry state suffix:
/// comma-separated `key=value` segments, each key and value
/// non-empty, with no nested brackets, control characters, or
/// empty segments. Keys may be namespaced
/// (`minecraft:direction=2`) and either side may use Bedrock's
/// quoted spelling (`"minecraft:cardinal_direction"="north"`);
/// unquoted keys/values are identifier-shaped (letters, digits,
/// `_`, `:`, `.`, `-`), so whitespace or a second `=` inside a
/// segment is malformed, not a state.
///
/// This mirrors `bedrock_held_use_animation`'s gate in
/// horizon-items exactly, so duration/release and pose identity
/// cannot disagree: bracket shape alone used to classify here,
/// so `minecraft:bow[foo]` / `minecraft:bow[ ]` held 72000 (and
/// `minecraft:crossbow[foo]` released on use-stop) while the
/// pose gate read the same names as plain `Item`. The copy is
/// local because horizon-items depends on this crate, so the
/// gate cannot be imported from there; moving it to a shared
/// crate is integrator work outside this file.
fn well_formed_state(state: &str) -> bool {
    let Some(inner) = state.strip_suffix(']') else {
        return false;
    };
    if inner.is_empty()
        || inner
            .chars()
            .any(|c| matches!(c, '[' | ']') || c.is_control())
    {
        return false;
    }
    inner.split(',').all(|segment| {
        let Some((key, value)) = segment.split_once('=') else {
            return false;
        };
        // Only ASCII-space padding (the `, ` separator
        // spelling) is dropped; Unicode whitespace (NBSP, em
        // space, ...) is not registry padding, matching the
        // pose gate.
        valid_state_token(key.trim_matches(' '), true)
            && valid_state_token(value.trim_matches(' '), false)
    })
}

/// One side of a state segment, mirroring the pose gate: either
/// side must name something (a punctuation/blank-only side is
/// not a state), a key is an identifier (optionally one
/// namespace colon, each side starting with a letter or `_`),
/// quoted or not, and a value is an identifier/number-shaped
/// token or a double-quoted string with no quote inside.
fn valid_state_token(token: &str, key: bool) -> bool {
    let quoted = token
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    let inner = quoted.unwrap_or(token);
    if !inner.bytes().any(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    if quoted.is_some() {
        if inner.contains('"') {
            return false;
        }
        if !key {
            return true;
        }
        // A quoted key keeps the identifier shape below; only
        // a quoted value may carry arbitrary string content.
    }
    let bytes = inner.as_bytes();
    if matches!(bytes.first(), Some(b':' | b'.'))
        || matches!(bytes.last(), Some(b':' | b'.' | b'-'))
        || (bytes.first() == Some(&b'-')
            && !bytes.get(1).is_some_and(u8::is_ascii_digit))
        || (key
            && !matches!(bytes.first(), Some(first)
                if first.is_ascii_alphabetic() || *first == b'_'))
    {
        return false;
    }
    let mut colons = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        if !(byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b':' | b'.' | b'-'))
        {
            return false;
        }
        if byte == b':' {
            colons += 1;
            if colons > 1
                || (key
                    && !matches!(bytes.get(index + 1), Some(next)
                        if next.is_ascii_alphabetic() || *next == b'_'))
            {
                return false;
            }
        }
    }
    true
}

/// The parsed Bedrock identity of one item name, borrowed from the
/// caller's string: duration/release queries classify from this alone
/// and never allocate the owned [`ItemDefinition`] name.
struct BedrockIdentity<'a> {
    identity: &'a str,
    namespace: Option<&'a str>,
    short: &'a str,
    vanilla: bool,
}

fn bedrock_identity(name: &str) -> BedrockIdentity<'_> {
    // Drop only a single well-formed `[state]` suffix, mirroring
    // `bedrock_held_use_animation`: `minecraft:bow[foo=bar]` and bare
    // `bow[minecraft:direction=2]` (colon inside the state) are the
    // vanilla bow, while `minecraft:bow[`, `minecraft:bow[]`,
    // `minecraft:bow[foo]junk`, and bracketed content naming no
    // `key=value` state (`minecraft:bow[foo]`, `minecraft:bow[ ]`)
    // must not acquire the subclass duration or crossbow release
    // by prefix alone.
    let (identity, malformed_state) = match name.split_once('[') {
        Some((head, state)) if well_formed_state(state) => (head, false),
        Some(_) => (name, true),
        None => (name, false),
    };
    let (namespace, short) = match identity.split_once(':') {
        Some((namespace, short)) => (Some(namespace), short),
        None => (None, identity),
    };
    BedrockIdentity {
        identity,
        namespace,
        short,
        vanilla: !malformed_state && matches!(namespace, None | Some("" | "minecraft")),
    }
}

/// The duration implementation one Bedrock identity classifies as:
/// only the vanilla namespace reads the subclass table.
fn bedrock_duration(identity: &BedrockIdentity<'_>) -> Duration {
    if !identity.vanilla {
        return Duration::Components;
    }
    match identity.short {
        "bow" | "crossbow" | "trident" => Duration::Constant(72000),
        "brush" => Duration::Constant(200),
        // Dyed form needs a real dye prefix, not any `*_bundle`
        // suffix: bare `_bundle`, `fake_bundle`, and
        // `silver_bundle` (Bedrock has no legacy silver bundle)
        // are not bundles — the exact sixteen-colour rule
        // `bedrock_held_use_animation` and the bundle weight
        // divisor apply, so duration and pose identity cannot
        // disagree.
        _ if identity.short == "bundle"
            || identity
                .short
                .strip_suffix("_bundle")
                .is_some_and(|colour| {
                    matches!(
                        colour,
                        "white"
                            | "orange"
                            | "magenta"
                            | "light_blue"
                            | "yellow"
                            | "lime"
                            | "pink"
                            | "gray"
                            | "light_gray"
                            | "cyan"
                            | "purple"
                            | "blue"
                            | "brown"
                            | "green"
                            | "red"
                            | "black"
                    )
                }) =>
        {
            Duration::Constant(200)
        }
        "spyglass" => Duration::Constant(1200),
        "ender_eye" | "eye_of_ender" => Duration::Constant(0),
        "goat_horn" => Duration::Instrument,
        _ => Duration::Components,
    }
}

/// The Bedrock-boundary form of one export row: the caller supplies the
/// component defaults it resolved from Bedrock data (consumable seconds,
/// shield `blocks_attacks` delay, kinetic-weapon presence, goat-horn
/// instrument seconds, stack/durability facts) and this module owns the
/// duration/release classification, so no caller restates the
/// 72000/200/1200/0 table or the crossbow-only release rule. `name` may be
/// bare (`bow`) or namespaced (`minecraft:bow`); dyed Bedrock bundles
/// classify with the bundle only under one of the sixteen dye spellings,
/// as their use animation does. Only the vanilla namespace classifies by
/// identity: an addon item that merely shares a short name (`custom:bow`,
/// `custom:red_bundle`) reads its components like Horizon's plain `Item`,
/// never the vanilla subclass table or the crossbow release. A single
/// well-formed `[state]` suffix is dropped before the namespace split
/// (the same registry spelling `bedrock_held_use_animation` accepts, so
/// duration/release and pose identity cannot disagree); a malformed
/// bracket suffix -- unclosed, empty, trailing junk, or content naming
/// no `key=value` state (`[ ]`, `[foo]`, `[=bar]`, `[123=bar]`) -- is
/// not a registry spelling and classifies as plain `Item`. Bedrock's
/// `eye_of_ender` is Java's `ender_eye`.
pub fn bedrock_definition(name: &str, defaults: UseComponents) -> ItemDefinition {
    let identity = bedrock_identity(name);
    ItemDefinition {
        // No Java registry position exists on the Bedrock boundary.
        id: ItemId(0),
        name: match identity.namespace {
            None | Some("") => format!("minecraft:{}", identity.short),
            Some(_) => identity.identity.to_owned(),
        },
        duration: bedrock_duration(&identity),
        crossbow_release: identity.vanilla && identity.short == "crossbow",
        defaults,
    }
}

/// `ItemStack.getUseDuration` for one Bedrock item: the single owner of the
/// held-use duration table (consumable seconds truncated, instrument
/// seconds floored, shield/kinetic hold 72000, bow/crossbow/trident 72000,
/// bundle/brush 200, spyglass 1200, ender eye and plain items 0).
/// Classifies from the borrowed name only: building the owned
/// definition (and its `String`) per query was pure allocation, as
/// nothing here reads the canonical name beyond the air identity,
/// which is exactly a vanilla `air` short name once any well-formed
/// state is dropped (`custom:air` and malformed `minecraft:air[foo]`
/// are not empty and still read their components).
pub fn bedrock_use_duration(name: &str, defaults: UseComponents) -> i32 {
    let identity = bedrock_identity(name);
    if identity.vanilla && identity.short == "air" {
        return 0;
    }
    duration_ticks(bedrock_duration(&identity), &defaults)
}

/// `ItemStack.useOnRelease` for one Bedrock item: only the crossbow.
/// Allocation-free like [`bedrock_use_duration`]; a vanilla crossbow
/// identity is never the empty air stack the definition path checked.
pub fn bedrock_use_on_release(name: &str) -> bool {
    let identity = bedrock_identity(name);
    identity.vanilla && identity.short == "crossbow"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn components() -> UseComponents {
        UseComponents::default()
    }

    #[test]
    fn bedrock_duration_classification_matches_the_export_rows() {
        for name in ["bow", "minecraft:crossbow", "trident", "shield"] {
            let defaults = UseComponents {
                block_delay_seconds: (name == "shield").then_some(0.25),
                ..components()
            };
            assert_eq!(bedrock_use_duration(name, defaults), 72000, "{name}");
        }
        for name in ["bundle", "red_bundle", "brush"] {
            assert_eq!(bedrock_use_duration(name, components()), 200, "{name}");
        }
        assert_eq!(bedrock_use_duration("spyglass", components()), 1200);
        assert_eq!(bedrock_use_duration("ender_eye", components()), 0);
        assert_eq!(bedrock_use_duration("stone", components()), 0);
        assert_eq!(bedrock_use_duration("minecraft:air", components()), 0);
        // Kinetic-weapon component holds until released, like blocks_attacks.
        let kinetic = UseComponents {
            kinetic_weapon: true,
            ..components()
        };
        assert_eq!(bedrock_use_duration("spear", kinetic), 72000);
    }

    #[test]
    fn bedrock_consumable_and_instrument_seconds_convert_like_horizon() {
        let eat = UseComponents {
            consume_seconds: Some(1.6),
            ..components()
        };
        assert_eq!(bedrock_use_duration("apple", eat), 32);
        let kelp = UseComponents {
            consume_seconds: Some(0.8),
            ..components()
        };
        assert_eq!(bedrock_use_duration("dried_kelp", kelp), 16);
        let honey = UseComponents {
            consume_seconds: Some(2.0),
            ..components()
        };
        assert_eq!(bedrock_use_duration("honey_bottle", honey), 40);
        // Instrument seconds floor after the float multiply; a horn with no
        // resolved instrument has no duration, never a guessed one.
        let horn = UseComponents {
            instrument_seconds: Some(7.0),
            ..components()
        };
        assert_eq!(bedrock_use_duration("goat_horn", horn), 140);
        assert_eq!(bedrock_use_duration("goat_horn", components()), 0);
    }

    #[test]
    fn bedrock_release_and_stackability() {
        assert!(bedrock_use_on_release("minecraft:crossbow"));
        for name in ["bow", "trident", "shield", "apple", "air"] {
            assert!(!bedrock_use_on_release(name), "{name}");
        }
        let stone = bedrock_definition(
            "stone",
            UseComponents {
                max_stack_size: Some(64),
                ..components()
            },
        );
        assert_eq!(stone.name(), "minecraft:stone");
        assert!(stone.stack(64).is_stackable());
        assert_eq!(stone.stack(0).max_stack_size(), 1);
        let sword = bedrock_definition(
            "diamond_sword",
            UseComponents {
                max_stack_size: Some(1),
                max_damage: Some(1561),
                damage: Some(0),
                ..components()
            },
        );
        assert!(!sword.stack(1).is_stackable());
        // A damaged damageable stack is not stackable even at max 16.
        let mut worn = bedrock_definition(
            "brush",
            UseComponents {
                max_stack_size: Some(16),
                max_damage: Some(64),
                damage: Some(3),
                ..components()
            },
        )
        .stack(1);
        assert!(!worn.is_stackable());
        worn.components.damage = Some(0);
        assert!(worn.is_stackable());
    }

    #[test]
    fn foreign_namespace_and_bedrock_eye_name_do_not_classify_as_vanilla() {
        // An addon item sharing a vanilla short name reads its
        // components, never the vanilla subclass table or release.
        assert_eq!(bedrock_use_duration("custom:bow", components()), 0);
        assert_eq!(bedrock_use_duration("custom:red_bundle", components()), 0);
        assert!(!bedrock_use_on_release("custom:crossbow"));
        let eat = UseComponents {
            consume_seconds: Some(1.6),
            ..components()
        };
        assert_eq!(bedrock_use_duration("custom:bow", eat), 32);
        // Bedrock's eye_of_ender is Java's ender_eye: its constant 0
        // wins over any consumable component fact.
        assert_eq!(bedrock_use_duration("eye_of_ender", eat), 0);
        assert_eq!(bedrock_use_duration("minecraft:eye_of_ender", eat), 0);
        // Corrupt negative seconds never yield a negative duration.
        let bad = UseComponents {
            consume_seconds: Some(-1.6),
            ..components()
        };
        assert_eq!(bedrock_use_duration("apple", bad), 0);
        let bad_horn = UseComponents {
            instrument_seconds: Some(-7.0),
            ..components()
        };
        assert_eq!(bedrock_use_duration("goat_horn", bad_horn), 0);
        // Non-finite seconds are corrupt boundary facts: no
        // duration, never a saturated never-completing hold.
        for seconds in [f32::INFINITY, f32::NAN] {
            let bad = UseComponents {
                consume_seconds: Some(seconds),
                ..components()
            };
            assert_eq!(bedrock_use_duration("apple", bad), 0);
            let bad_horn = UseComponents {
                instrument_seconds: Some(seconds),
                ..components()
            };
            assert_eq!(bedrock_use_duration("goat_horn", bad_horn), 0);
        }
        // A huge *finite* value saturates the tick cast just
        // like infinity (200M seconds is 4e9 ticks, past i32),
        // so it is corrupt boundary data too, not an
        // i32::MAX hold; a large representable value still
        // converts exactly.
        for seconds in [200_000_000.0, f32::MAX] {
            let bad = UseComponents {
                consume_seconds: Some(seconds),
                ..components()
            };
            assert_eq!(bedrock_use_duration("apple", bad), 0, "{seconds}");
            let bad_horn = UseComponents {
                instrument_seconds: Some(seconds),
                ..components()
            };
            assert_eq!(
                bedrock_use_duration("goat_horn", bad_horn),
                0,
                "{seconds}"
            );
        }
        let long_eat = UseComponents {
            consume_seconds: Some(100_000_000.0),
            ..components()
        };
        assert_eq!(bedrock_use_duration("apple", long_eat), 2_000_000_000);
        // A corrupt block delay grants no shield hold, while a
        // valid zero delay still does and a kinetic weapon
        // holds regardless of the delay fact.
        for delay in [-0.25, f32::INFINITY, f32::NAN] {
            let bad = UseComponents {
                block_delay_seconds: Some(delay),
                ..components()
            };
            assert_eq!(bedrock_use_duration("shield", bad), 0, "{delay}");
        }
        let shield = UseComponents {
            block_delay_seconds: Some(0.0),
            ..components()
        };
        assert_eq!(bedrock_use_duration("shield", shield), 72000);
        let kinetic = UseComponents {
            block_delay_seconds: Some(f32::NAN),
            kinetic_weapon: true,
            ..components()
        };
        assert_eq!(bedrock_use_duration("spear", kinetic), 72000);
        // Bare `_bundle` has no dye prefix and is not a bundle,
        // matching the held-use animation identity guard.
        assert_eq!(bedrock_use_duration("_bundle", components()), 0);
        assert_eq!(
            bedrock_use_duration("minecraft:_bundle", components()),
            0
        );
    }

    #[test]
    fn bedrock_bundle_and_state_identity_match_the_animation_gate() {
        // Only the plain bundle and the sixteen dyed spellings hold
        // 200; a `*_bundle` suffix alone is a plain Item (no legacy
        // silver bundle in Bedrock), matching the pose/weight gates.
        for colour in [
            "white", "orange", "magenta", "light_blue", "yellow", "lime",
            "pink", "gray", "light_gray", "cyan", "purple", "blue",
            "brown", "green", "red", "black",
        ] {
            let name = format!("minecraft:{colour}_bundle");
            assert_eq!(bedrock_use_duration(&name, components()), 200, "{name}");
        }
        for name in ["fake_bundle", "minecraft:fake_bundle", "silver_bundle"] {
            assert_eq!(bedrock_use_duration(name, components()), 0, "{name}");
        }
        // A well-formed `[state]` registry spelling is the same
        // vanilla item for duration, release, and definition name.
        assert_eq!(
            bedrock_use_duration("minecraft:bow[foo=bar]", components()),
            72000
        );
        assert_eq!(
            bedrock_use_duration("bow[minecraft:direction=2]", components()),
            72000
        );
        assert!(bedrock_use_on_release("minecraft:crossbow[charged=true]"));
        // Real registry/Bedrock state spellings still drop:
        // several segments, ASCII-space padding after the comma,
        // the quoted key/value form, and number-shaped values --
        // the same spellings the pose gate accepts.
        for name in [
            "minecraft:bow[foo=bar,baz=1]",
            "minecraft:bow[foo=bar, baz=1]",
            "minecraft:bow[\"minecraft:cardinal_direction\"=\"north\"]",
            "minecraft:bow[foo=-1]",
            "minecraft:bow[foo=1.5]",
        ] {
            assert_eq!(bedrock_use_duration(name, components()), 72000, "{name}");
        }
        assert_eq!(
            bedrock_definition("minecraft:bow[foo=bar]", components()).name(),
            "minecraft:bow"
        );
        // Malformed brackets are not a registry spelling: plain Item,
        // reading components, never the subclass table or release.
        for name in [
            "minecraft:bow[",
            "minecraft:bow[]",
            "minecraft:bow[foo]junk",
            "minecraft:bow[foo][bar]",
            // Bracket shape alone is not a state: content naming
            // no `key=value` segment (blank, key-only, empty
            // key/value, doubled `=`, empty segment, whitespace
            // inside a token, Unicode padding, punctuation-only
            // or non-identifier sides) is not the registry
            // spelling the pose gate accepts, so it must not
            // hold 72000 here either.
            "minecraft:bow[ ]",
            "minecraft:bow[foo]",
            "minecraft:bow[=bar]",
            "minecraft:bow[foo=]",
            "minecraft:bow[foo==bar]",
            "minecraft:bow[foo=bar,]",
            "minecraft:bow[,foo=bar]",
            "minecraft:bow[foo=bar,,baz=1]",
            "minecraft:bow[foo bar=baz]",
            "minecraft:bow[foo=bar baz]",
            "minecraft:bow[\u{a0}foo=bar]",
            "minecraft:bow[foo=bar\u{a0}]",
            "minecraft:bow[...=---]",
            "minecraft:bow[\" \"=\" \"]",
            "minecraft:bow[123=bar]",
            "minecraft:bow[a:b:c=bar]",
            "minecraft:bow[:foo=bar]",
            "minecraft:bow[foo:=bar]",
            "minecraft:bow[.foo=bar]",
            "minecraft:bow[foo=bar.]",
            "minecraft:bow[foo=-bar]",
        ] {
            assert_eq!(bedrock_use_duration(name, components()), 0, "{name}");
        }
        assert!(!bedrock_use_on_release("minecraft:crossbow[charged=true]junk"));
        // Content-malformed state grants no crossbow release
        // either, and the definition name keeps the suffix
        // instead of canonicalizing to the vanilla item.
        assert!(!bedrock_use_on_release("minecraft:crossbow[foo]"));
        assert_eq!(
            bedrock_definition("minecraft:bow[foo]", components()).name(),
            "minecraft:bow[foo]"
        );
        let eat = UseComponents {
            consume_seconds: Some(1.6),
            ..components()
        };
        assert_eq!(bedrock_use_duration("minecraft:bow[", eat), 32);
    }

    #[test]
    fn bedrock_air_identity_still_empties_the_allocation_free_query() {
        // The duration query no longer builds the owned definition,
        // so the empty-stack air rule is restated on the borrowed
        // identity: vanilla `air` (bare, namespaced, or carrying a
        // well-formed state) has no duration even with a consumable
        // fact, exactly as the definition path's `is_empty` read it.
        let eat = UseComponents {
            consume_seconds: Some(1.6),
            ..components()
        };
        for name in ["air", "minecraft:air", "air[foo=bar]", "minecraft:air[foo=bar]"] {
            assert_eq!(bedrock_use_duration(name, eat), 0, "{name}");
            assert_eq!(
                bedrock_definition(name, eat).stack(1).use_duration(),
                0,
                "{name}"
            );
        }
        // A foreign or malformed-state `air` is not the empty stack:
        // it reads its components on both paths.
        for name in ["custom:air", "minecraft:air[foo]", "air[foo]"] {
            assert_eq!(bedrock_use_duration(name, eat), 32, "{name}");
            assert_eq!(
                bedrock_definition(name, eat).stack(1).use_duration(),
                32,
                "{name}"
            );
        }
        // Release agrees with the definition path on the identities
        // the allocation-free query now classifies by itself.
        for name in [
            "crossbow",
            "minecraft:crossbow[charged=true]",
            "custom:crossbow",
            "minecraft:crossbow[foo]",
            "minecraft:air",
        ] {
            assert_eq!(
                bedrock_use_on_release(name),
                bedrock_definition(name, components())
                    .stack(1)
                    .use_on_release(),
                "{name}"
            );
        }
    }

    #[test]
    fn java_export_rows_still_decode() {
        let value = serde_json::json!({
            "schema": 1,
            "DataVersion": DATA_VERSION,
            "instruments": {
                "minecraft:ponder_goat_horn":
                    format!("{:x}", 7.0f32.to_bits()),
            },
            "items": [
                {"id": 0, "name": "minecraft:air",
                 "duration_impl": "Item", "release_impl": "Item",
                 "components": {}},
                {"id": 1, "name": "minecraft:crossbow",
                 "duration_impl": "CrossbowItem",
                 "release_impl": "CrossbowItem",
                 "components": {"minecraft:max_stack_size": 1,
                                "minecraft:max_damage": 465,
                                "minecraft:damage": 0}},
                {"id": 2, "name": "minecraft:goat_horn",
                 "duration_impl": "InstrumentItem",
                 "release_impl": "Item",
                 "components": {
                     "minecraft:instrument":
                         "minecraft:ponder_goat_horn"}},
            ],
        });
        let catalog = ItemUseCatalog::from_json(&value).unwrap();
        let crossbow = catalog.by_name("minecraft:crossbow").unwrap();
        assert_eq!(crossbow.id().raw(), 1);
        assert_eq!(crossbow.stack(1).use_duration(), 72000);
        assert!(crossbow.stack(1).use_on_release());
        let horn = catalog.by_name("minecraft:goat_horn").unwrap();
        assert_eq!(horn.stack(1).use_duration(), 140);
        assert_eq!(catalog.items().len(), 3);
        // A version-mismatched export is refused, never partially read.
        let mut bad = value.clone();
        bad["DataVersion"] = serde_json::json!(0);
        assert!(ItemUseCatalog::from_json(&bad).is_err());
        // A present-but-non-object consumable is malformed, not a
        // silent 1.6s default; negative seconds are refused too.
        let mut bad = value.clone();
        bad["items"][1]["components"]["minecraft:consumable"] =
            serde_json::json!(true);
        assert!(ItemUseCatalog::from_json(&bad).is_err());
        let mut bad = value.clone();
        bad["items"][1]["components"]["minecraft:consumable"] =
            serde_json::json!({"consume_seconds": -1.0});
        assert!(ItemUseCatalog::from_json(&bad).is_err());
    }
}
