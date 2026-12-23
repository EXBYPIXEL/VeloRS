//! Decoder for Horizon's exported `gameplay-facts.json` (per-Java-state
//! facts from `VanillaGameplayFactsExporter`), harmonized only at the
//! schema boundary: every field the exporter writes is decoded here, in
//! the exporter's spelling, with the original `Value` loader's permissive
//! defaults and last-key-wins behaviour.
//!
//! Honest liveness: the prepared bundle is not in this tree (no
//! `gameplay-facts.json` on disk), so the production Bedrock path still
//! reads the curated name snapshot in `horizon-items::blocks`
//! (`BlockFacts::bedrock_snapshot`) instead of this decoder's output.
//! Do not add a synthetic caller to fake liveness. The integrator path
//! is: ship/load the prepared bundle, route `BlockFacts` construction
//! through `gameplay_facts::with_states` (already the caller in
//! `level::data` and `horizon-items::blocks`), project
//! `speed_factor`/`jump_factor` through `GameplayStateSource::number`,
//! and delete the `bedrock_snapshot` duplicate in the same change —
//! after a Java-state-id to Bedrock-runtime-id mapping exists, since
//! these entries are indexed by Java registry id.
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, SeqAccess, Visitor},
};
use serde_json::{Value, value::RawValue};
use std::{borrow::Cow, fmt, marker::PhantomData};

// RawValue skips numeric range and depth checks. A non-allocating validation pass
// keeps the original Value loader's JSON errors, even in overwritten/unused fields.
#[derive(Default)]
pub(super) struct Validate;
impl<'de> Container<'de> for Validate {}
impl<'de> Deserialize<'de> for Validate {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        container(d)
    }
}

trait Container<'de>: Default {
    fn map<A: MapAccess<'de>>(mut map: A) -> Result<Self, A::Error> {
        while map.next_key::<serde::de::IgnoredAny>()?.is_some() {
            map.next_value::<Validate>()?;
        }
        Ok(Self::default())
    }
    fn seq<A: SeqAccess<'de>>(mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Validate>()?.is_some() {}
        Ok(Self::default())
    }
}
struct ContainerVisitor<T>(PhantomData<T>);
impl<'de, T: Container<'de>> Visitor<'de> for ContainerVisitor<T> {
    type Value = T;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON facts")
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::map(map)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<T, A::Error> {
        T::seq(seq)
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<T, E> {
        Ok(T::default())
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<T, E> {
        Ok(T::default())
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<T, E> {
        Ok(T::default())
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<T, E> {
        Ok(T::default())
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<T, E> {
        Ok(T::default())
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<T, E> {
        Ok(T::default())
    }
}
fn container<'de, D: Deserializer<'de>, T: Container<'de>>(d: D) -> Result<T, D::Error> {
    d.deserialize_any(ContainerVisitor(PhantomData))
}
macro_rules! read_field {
    ($map:ident, text) => {
        match $map.next_value()? {
            Text::String(s) => Some(s),
            Text::Other(_) => None,
        }
    };
    ($map:ident, typed) => {
        $map.next_value()?
    };
    ($map:ident, value($convert:expr)) => {
        ($convert)($map.next_value::<Value>()?)
    };
}
#[derive(Deserialize)]
#[serde(transparent)]
struct Key<'a>(#[serde(borrow)] Cow<'a, str>);

macro_rules! object {
    (@key $field:ident) => { stringify!($field) };
    (@key $field:ident $key:literal) => { $key };
    ($vis:vis $name:ident<$life:lifetime> {
        $($field:ident $(as $key:literal)?: $ty:ty = $default:expr => $kind:ident $(($convert:expr))?),* $(,)?
    }) => {
        $vis struct $name<$life> {
            $(pub $field: $ty,)*
        }
        impl Default for $name<'_> {
            fn default() -> Self { Self { $($field: $default,)* } }
        }
        impl<$life> Container<$life> for $name<$life> {
            fn map<A: MapAccess<$life>>(mut map: A) -> Result<Self, A::Error> {
                let mut result = Self::default();
                while let Some(Key(key)) = map.next_key()? {
                    match key.as_ref() {
                        $(object!(@key $field $($key)?) => {
                            result.$field = read_field!(map, $kind $(($convert))?);
                        })*
                        _ => { map.next_value::<Validate>()?; }
                    }
                }
                Ok(result)
            }
        }
        impl<$life> Deserialize<$life> for $name<$life> {
            fn deserialize<D: Deserializer<$life>>(d: D) -> Result<Self, D::Error> { container(d) }
        }
    };
}
fn number(v: Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}
fn flag(v: Value) -> bool {
    v.as_bool().unwrap_or(false)
}
fn unsigned(v: Value) -> Option<u64> {
    v.as_u64()
}

// Repeated sound, item and property names live in the document until the
// consumer interns them. Only escaped strings need a separate allocation.
#[derive(Deserialize)]
#[serde(untagged)]
enum Text<'a> {
    String(#[serde(borrow)] Cow<'a, str>),
    Other(serde::de::IgnoredAny),
}

#[derive(Default)]
pub(super) struct Entries<'a>(pub(super) Option<Vec<Entry<'a>>>);
impl<'de> Container<'de> for Entries<'de> {
    fn seq<A: SeqAccess<'de>>(mut seq: A) -> Result<Self, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = seq.next_element()? {
            entries.push(entry);
        }
        Ok(Self(Some(entries)))
    }
}
impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        container(d)
    }
}
object!(pub(super) Gameplay<'a> { states: Entries<'a> = Entries::default() => typed });
object!(pub SoundId<'a> { id: Option<Cow<'a, str>> = None => text });
object!(pub Sound<'a> {
    volume: f64 = 1.0 => value(|v: Value| v.as_f64().unwrap_or(1.0)),
    pitch: f64 = 1.0 => value(|v: Value| v.as_f64().unwrap_or(1.0)),
    on_break as "break": SoundId<'a> = SoundId::default() => typed,
    step: SoundId<'a> = SoundId::default() => typed,
    place: SoundId<'a> = SoundId::default() => typed,
    hit: SoundId<'a> = SoundId::default() => typed,
    fall: SoundId<'a> = SoundId::default() => typed,
});
object!(pub Entry<'a> {
    id: Option<u64> = None => value(unsigned),
    emission: Value = Value::Null => typed,
    dynamic_light: bool = false => value(flag),
    dampening: Value = Value::Null => typed,
    skylight_down: bool = false => value(flag),
    shape_occlusion: bool = false => value(flag),
    can_occlude: bool = false => value(flag),
    solid_render: bool = false => value(flag),
    hardness: Value = Value::Null => typed,
    requires_tool: bool = false => value(flag),
    replaceable: bool = false => value(flag),
    random_ticks: bool = false => value(flag),
    block_entity: bool = false => value(flag),
    liquid: bool = false => value(flag),
    ignited_by_lava: bool = false => value(flag),
    push: Option<Cow<'a, str>> = None => text,
    render_shape: Option<Cow<'a, str>> = None => text,
    no_destroy_overlay: bool = false => value(flag),
    full_collision: bool = false => value(flag),
    // Exported as block.getFriction(); vanilla's default friction is
    // 0.6 (ice 0.98, blue ice 0.989, slime/honey 0.8) and no vanilla
    // block has 0.0, so a missing or wrong-typed value keeps 0.6 —
    // like speed/jump factors below — rather than number()'s 0.0,
    // which the direct-field consumer would read as frictionless.
    friction: f64 = 0.6 => value(|v: Value| v.as_f64().unwrap_or(0.6)),
    // Exported by VanillaGameplayFactsExporter (block.getSpeedFactor /
    // getJumpFactor) but previously dropped as unknown fields, so no
    // consumer could ever read them. Vanilla's default factor is 1.0
    // (soul sand/honey speed 0.4, honey jump 0.5, powder snow 0.9);
    // a missing or wrong-typed value keeps that default, like sound
    // volume/pitch above, rather than number()'s 0.0.
    speed_factor: f64 = 1.0 => value(|v: Value| v.as_f64().unwrap_or(1.0)),
    jump_factor: f64 = 1.0 => value(|v: Value| v.as_f64().unwrap_or(1.0)),
    explosion_resistance: f64 = 0.0 => value(number),
    item: Option<Cow<'a, str>> = None => text,
    pick_item: Option<Cow<'a, str>> = None => text,
    sound: Sound<'a> = Sound::default() => typed,
    offset: bool = false => value(flag),
    outline_offset: Option<bool> = None => value(|v: Value| v.as_bool()),
    map_color: Option<u64> = None => value(unsigned),
    outline: Option<&'a RawValue> = None => typed,
    outline_edges: Option<&'a RawValue> = None => typed,
});

