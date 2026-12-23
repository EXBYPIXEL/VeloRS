//! LivingEntity query/refresh dispatch over registered live attribute storage.
use crate::{
    attribute_map::ValueKind,
    attribute_updates::{self, UpdateWorld, UpdatedAttribute},
    attributes::{
        entity::bedrock_player_attribute,
        live::{BedrockLiveAttributes, Error, Handle, Key, LiveAttributes},
    },
    object_open_set::CursorError,
};

/// Entity handles keep a captured map alive even if a callback changes the
/// entity's current attributes. Map and instance accessors are direct storage
/// reads; virtual entity methods remain explicit dispatch points.
pub trait LiveAttributeWorld: UpdateWorld<Key> {
    type Identity: FnMut() -> i32;
    fn get_attributes(&mut self) -> Result<Self::Attributes, Self::Error>;
    fn live_attributes(&self, map: Self::Attributes) -> &LiveAttributes<Self::Identity>;
    fn live_attributes_mut(&mut self, map: Self::Attributes)
    -> &mut LiveAttributes<Self::Identity>;
    /// Resolve the queued instance itself, including an instance from another
    /// map if a caller has explicitly placed it in this map's pending set.
    fn instance_attribute(&self, instance: Option<Handle>) -> Result<Key, Self::Error>;
    fn attribute_error(error: Error) -> Self::Error;
    fn cursor_error(error: CursorError) -> Self::Error;
    fn dispatch_attribute_updated(&mut self, attribute: Key) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        attribute_updates::updated(self, attribute)
    }
}

/// Registered holder names are unique in a catalog. This classifier is for
/// registered attributes; custom holder dispatch can implement UpdateWorld.
pub fn kind(attribute: &Key) -> UpdatedAttribute {
    match attribute.name() {
        "minecraft:max_health" => UpdatedAttribute::MaxHealth,
        "minecraft:max_absorption" => UpdatedAttribute::MaxAbsorption,
        "minecraft:scale" => UpdatedAttribute::Scale,
        "minecraft:waypoint_transmit_range" => UpdatedAttribute::WaypointRange,
        _ => UpdatedAttribute::Other,
    }
}

/// Base body of getAttributeValue/getAttributeBaseValue, including the virtual
/// getAttributes call. Querying defaults does not create instances.
pub fn value<W: LiveAttributeWorld>(
    world: &mut W,
    attribute: Option<Key>,
    kind: ValueKind,
) -> Result<f64, W::Error> {
    let map = world.get_attributes()?;
    value_in(world, map, attribute, kind)
}

/// Query an already captured map, as used by waypoint updates after their
/// direct attributes-field read. This does not call virtual getAttributes.
pub fn value_in<W: LiveAttributeWorld>(
    world: &mut W,
    map: W::Attributes,
    attribute: Option<Key>,
    kind: ValueKind,
) -> Result<f64, W::Error> {
    world
        .live_attributes_mut(map)
        .value(attribute, kind)
        .map_err(W::attribute_error)
}

/// Base private refresh body for concrete registered AttributeMaps. Callbacks
/// may change map selection or mutate the captured pending set. Clear that set
/// only after the live cursor and every attribute callback finish successfully.
pub fn refresh<W: LiveAttributeWorld>(world: &mut W) -> Result<(), W::Error> {
    let map = world.get_attributes()?;
    let mut cursor = world.live_attributes(map).updates().cursor();
    while cursor.has_next() {
        let instance = world
            .live_attributes(map)
            .updates()
            .next(&mut cursor)
            .map_err(W::cursor_error)?;
        let attribute = world.instance_attribute(instance)?;
        world.dispatch_attribute_updated(attribute)?;
    }
    world.live_attributes_mut(map).updates_mut().clear();
    Ok(())
}

/// Bedrock harmonization: the live server stores attribute bases as
/// short-name overrides (`max_health`, `scale`, ...) instead of a
/// registered `LiveAttributes` map, and the wire names differ for two
/// of them (`minecraft:health` is Horizon's `max_health`,
/// `minecraft:absorption` its `max_absorption`). Classification is
/// owned by `attribute_updates::bedrock_kind` (table-resolved, so a
/// foreign namespace like `custom:max_health` never canonicalizes
/// into a Horizon consequence); this is only the refresh-side name.
pub fn bedrock_kind(name: &str) -> UpdatedAttribute {
    attribute_updates::bedrock_kind(name)
}

