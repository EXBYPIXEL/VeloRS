//! Typed projection of gameplay facts. Scalar conversions deliberately retain Value's
//! permissive defaults; maps retain its last-key-wins behavior. Repeated geometry stays
//! borrowed until it is interned, rather than allocating a JSON tree for every state.
//!
//! Wired surface (production callers in the live tree): `with_states` is
//! called by `level::data::build_with_behaviour_json` (serial) and by
//! `horizon-items::blocks::BlockFacts::load_with_callback` (parallel, via
//! `BlockFacts::load`). Through `GameplayStateSource` those callers read
//! only the eleven `state_flags::GAMEPLAY` flags (via `gameplay_flags`),
//! `unsigned` emission/dampening, `number` hardness, `text` push, and
//! `sound_number` volume/pitch with `sound_id` place/break/fall; the items
//! decoder additionally reads `Entry` fields directly (id, outline,
//! map_color, item, render_shape, friction, ...). The remaining trait
//! arms below (dynamic_light/no_destroy_overlay/offset/outline_offset,
//! id/map_color, friction/speed_factor/jump_factor/explosion_resistance,
//! render_shape/item/pick_item, sound step/hit) have no caller reading
//! them by name today: they are a decoded-but-unconsumed projection kept
//! for the integrator, not live output, and must not be reported as such.
mod decode;
use crate::{json_file, level::GameplayStateSource};
pub use decode::Entry;
use decode::{Gameplay, Validate};
use std::{io, path::Path};