#[cfg(test)]
mod tests {
    use super::Gameplay;

    #[test]
    fn exported_speed_and_jump_factors_decode_with_vanilla_defaults() {
        // Exporter-shaped entries: honey (speed 0.4, jump 0.5), a plain
        // block with neither field, and wrong-typed values. The factors
        // used to fall into the unknown-field Validate arm and vanish.
        let input = r#"{"states":[
            {"id":0,"friction":0.8,"speed_factor":0.4,"jump_factor":0.5},
            {"id":1},
            {"id":2,"speed_factor":"0.4","jump_factor":null},
            {"id":3,"speed_factor":0.9,"speed_factor":0.4}
        ]}"#;
        let parsed: Gameplay<'_> = serde_json::from_str(input).unwrap();
        let entries = parsed.states.0.unwrap();
        assert_eq!((entries[0].speed_factor, entries[0].jump_factor), (0.4, 0.5));
        assert_eq!((entries[1].speed_factor, entries[1].jump_factor), (1.0, 1.0));
        assert_eq!((entries[2].speed_factor, entries[2].jump_factor), (1.0, 1.0));
        // Last key wins, as in the original Value loader.
        assert_eq!(entries[3].speed_factor, 0.4);
    }

    #[test]
    fn friction_decodes_with_vanilla_default_not_zero() {
        // Exporter-shaped entries: ice (0.98), a plain block with no
        // friction field, and wrong-typed values. Missing/wrong-typed
        // used to decode as 0.0, a friction no vanilla block has.
        let input = r#"{"states":[
            {"id":0,"friction":0.98},
            {"id":1},
            {"id":2,"friction":"0.98"},
            {"id":3,"friction":null},
            {"id":4,"friction":0.989,"friction":"0.6"}
        ]}"#;
        let parsed: Gameplay<'_> = serde_json::from_str(input).unwrap();
        let entries = parsed.states.0.unwrap();
        assert_eq!(entries[0].friction, 0.98);
        assert_eq!(entries[1].friction, 0.6);
        assert_eq!(entries[2].friction, 0.6);
        assert_eq!(entries[3].friction, 0.6);
        // Last key wins, as in the original Value loader.
        assert_eq!(entries[4].friction, 0.6);
    }
}