/// Resource-location identity of a name the supplier table does
/// not carry: `Identifier::parse` defaults a bare or empty
/// namespace to `minecraft`, so `foo`, `:foo` and `minecraft:foo`
/// are one attribute (lower-cased first, as Bedrock attribute
/// names resolve case-insensitively), while a foreign namespace
/// (`custom:foo`) and malformed spellings keep their own
/// lower-cased identity and never merge. Malformed is whatever
/// `Identifier::parse` refuses — an extra or trailing colon, an
/// invalid namespace (`..`, one containing `/`), or a character
/// outside the namespace/path charsets (`foo bar`, `foo!`):
/// canonicalising those by prefix alone merged `foo bar`,
/// `:foo bar` and `minecraft:foo bar` into one attribute even
/// though none of them is a resource location at all. The empty
/// name keeps its own identity too: `parse("")` is `minecraft:`,
/// but the trailing-colon spellings that would spell that out
/// (`minecraft:`, `:`) are refused, so they must not merge
/// with it.
fn unknown_identity(name: &str) -> std::borrow::Cow<'_, str> {
    if name.is_empty() {
        return std::borrow::Cow::Borrowed(name);
    }
    // Already-lowercase names borrow instead of allocating a
    // lower-cased copy: this runs per pending entry in
    // `bedrock_refresh` and per stored key in `bedrock_value`'s
    // alias scan, where the identity usually is the name itself.
    let lowered = if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(name.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    match horizon_core::identifier::Identifier::borrowed_parse_parts(&lowered) {
        // An explicit namespace means the parse only split at the
        // colon, so `lowered` already is `"{namespace}:{path}"`;
        // return it instead of formatting a second allocation.
        // Bare and empty-namespace spellings are shorter than
        // that form and still take the `format!` below.
        Some((namespace, path)) if namespace.len() + path.len() + 1 == lowered.len() => lowered,
        Some((namespace, path)) => std::borrow::Cow::Owned(format!("{namespace}:{path}")),
        None => lowered,
    }
}

/// Bedrock form of `value_in` over the stored override map: the
/// already-stored override wins, a missing or non-finite (corrupt
/// restore) override reads as the registered default, exactly as
/// querying an attribute with no instance reads its base. Querying
/// never creates an entry.
///
/// Identity is the table-resolved attribute, not the spelling, as
/// in `bedrock_refresh`: a base stored under a wire alias
/// (`minecraft:absorption`), an upper-case spelling, or the
/// namespaced form is the same attribute a canonical query
/// (`max_absorption`) asks for, and vice versa. The canonical
/// short-name key is the storage owner and wins over a stray alias
/// duplicate; a non-finite entry is corrupt and treated as absent
/// at every step, so it cannot shadow a finite alias. A name the
/// table does not carry never resolves into a supplier attribute,
/// but it still reads by resource-location identity (see
/// `unknown_identity`), so a value stored as `minecraft:foo` is
/// the value a `foo` or `:foo` query asks for. The query spelling
/// itself never changes the answer: Horizon holds one instance
/// per attribute identity, so duplicate alias entries resolve the
/// same way (canonical key first, then smallest alias key)
/// whichever spelling asks.
pub fn bedrock_value(
    overrides: &BedrockLiveAttributes,
    name: &str,
    default: f64,
) -> f64 {
    let finite = |key: &str| {
        overrides
            .get(key)
            .copied()
            .map(f64::from)
            .filter(|value| value.is_finite())
    };
    let Some(row) = bedrock_player_attribute(name) else {
        // The canonical identity key is the storage owner, as the
        // canonical short name is for a supplier row: checking the
        // exact query spelling first made the same attribute read
        // different values under different spellings when duplicate
        // alias entries existed (`foo` vs `minecraft:foo`).
        let identity = unknown_identity(name);
        if let Some(value) = finite(&identity) {
            return value;
        }
        // Same identity, other spelling: smallest key first so
        // duplicate alias entries resolve deterministically, not
        // by hash order. A supplier-row key can never share this
        // identity, and is excluded explicitly so it cannot leak.
        let mut alias: Option<(&String, f64)> = None;
        for (key, value) in overrides.iter() {
            if !value.is_finite()
                || bedrock_player_attribute(key).is_some()
                || unknown_identity(key) != identity
            {
                continue;
            }
            if alias.is_none_or(|(best, _)| key < best) {
                alias = Some((key, f64::from(*value)));
            }
        }
        return alias.map_or(default, |(_, value)| value);
    };
    if let Some(value) = finite(row.name).or_else(|| finite(row.wire_name)) {
        return value;
    }
    // Any other spelling of the same row (upper case, empty
    // namespace, bare wire name): smallest key first so duplicate
    // alias entries resolve deterministically, not by hash order
    // and not by which spelling the query used — an exact-spelling
    // check here made `SCALE` read its own duplicate while
    // `scale` read the smallest alias of the same attribute.
    let mut alias: Option<(&String, f64)> = None;
    for (key, value) in overrides.iter() {
        if !value.is_finite()
            || bedrock_player_attribute(key).map(|r| r.name) != Some(row.name)
        {
            continue;
        }
        if alias.is_none_or(|(best, _)| key < best) {
            alias = Some((key, f64::from(*value)));
        }
    }
    alias.map_or(default, |(_, value)| value)
}