/// Read and validate the document while its raw geometry is still borrowed.
/// The client can overlap validation with building the block tables. A JSON
/// error takes precedence over any errors reported by the consumer.
pub fn with_states<T, E: From<io::Error>>(
    root: &Path,
    parallel: bool,
    consume: impl FnOnce(&[Entry<'_>]) -> Result<T, E>,
) -> Result<T, E> {
    let path = root.join("gameplay-facts.json");
    let bytes = json_file::read_bytes(&path)?;
    let validate = || json_file::parse::<Validate>(&path, &bytes).map(drop);
    let decode = || {
        let raw: Gameplay<'_> = json_file::parse(&path, &bytes)?;
        // An empty array is the same malformed bundle as a missing
        // `states` key, not a table with no states: the registry it
        // indexes always has states (air at least), and delivering
        // `&[]` would only surface later as a length mismatch in
        // whichever consumer ran first.
        let entries = raw
            .states
            .0
            .filter(|entries| !entries.is_empty())
            .ok_or_else(|| crate::compression::invalid("missing gameplay states"))?;
        // Both production consumers index entries by position (the world
        // path zips them with registry states; the items path already
        // rejects a mismatch itself). A shuffled or id-less bundle would
        // otherwise silently assign one state's facts to another on the
        // world path, so enforce registry order once, here, before any
        // consumer sees the entries.
        if entries
            .iter()
            .enumerate()
            .any(|(index, entry)| entry.id != Some(index as u64))
        {
            return Err(crate::compression::invalid(
                "gameplay facts are not in registry order",
            )
            .into());
        }
        consume(&entries)
    };
    if !parallel {
        validate()?;
        return decode();
    }
    std::thread::scope(|scope| {
        let validated = scope.spawn(validate);
        let decoded = decode();
        validated
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        decoded
    })
}

impl GameplayStateSource for Entry<'_> {
    fn flag(&self, name: &str) -> bool {
        match name {
            "replaceable" => self.replaceable,
            "random_ticks" => self.random_ticks,
            "solid_render" => self.solid_render,
            "liquid" => self.liquid,
            "block_entity" => self.block_entity,
            "ignited_by_lava" => self.ignited_by_lava,
            "can_occlude" => self.can_occlude,
            "full_collision" => self.full_collision,
            "skylight_down" => self.skylight_down,
            "requires_tool" => self.requires_tool,
            "shape_occlusion" => self.shape_occlusion,
            // Remaining exported flags: decoded by `decode::Entry` but
            // previously dropped here, so no consumer could ever read
            // them through the source trait.
            "dynamic_light" => self.dynamic_light,
            "no_destroy_overlay" => self.no_destroy_overlay,
            "offset" => self.offset,
            "outline_offset" => self.outline_offset.unwrap_or(self.offset),
            _ => false,
        }
    }
    fn gameplay_flags(&self) -> u32 {
        // Both production consumers call this once per state; the trait
        // default re-dispatches through `flag` by name for all eleven
        // GAMEPLAY entries. Read the decoded bools directly instead.
        // The wired test below walks `state_flags::GAMEPLAY` name by
        // name, so a flag added there without a line here fails it
        // rather than silently dropping the bit.
        use crate::level::data::state_flags as f;
        (if self.replaceable { f::REPLACEABLE } else { 0 })
            | (if self.random_ticks { f::RANDOM_TICKS } else { 0 })
            | (if self.solid_render { f::SOLID_RENDER } else { 0 })
            | (if self.liquid { f::LIQUID } else { 0 })
            | (if self.block_entity { f::BLOCK_ENTITY } else { 0 })
            | (if self.ignited_by_lava {
                f::IGNITED_BY_LAVA
            } else {
                0
            })
            | (if self.can_occlude { f::CAN_OCCLUDE } else { 0 })
            | (if self.full_collision {
                f::FULL_COLLISION
            } else {
                0
            })
            | (if self.skylight_down { f::SKYLIGHT_DOWN } else { 0 })
            | (if self.requires_tool { f::REQUIRES_TOOL } else { 0 })
            | (if self.shape_occlusion {
                f::SHAPE_OCCLUSION
            } else {
                0
            })
    }
    fn unsigned(&self, name: &str) -> u64 {
        // Emission/dampening stay `Value` in decode; mirror the
        // direct-field consumer in horizon-items exactly
        // (`as_f64().unwrap_or(0.0) as u8`): a float spelling (15.0)
        // truncates instead of reading as 0, and an out-of-byte value
        // saturates to 255 instead of reaching level::data's
        // `u8::try_from` as 300 and failing the whole load while the
        // items projection of the same state reads 255.
        fn count(value: &serde_json::Value) -> u64 {
            u64::from(value.as_f64().unwrap_or(0.0) as u8)
        }
        match name {
            "emission" => count(&self.emission),
            "dampening" => count(&self.dampening),
            "id" => self.id.unwrap_or(0),
            "map_color" => self.map_color.unwrap_or(0),
            _ => 0,
        }
    }
    fn number(&self, name: &str) -> f64 {
        match name {
            "hardness" => self.hardness.as_f64().unwrap_or(0.0),
            "friction" => self.friction,
            // Exported factors (Horizon `getSpeedFactor`/`getJumpFactor`):
            // decoded by `decode::Entry` with vanilla's 1.0 default, but
            // previously dropped here, so `number` answered 0.0 — a factor
            // no vanilla block has — for every state.
            "speed_factor" => self.speed_factor,
            "jump_factor" => self.jump_factor,
            "explosion_resistance" => self.explosion_resistance,
            _ => 0.0,
        }
    }
    fn text(&self, name: &str) -> &str {
        match name {
            "push" => self.push.as_deref().unwrap_or(""),
            "render_shape" => self.render_shape.as_deref().unwrap_or(""),
            // Mirror the direct-field consumer in horizon-items exactly
            // (`item.unwrap_or("minecraft:air")`, pick falling back to
            // item then air), like `outline_offset` above: a missing or
            // wrong-typed item/pick_item read as "" through the trait
            // would intern an empty item name no lookup can resolve,
            // while the same entry read directly yields air / the item.
            // An explicitly exported empty string stays empty, as there.
            "item" => self.item.as_deref().unwrap_or("minecraft:air"),
            "pick_item" => self
                .pick_item
                .as_deref()
                .or(self.item.as_deref())
                .unwrap_or("minecraft:air"),
            _ => "",
        }
    }
    fn sound_number(&self, name: &str) -> f64 {
        match name {
            "volume" => self.sound.volume,
            "pitch" => self.sound.pitch,
            _ => 1.0,
        }
    }
    fn sound_id(&self, name: &str) -> &str {
        match name {
            "place" => self.sound.place.id.as_deref().unwrap_or(""),
            "break" => self.sound.on_break.id.as_deref().unwrap_or(""),
            "fall" => self.sound.fall.id.as_deref().unwrap_or(""),
            "step" => self.sound.step.id.as_deref().unwrap_or(""),
            "hit" => self.sound.hit.id.as_deref().unwrap_or(""),
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod wired_tests {
    use super::decode::Gameplay;
    use super::with_states;
    use crate::level::GameplayStateSource;
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn entry(json: &str) -> Gameplay<'_> {
        serde_json::from_str(json).unwrap()
    }

    fn temp_root(tag: &str, contents: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "horizon-gameplay-facts-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("gameplay-facts.json"), contents).unwrap();
        root
    }

    #[test]
    fn wired_trait_names_project_the_decoded_entry() {
        // The exact names production reads: GAMEPLAY flags, emission /
        // dampening, hardness, push, sound volume/pitch/place/break/fall.
        let parsed = entry(
            r#"{"states":[{"id":7,"replaceable":true,"liquid":true,
                "emission":15.0,"dampening":3,"hardness":1.5,"push":"DESTROY",
                "sound":{"volume":0.8,"pitch":1.25,
                    "place":{"id":"m:place"},"break":{"id":"m:break"},
                    "fall":{"id":"m:fall"}}}]}"#,
        );
        let entries = parsed.states.0.unwrap();
        let e = &entries[0];
        let bit = |name: &str| {
            crate::level::data::state_flags::GAMEPLAY
                .iter()
                .find(|(field, _)| *field == name)
                .unwrap()
                .1
        };
        assert_eq!(
            e.gameplay_flags(),
            bit("replaceable") | bit("liquid"),
            "only the set GAMEPLAY flags contribute bits"
        );
        // Float-spelled emission truncates like the direct-field
        // consumer, instead of reading as 0 through the trait.
        assert_eq!((e.unsigned("emission"), e.unsigned("dampening")), (15, 3));
        // Out-of-byte / negative values saturate exactly like the
        // direct-field consumer's `as u8`, never erroring downstream.
        let saturated = entry(
            r#"{"states":[{"id":0,"emission":300.9,"dampening":-2}]}"#,
        );
        let s = &saturated.states.0.unwrap()[0];
        assert_eq!((s.unsigned("emission"), s.unsigned("dampening")), (255, 0));
        assert_eq!(e.number("hardness"), 1.5);
        assert_eq!(e.text("push"), "DESTROY");
        assert_eq!((e.sound_number("volume"), e.sound_number("pitch")), (0.8, 1.25));
        assert_eq!(e.sound_id("place"), "m:place");
        assert_eq!(e.sound_id("break"), "m:break");
        assert_eq!(e.sound_id("fall"), "m:fall");
        // Unknown names keep the trait's permissive defaults.
        assert!(!e.flag("nope"));
        assert_eq!(e.unsigned("nope"), 0);
        assert_eq!(e.number("nope"), 0.0);
        assert_eq!(e.text("nope"), "");
        assert_eq!(e.sound_number("nope"), 1.0);
        assert_eq!(e.sound_id("nope"), "");
    }

    #[test]
    fn item_and_pick_item_text_mirror_the_direct_field_fallbacks() {
        // Regression: text("item")/text("pick_item") used to answer ""
        // for a missing or wrong-typed field, while the direct-field
        // consumer of the same entry reads air / the item. The trait
        // projection must not intern an empty item name.
        let cases = [
            // (entry JSON, expected item, expected pick_item)
            (r#"{"id":0}"#, "minecraft:air", "minecraft:air"),
            (
                r#"{"id":0,"item":"m:stone"}"#,
                "m:stone",
                "m:stone",
            ),
            (
                r#"{"id":0,"item":"m:kelp","pick_item":"m:dried_kelp"}"#,
                "m:kelp",
                "m:dried_kelp",
            ),
            (
                r#"{"id":0,"pick_item":"m:seed"}"#,
                "minecraft:air",
                "m:seed",
            ),
            // Wrong-typed values decode as missing, so they fall back
            // the same way; an explicit empty string is exported data
            // and stays empty, exactly as the direct consumer reads it.
            (
                r#"{"id":0,"item":42,"pick_item":null}"#,
                "minecraft:air",
                "minecraft:air",
            ),
            (
                r#"{"id":0,"item":"m:stone","pick_item":42}"#,
                "m:stone",
                "m:stone",
            ),
            (r#"{"id":0,"item":"","pick_item":""}"#, "", ""),
        ];
        for (json, item, pick_item) in cases {
            let document = format!(r#"{{"states":[{json}]}}"#);
            let parsed = entry(&document);
            let e = &parsed.states.0.unwrap()[0];
            assert_eq!(e.text("item"), item, "{json}");
            assert_eq!(e.text("pick_item"), pick_item, "{json}");
        }
    }

    #[test]
    fn gameplay_flags_maps_every_gameplay_bit_from_its_own_field() {
        // Regression guard for the direct `gameplay_flags` override:
        // each GAMEPLAY name set alone must yield exactly its bit (no
        // crossed fields, no dropped flag), all set must yield the OR
        // of every bit, and none set must yield 0. Walking the table
        // itself means a future GAMEPLAY entry missing from the
        // override fails here instead of losing its bit silently.
        let gameplay = crate::level::data::state_flags::GAMEPLAY;
        let mut all_bits = 0;
        for (name, bit) in gameplay {
            all_bits |= bit;
            let json = format!(r#"{{"states":[{{"id":0,"{name}":true}}]}}"#);
            let parsed = entry(&json);
            let e = &parsed.states.0.unwrap()[0];
            assert!(e.flag(name), "{name}");
            assert_eq!(e.gameplay_flags(), bit, "{name} alone");
        }
        let fields = gameplay
            .iter()
            .map(|(name, _)| format!(r#""{name}":true"#))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(r#"{{"states":[{{"id":0,{fields}}},{{"id":1}}]}}"#);
        let parsed = entry(&json);
        let entries = parsed.states.0.unwrap();
        assert_eq!(entries[0].gameplay_flags(), all_bits, "all set");
        assert_eq!(entries[1].gameplay_flags(), 0, "none set");
        // Non-GAMEPLAY flags never leak into the bitmask.
        let parsed = entry(
            r#"{"states":[{"id":0,"dynamic_light":true,
                "no_destroy_overlay":true,"offset":true}]}"#,
        );
        assert_eq!(parsed.states.0.unwrap()[0].gameplay_flags(), 0);
    }

    #[test]
    fn with_states_serial_and_parallel_deliver_entries() {
        let root = temp_root("ok", r#"{"states":[{"id":0},{"id":1}]}"#);
        for parallel in [false, true] {
            let len = with_states::<usize, io::Error>(&root, parallel, |states| {
                Ok(states.len())
            })
            .unwrap();
            assert_eq!(len, 2);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn with_states_missing_states_is_an_error_not_an_empty_table() {
        // A missing `states` key and an empty `states` array are the
        // same malformed bundle: neither may reach the consumer as an
        // empty table, on either the serial or the parallel path.
        for (tag, contents) in [("missing", "{}"), ("empty", r#"{"states":[]}"#)] {
            let root = temp_root(tag, contents);
            for parallel in [false, true] {
                let ran = AtomicBool::new(false);
                let err = with_states::<usize, io::Error>(&root, parallel, |states| {
                    ran.store(true, Ordering::SeqCst);
                    Ok(states.len())
                })
                .unwrap_err();
                assert!(
                    err.to_string().contains("missing gameplay states"),
                    "{tag} parallel={parallel}: {err}"
                );
                assert!(!ran.load(Ordering::SeqCst), "{tag} parallel={parallel}");
            }
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn with_states_rejects_states_out_of_registry_order() {
        // Shuffled ids and a missing id both break the positional
        // indexing both consumers rely on; neither may reach the
        // consumer, on either the serial or the parallel path.
        for (tag, contents) in [
            ("shuffled", r#"{"states":[{"id":1},{"id":0}]}"#),
            ("id-less", r#"{"states":[{"id":0},{}]}"#),
        ] {
            let root = temp_root(tag, contents);
            for parallel in [false, true] {
                let ran = AtomicBool::new(false);
                let err = with_states::<usize, io::Error>(&root, parallel, |states| {
                    ran.store(true, Ordering::SeqCst);
                    Ok(states.len())
                })
                .unwrap_err();
                assert!(
                    err.to_string().contains("not in registry order"),
                    "{tag} parallel={parallel}: {err}"
                );
                assert!(!ran.load(Ordering::SeqCst), "{tag} parallel={parallel}");
            }
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn json_error_takes_precedence_over_consumer_error() {
        // 1e400 hides inside RawValue outline geometry: the typed decode
        // skips it, only the validation pass reports it. Even when the
        // parallel consumer already ran and failed, the JSON error wins.
        let root = temp_root(
            "precedence",
            r#"{"states":[{"id":0,"outline":[[1e400]]}]}"#,
        );
        for parallel in [false, true] {
            let ran = AtomicBool::new(false);
            let err = with_states::<usize, io::Error>(&root, parallel, |_| {
                ran.store(true, Ordering::SeqCst);
                Err(io::Error::new(io::ErrorKind::InvalidData, "consumer"))
            })
            .unwrap_err();
            assert!(err.to_string().contains("gameplay-facts.json"), "{err}");
            assert!(!err.to_string().contains("consumer"), "{err}");
            // Serial validates first, so the consumer never runs there.
            assert_eq!(ran.load(Ordering::SeqCst), parallel);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