/// Bedrock form of `refresh`: drain the pending attribute names,
/// dispatch each consequence through `attribute_updates::updated`
/// under its canonical Horizon name so Bedrock wire aliases
/// (`minecraft:health`) still clamp, and clear the queue only
/// after every dispatch ran. Returns how many distinct attributes
/// were dispatched.
///
/// Horizon coalesces its pending set by attribute identity, not by
/// spelling: `minecraft:health`, `max_health` and `MAX_HEALTH` are
/// one pending max-health update, and `minecraft:movement` is the
/// same attribute as `movement_speed`. Coalescing therefore keys
/// on the table-resolved canonical name (first-seen order kept);
/// a name the table does not carry — including a foreign namespace
/// like `custom:max_health` — keeps its own resource-location
/// identity (`unknown_identity`) and never merges into a Horizon
/// consequence. Unknown names still coalesce by that identity
/// (`custom:Foo` is `custom:foo`; `foo`, `:foo` and
/// `minecraft:foo` are one), so one pending update is never
/// dispatched or counted twice for spelling alone.
pub fn bedrock_refresh(
    pending: &mut Vec<String>,
    world: &mut attribute_updates::BedrockAttributeUpdate<'_>,
) -> usize {
    // Supplier canonical names are `&'static str` and an
    // already-lowercase unknown identity is the pending name
    // itself, so borrow both instead of allocating a `String`
    // for every pending entry, duplicates included; only a
    // canonical form that differs from its spelling owns.
    // First-seen order, the distinct count and the dispatched
    // names are unchanged.
    let mut seen: Vec<std::borrow::Cow<'_, str>> = Vec::new();
    for name in pending.iter() {
        let canonical = bedrock_player_attribute(name).map_or_else(
            || unknown_identity(name),
            |row| std::borrow::Cow::Borrowed(row.name),
        );
        if !seen.contains(&canonical) {
            seen.push(canonical);
        }
    }
    for name in &seen {
        attribute_updates::bedrock_updated(name, world);
    }
    let dispatched = seen.len();
    // `seen` may borrow pending names; release it before clear.
    drop(seen);
    pending.clear();
    dispatched
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn bedrock_value_reads_override_or_default_without_creating() {
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert("scale".to_string(), 2.0f32);
        overrides.insert("max_absorption".to_string(), f32::NAN);
        assert_eq!(bedrock_value(&overrides, "scale", 1.0), 2.0);
        assert_eq!(bedrock_value(&overrides, "max_absorption", 0.0), 0.0);
        assert_eq!(bedrock_value(&overrides, "waypoint_transmit_range", 0.0), 0.0);
        assert_eq!(overrides.iter().count(), 2);
        overrides.insert("scale".into(), f32::INFINITY);
        assert_eq!(bedrock_value(&overrides, "scale", 1.0), 1.0);
    }

    #[test]
    fn bedrock_kind_maps_wire_aliases() {
        assert_eq!(bedrock_kind("minecraft:health"), UpdatedAttribute::MaxHealth);
        assert_eq!(bedrock_kind("max_health"), UpdatedAttribute::MaxHealth);
        assert_eq!(
            bedrock_kind("minecraft:absorption"),
            UpdatedAttribute::MaxAbsorption
        );
        assert_eq!(bedrock_kind("minecraft:scale"), UpdatedAttribute::Scale);
        assert_eq!(
            bedrock_kind("waypoint_transmit_range"),
            UpdatedAttribute::WaypointRange
        );
        assert_eq!(bedrock_kind("movement_speed"), UpdatedAttribute::Other);
    }

    #[test]
    fn bedrock_refresh_coalesces_dispatches_and_clears() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 2.0,
            waypoint_range: 32.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        let mut pending = vec![
            "minecraft:health".to_string(),
            "max_absorption".to_string(),
            "minecraft:health".to_string(),
            "scale".to_string(),
            "waypoint_transmit_range".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 4);
        assert!(pending.is_empty());
        assert_eq!(health, 10.0);
        assert_eq!(absorption, 2.0);
        assert_eq!(dimensions, (1.2, 3.6));
        assert!(tracked);
    }

    #[test]
    fn bedrock_refresh_coalesces_by_attribute_not_spelling() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        // Wire alias, short name and upper-case spelling are one
        // max-health update; the movement wire alias is the same
        // attribute as its short name. A foreign namespace is its
        // own identity and must not merge into max_health.
        let mut pending = vec![
            "minecraft:health".to_string(),
            "max_health".to_string(),
            "MAX_HEALTH".to_string(),
            "minecraft:movement".to_string(),
            "movement_speed".to_string(),
            "custom:max_health".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 3);
        assert!(pending.is_empty());
        assert_eq!(health, 10.0);
    }

    #[test]
    fn bedrock_value_resolves_alias_spellings_by_identity() {
        let mut overrides = BedrockLiveAttributes::new();
        // Stored under the wire alias, queried by canonical name,
        // and the reverse; upper-case storage resolves too.
        overrides.insert("minecraft:absorption".into(), 6.0f32);
        assert_eq!(bedrock_value(&overrides, "max_absorption", 0.0), 6.0);
        assert_eq!(bedrock_value(&overrides, "MAX_ABSORPTION", 0.0), 6.0);
        overrides.insert("SCALE".into(), 3.0f32);
        assert_eq!(bedrock_value(&overrides, "minecraft:scale", 1.0), 3.0);
        // Canonical key is the storage owner over a stray alias
        // duplicate, whichever spelling the query uses.
        overrides.insert("scale".into(), 2.0f32);
        assert_eq!(bedrock_value(&overrides, "minecraft:scale", 1.0), 2.0);
        assert_eq!(bedrock_value(&overrides, "scale", 1.0), 2.0);
        // A corrupt canonical entry cannot shadow a finite alias.
        overrides.insert("scale".into(), f32::NAN);
        assert_eq!(bedrock_value(&overrides, "scale", 1.0), 3.0);
        // A foreign namespace never resolves into the supplier row,
        // and querying it reads only its exact key.
        let mut foreign = BedrockLiveAttributes::new();
        foreign.insert("custom:scale".into(), 9.0f32);
        assert_eq!(bedrock_value(&foreign, "scale", 1.0), 1.0);
        assert_eq!(bedrock_value(&foreign, "custom:scale", 1.0), 9.0);
        assert_eq!(foreign.iter().count(), 1);
    }

    #[test]
    fn bedrock_refresh_coalesces_unknown_names_case_insensitively() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        let mut pending = vec![
            "custom:Foo".to_string(),
            "custom:foo".to_string(),
            "CUSTOM:FOO".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 1);
        assert!(pending.is_empty());
        assert_eq!(health, 20.0);
    }

    #[test]
    fn bedrock_unknown_names_share_identifier_identity() {
        // Bare, empty-namespace and minecraft: spellings are one
        // resource location: a value stored under one spelling is
        // read by the others, and a corrupt exact entry cannot
        // shadow the finite alias. A foreign namespace stays its
        // own attribute in both directions.
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert("minecraft:foo".into(), 7.0f32);
        overrides.insert("custom:Foo".into(), 9.0f32);
        assert_eq!(bedrock_value(&overrides, "foo", 0.0), 7.0);
        assert_eq!(bedrock_value(&overrides, ":FOO", 0.0), 7.0);
        assert_eq!(bedrock_value(&overrides, "custom:foo", 0.0), 9.0);
        overrides.insert("foo".into(), f32::NAN);
        assert_eq!(bedrock_value(&overrides, "foo", 0.0), 7.0);
        // The same identity coalesces pending updates: three
        // spellings of minecraft:foo plus custom:foo dispatch as
        // two distinct attributes, neither a Horizon consequence.
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        let mut pending = vec![
            "foo".to_string(),
            ":foo".to_string(),
            "minecraft:FOO".to_string(),
            "custom:foo".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 2);
        assert!(pending.is_empty());
        assert_eq!(health, 20.0);
    }

    #[test]
    fn bedrock_value_duplicate_aliases_read_same_under_every_spelling() {
        // One attribute identity, duplicate alias entries, no
        // canonical/wire key: every spelling resolves to the
        // smallest alias key, never to the query's own spelling.
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert(":scale".into(), 5.0f32);
        overrides.insert("SCALE".into(), 3.0f32);
        for spelling in ["scale", "minecraft:scale", "SCALE", ":scale"] {
            assert_eq!(bedrock_value(&overrides, spelling, 1.0), 5.0);
        }
        // Unknown names: the canonical identity key owns the
        // value over a stray bare/upper-case duplicate.
        let mut unknown = BedrockLiveAttributes::new();
        unknown.insert("foo".into(), 5.0f32);
        unknown.insert("minecraft:foo".into(), 7.0f32);
        unknown.insert("custom:Foo".into(), 9.0f32);
        unknown.insert("custom:foo".into(), 1.0f32);
        for spelling in ["foo", ":foo", "minecraft:FOO"] {
            assert_eq!(bedrock_value(&unknown, spelling, 0.0), 7.0);
        }
        for spelling in ["custom:foo", "custom:Foo", "CUSTOM:FOO"] {
            assert_eq!(bedrock_value(&unknown, spelling, 0.0), 1.0);
        }
    }

    #[test]
    fn bedrock_malformed_unknown_names_never_merge() {
        // `foo bar` is no resource location (`Identifier::parse`
        // refuses the space), so neither the bare nor the
        // empty-namespace spelling may read the value stored
        // under `minecraft:foo bar`; each malformed spelling
        // keeps its own (case-insensitive) identity. A valid
        // slashed path still canonicalises as before.
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert("minecraft:foo bar".into(), 7.0f32);
        overrides.insert("minecraft:foo/bar".into(), 5.0f32);
        overrides.insert("".into(), 1.0f32);
        overrides.insert("minecraft:".into(), 2.0f32);
        overrides.insert(":".into(), 3.0f32);
        assert_eq!(bedrock_value(&overrides, "foo bar", 0.0), 0.0);
        assert_eq!(bedrock_value(&overrides, ":foo bar", 0.0), 0.0);
        assert_eq!(bedrock_value(&overrides, "MINECRAFT:FOO BAR", 0.0), 7.0);
        assert_eq!(bedrock_value(&overrides, "foo/bar", 0.0), 5.0);
        assert_eq!(bedrock_value(&overrides, ":foo/bar", 0.0), 5.0);
        // The empty name and the refused trailing-colon
        // spellings are three identities, not one `minecraft:`.
        assert_eq!(bedrock_value(&overrides, "", 0.0), 1.0);
        assert_eq!(bedrock_value(&overrides, "minecraft:", 0.0), 2.0);
        assert_eq!(bedrock_value(&overrides, ":", 0.0), 3.0);
        // Pending malformed spellings coalesce only with
        // themselves: `foo bar`/`FOO BAR` are one, the
        // namespaced and empty-namespace forms are their own.
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        let mut pending = vec![
            "foo bar".to_string(),
            "FOO BAR".to_string(),
            "minecraft:foo bar".to_string(),
            ":foo bar".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 3);
        assert!(pending.is_empty());
        assert_eq!(health, 20.0);
    }

    #[test]
    fn bedrock_refresh_empty_and_heavily_duplicated_pending() {
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 2.0,
            waypoint_range: 32.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        // Nothing pending: nothing dispatched, world untouched.
        let mut pending: Vec<String> = Vec::new();
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 0);
        assert_eq!(health, 20.0);
        assert_eq!(dimensions, (0.6, 1.8));
        assert!(!tracked);
        // Many spellings of the same supplier attributes plus
        // explicit-namespace and default-namespace unknowns
        // still coalesce to one dispatch per identity: the
        // three supplier rows, `custom:foo` and
        // `minecraft:foo` are five distinct attributes.
        let spellings = [
            "minecraft:health",
            "MAX_HEALTH",
            "max_health",
            "scale",
            "MINECRAFT:SCALE",
            ":scale",
            "waypoint_transmit_range",
            "custom:Foo",
            "CUSTOM:FOO",
            "foo",
            ":foo",
            "minecraft:FOO",
        ];
        let mut pending: Vec<String> = spellings
            .iter()
            .cycle()
            .take(spellings.len() * 8)
            .map(|name| name.to_string())
            .collect();
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 5);
        assert!(pending.is_empty());
        assert_eq!(health, 10.0);
        assert_eq!(dimensions, (1.2, 3.6));
        assert!(tracked);
        // An explicit foreign namespace keeps its full path
        // identity (dots, dashes, underscores, slashes): the
        // upper-case spelling reads it, the bare path does not,
        // because bare resolves under `minecraft:` instead.
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert("my-mod:foo.bar-baz_qux/x".into(), 4.0f32);
        assert_eq!(bedrock_value(&overrides, "MY-MOD:FOO.BAR-BAZ_QUX/X", 0.0), 4.0);
        assert_eq!(bedrock_value(&overrides, "foo.bar-baz_qux/x", 0.0), 0.0);
    }

    #[test]
    fn bedrock_unknown_identity_forms_resolve_the_same() {
        // The identity may borrow the spelling itself
        // (already-lowercase explicit namespace or malformed
        // name), own a lower-cased copy (upper-case spelling),
        // or own the `minecraft:`-prefixed form (bare name);
        // all three forms must keep resolving to one attribute
        // in reads and in pending coalescing.
        let mut overrides = BedrockLiveAttributes::new();
        overrides.insert("custom:foo".into(), 4.0f32);
        overrides.insert("foo bar".into(), 6.0f32);
        overrides.insert("minecraft:bar".into(), 8.0f32);
        assert_eq!(bedrock_value(&overrides, "custom:foo", 0.0), 4.0);
        assert_eq!(bedrock_value(&overrides, "CUSTOM:FOO", 0.0), 4.0);
        assert_eq!(bedrock_value(&overrides, "foo bar", 0.0), 6.0);
        assert_eq!(bedrock_value(&overrides, "FOO BAR", 0.0), 6.0);
        assert_eq!(bedrock_value(&overrides, "bar", 0.0), 8.0);
        assert_eq!(bedrock_value(&overrides, "BAR", 0.0), 8.0);
        let (mut health, mut absorption) = (20.0f32, 8.0f64);
        let (mut dimensions, mut tracked) = ((0.6, 1.8), false);
        let mut world = attribute_updates::BedrockAttributeUpdate {
            health: &mut health,
            absorption: &mut absorption,
            max_health: 10.0,
            max_absorption: 2.0,
            scale: 1.0,
            waypoint_range: 0.0,
            dimensions: &mut dimensions,
            waypoint_tracked: &mut tracked,
        };
        let mut pending = vec![
            "custom:foo".to_string(),
            "CUSTOM:FOO".to_string(),
            "foo bar".to_string(),
            "FOO BAR".to_string(),
            "bar".to_string(),
            "minecraft:bar".to_string(),
            "BAR".to_string(),
        ];
        assert_eq!(bedrock_refresh(&mut pending, &mut world), 3);
        assert!(pending.is_empty());
        assert_eq!(health, 20.0);
    }
}
