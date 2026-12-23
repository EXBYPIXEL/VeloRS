//! One selected JSON resource per id for the condition-gated registries
//! (`instrument`, `jukebox_song`, `enchantment`, `enchantment_provider`):
//! pack-filter hiding, top-pack replacement and the owning load's
//! conditions, in that order.
//!
//! Bedrock status: the live slices are the vanilla `jukebox_song` and
//! goat-horn `instrument` definitions below. The Bedrock server ships
//! no prepared resource root or pack overlay for `data_files` to read
//! (its `Items::load`/`catalog` callers have no production caller
//! today), so the vanilla songs/instruments are embedded in their
//! registry JSON form and run through the same `parse` + load-condition
//! check as a root file; `jukebox_disc_accepted` drives the
//! hand-insert disc acceptance in `src/server.rs` (whose substring
//! `contains("music_disc")` check parked `music_disc_999` /
//! `music_discfake` and played them as disc data 1, where the
//! hopper/dropper arm already refused them),
//! `jukebox_comparator_output` drives the
//! jukebox comparator / disc-acceptance in `src/containers.rs` and
//! `jukebox_length_ticks` the playback redstone pulse in
//! `src/server.rs`, whose hand-listed comparator/length tables are
//! deleted. `jukebox_disc_data` likewise owns the Bedrock LevelEvent
//! disc-data order (the one selected aligned table's order), deleting the
//! hand-listed disc order in `src/server.rs`. `goat_horn_sound` drives
//! the Bedrock toot cue in `src/animations.rs`,
//! `goat_horn_variant_name` the creative aux naming in `src/items.rs`,
//! and `goat_horn_instrument_definitions` seeds the Route B catalog's
//! instrument registry/tag order (`Items::insert_goat_horn_instruments`,
//! read by `Items::instrument` for the horn use duration in
//! `src/items.rs`); the hand-listed variant/sound tables in
//! `items.rs` and `src/items.rs` are deleted.
//! `goat_horn_use_duration_ticks` likewise owns the instrument
//! `use_duration` in ticks for the toot pose duration in
//! `src/animations.rs` and the horn cooldown seconds in
//! `src/items.rs`, whose hand-listed 140-tick / 7-second values are
//! deleted. `goat_horn_volume` owns the instrument `range` as the
//! toot PlaySound volume (`range / 16`, Horizon's `InstrumentItem`
//! play volume) in `src/animations.rs`, whose hand-listed 1.0
//! volumes (and the UseStart cue's hand-listed variant-0 sound) are
//! deleted. `data_files` itself, and
//! the enchantment/provider loads over it, remain vendored-only until
//! a production root/overlay exists (grep of `src/`+`crates/`: no
//! production caller reaches it; only the crate-internal
//! instrument/song/enchantment loads do), so it is `pub(crate)`
//! here (re-exported `pub(crate)` by the parent `items.rs` for
//! `enchant.rs`, never public), while
//! `goat_horn_instrument_definitions` (whose sole caller is the
//! parent module's `insert_goat_horn_instruments`, production-called
//! from `src/items.rs`) stays `pub(super)` with a plain private
//! import in the parent. The eight `pub` answers
//! above each have a named production caller in `src/`
//! (server/containers/animations/items), so none can demote.
//! Nothing here is phone-verified.
use super::*;
/// The canonical id `id` names, or `None` when it names no resource.
/// `recipe_sources::qualified` is the single owner of the rule: it
/// trims/lowercases, defaults a bare or empty namespace to
/// `minecraft`, and returns the empty string for a structurally or
/// charset-invalid id (`minecraft:entry!`, `mine$craft:entry`,
/// `..:entry`, `a:b:c`) because horizon-core's
/// `Identifier::from_parts` refuses it -- so non-empty is exactly
/// "names a resource", and re-validating the parts here would only
/// restate `from_parts`. Left in, an invalid id would leak into
/// every registry built on `data_files` (and a charset-invalid disc
/// namespace would still play a vanilla song).
fn canonical_id(id: &str) -> Option<String> {
    let canonical = crate::recipe_sources::qualified(id);
    (!canonical.is_empty()).then_some(canonical)
}

/// Parse one selected resource. Enchantments go through the shared
/// definition reader so a malformed file is logged the same way whether it
/// came from the resource root or from a pack overlay. A leading UTF-8
/// BOM is stripped first, the same Bedrock harmonization
/// `horizon_world::json_file::parse` applies to prepared files (they
/// round-trip through Windows/Android editors): without it a BOM'd
/// winner parses as malformed, so the selected id stays absent and
/// deletes the valid root file it replaced instead of loading.
fn parse(root: &Path, kind: &str, id: &str, bytes: &[u8]) -> Option<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let value = if kind == "enchantment" {
        let path = root
            .join("data")
            .join(id.replace(':', "/enchantment/") + ".json");
        horizon_world::json_folder::enchantment_definition(bytes, &path)
    } else {
        serde_json::from_slice::<Value>(bytes).ok()
    }?;
    // Every registry this selects for (`instrument`, `jukebox_song`,
    // `enchantment`, `enchantment_provider`) is an object codec, so a
    // syntactically valid non-object (`[]`, `"x"`, `7`, `null`) is a
    // malformed definition, not a definition with every field defaulted:
    // selected-but-skipped stays absent and never uncovers a lower
    // version, exactly as unparseable JSON does. Accepting it would mint
    // a bogus entry (empty sound, 0 length/comparator, default
    // instrument) that also blocks the valid file it replaced.
    value.is_object().then_some(value)
}

/// Select one JSON resource per ID before applying the owning load's conditions.
/// A skipped winning resource stays absent; it never uncovers a lower version.
pub(crate) fn data_files(root: &Path, kind: &str, overlay: &PackOverlay) -> HashMap<String, Value> {
    // `resource_files` already keys its map by canonical id and has
    // already selected the file at the canonical path over an
    // upper-case alias (a malformed canonical file's bytes are what
    // it returns, so the alias never uncovers it): re-canonicalizing
    // and re-running alias/canonical passes here only restated that
    // selection. What remains this load's own work is the pack
    // filter and the parse: a hidden root file selects nothing, and
    // a malformed selected file stays absent.
    // A root that cannot be read (one unreadable folder/file fails
    // `resource_files` whole) must not silently drop every root
    // definition of this kind while the overlay still applies:
    // this load's signature returns the selected map, so log the
    // failure the way the sibling loaders (`recipe_filters`,
    // `items` tag load) log theirs instead of `unwrap_or_default`.
    let mut root_map = match horizon_world::damage_source::resource_files(root, kind) {
        Ok(files) => files,
        Err(e) => {
            log::warn!(
                "Horizon: {kind} files under {} not loaded: {e}",
                root.display()
            );
            Default::default()
        }
    };
    // Two overlay entries can canonicalize to one id (`entry` beside
    // `minecraft:entry`): apply aliases first and the entry already at
    // the canonical id last (the selection `resource_files` makes for
    // root files), so the
    // canonical winner (or its malformed absence) is selected regardless
    // of the overlay slice's order instead of whichever alias came last.
    // Canonicalize each overlay id once, through `canonical_id`, the
    // single owner of the `Identifier` rule here: the root's ids are
    // always canonical (`resource_files`), so a bare, empty-namespace,
    // padded or upper-case overlay id (`entry`, `:entry`,
    // ` Minecraft:Entry `) inserted verbatim would sit beside
    // `minecraft:entry` instead of replacing it, a malformed winner
    // would fail to remove it, and the enchantment path/condition
    // check below would see a non-canonical id no lookup can match.
    // A structurally or charset-invalid overlay id (`minecraft:`,
    // `a:b:c`, whitespace-only, `minecraft:entry!`) names no
    // resource, so it selects nothing -- inserting it would leak an
    // entry no lookup can match into every registry built on this.
    // An entry with no versions carries no pack file at all, so it
    // likewise selects nothing: `PackOverlay::top` of an empty list
    // is an empty slice, whose parse failure would otherwise delete
    // the root file as if a malformed winner had replaced it.
    let mut overlay_files: Vec<(&str, String, &Vec<Vec<u8>>)> = overlay
        .kind(kind)
        .filter(|(_, versions)| !versions.is_empty())
        .filter_map(|(raw_id, versions)| {
            canonical_id(raw_id).map(|id| (raw_id, id, versions))
        })
        .collect();
    // Within one pass, two entries can still name one id: two aliases
    // (`entry` beside `:entry`) or the same canonical key twice.
    // Slice order must not decide which file is selected (the same
    // order-independence the canonical-over-alias passes give), so
    // apply entries in a total order -- raw id, then the version
    // bytes -- and let the greatest entry win deterministically in
    // either slice order, malformed winner included.
    overlay_files.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.2.cmp(b.2)));
    // Select the one overlay entry per id before parsing anything:
    // aliases first, the canonical entry last, and within a pass the
    // greatest entry (the sort above) overwrites the rest, exactly
    // the winner the old two parse passes ended on. Parsing every
    // entry -- and the root file it replaces -- first wasted a parse
    // per non-selected file and, for enchantments, logged each
    // non-selected malformed file as a skipped malformed enchantment
    // even though it was never selected: a malformed root, alias or
    // duplicate beside a valid winner warned as if the winner itself
    // had been dropped.
    let mut winners: HashMap<&str, &(&str, String, &Vec<Vec<u8>>)> = HashMap::new();
    for canonical_pass in [false, true] {
        for entry in &overlay_files {
            if (entry.0 == entry.1.as_str()) != canonical_pass {
                continue;
            }
            winners.insert(entry.1.as_str(), entry);
        }
    }
    // The top pack's file is the selected resource for its id,
    // exactly as in `recipe_sources`/`damage_source`: it replaces
    // the root (and every lower pack) before parsing, so a covered
    // root file is dropped unparsed -- its parse could only be
    // overwritten by a valid winner or removed by a malformed one,
    // never survive either.
    for id in winners.keys() {
        root_map.remove(*id);
    }
    let mut files: HashMap<String, Value> = HashMap::new();
    for (id, bytes) in &root_map {
        // A pack's filter hides the root's own file.
        if overlay.hides_id(kind, id) {
            continue;
        }
        if let Some(value) = parse(root, kind, id, bytes) {
            files.insert(id.clone(), value);
        }
    }
    // Parse each selected overlay file once, in the sorted order
    // above so malformed-winner warnings stay deterministic. A
    // malformed winner is skipped and stays absent instead of
    // uncovering the root file already dropped for it.
    for entry in &overlay_files {
        let selected = winners
            .get(entry.1.as_str())
            .is_some_and(|winner| std::ptr::eq(*winner, entry));
        if !selected {
            continue;
        }
        if let Some(value) = parse(root, kind, &entry.1, PackOverlay::top(entry.2)) {
            files.insert(entry.1.clone(), value);
        }
    }
    files.retain(|id, value| overlay.conditions.allows_id(value, kind, id));
    files
}

/// The vanilla `jukebox_song` definitions (`data/minecraft/jukebox_song`),
/// embedded because the Bedrock server has no prepared root to read them
/// from (see the module note). One entry per 1.21.50 disc, in the
/// definitions' own fields; the disc item `music_disc_<name>` plays the
/// song `minecraft:<name>`.
const VANILLA_JUKEBOX_SONGS: &[(&str, &str)] = &[
    ("minecraft:13", r#"{"sound_event":"minecraft:music_disc.13","length_in_seconds":178,"comparator_output":1}"#),
    ("minecraft:cat", r#"{"sound_event":"minecraft:music_disc.cat","length_in_seconds":185,"comparator_output":2}"#),
    ("minecraft:blocks", r#"{"sound_event":"minecraft:music_disc.blocks","length_in_seconds":345,"comparator_output":3}"#),
    ("minecraft:chirp", r#"{"sound_event":"minecraft:music_disc.chirp","length_in_seconds":185,"comparator_output":4}"#),
    ("minecraft:far", r#"{"sound_event":"minecraft:music_disc.far","length_in_seconds":174,"comparator_output":5}"#),
    ("minecraft:mall", r#"{"sound_event":"minecraft:music_disc.mall","length_in_seconds":197,"comparator_output":6}"#),
    ("minecraft:mellohi", r#"{"sound_event":"minecraft:music_disc.mellohi","length_in_seconds":96,"comparator_output":7}"#),
    ("minecraft:stal", r#"{"sound_event":"minecraft:music_disc.stal","length_in_seconds":150,"comparator_output":8}"#),
    ("minecraft:strad", r#"{"sound_event":"minecraft:music_disc.strad","length_in_seconds":188,"comparator_output":9}"#),
    ("minecraft:ward", r#"{"sound_event":"minecraft:music_disc.ward","length_in_seconds":251,"comparator_output":10}"#),
    ("minecraft:11", r#"{"sound_event":"minecraft:music_disc.11","length_in_seconds":71,"comparator_output":11}"#),
    ("minecraft:wait", r#"{"sound_event":"minecraft:music_disc.wait","length_in_seconds":237,"comparator_output":12}"#),
    ("minecraft:otherside", r#"{"sound_event":"minecraft:music_disc.otherside","length_in_seconds":195,"comparator_output":14}"#),
    ("minecraft:5", r#"{"sound_event":"minecraft:music_disc.5","length_in_seconds":178,"comparator_output":15}"#),
    ("minecraft:pigstep", r#"{"sound_event":"minecraft:music_disc.pigstep","length_in_seconds":148,"comparator_output":13}"#),
    ("minecraft:relic", r#"{"sound_event":"minecraft:music_disc.relic","length_in_seconds":219,"comparator_output":14}"#),
    ("minecraft:creator", r#"{"sound_event":"minecraft:music_disc.creator","length_in_seconds":176,"comparator_output":12}"#),
    ("minecraft:creator_music_box", r#"{"sound_event":"minecraft:music_disc.creator_music_box","length_in_seconds":73,"comparator_output":11}"#),
    ("minecraft:precipice", r#"{"sound_event":"minecraft:music_disc.precipice","length_in_seconds":299,"comparator_output":13}"#),
];

/// One embedded definition table, selected exactly as a root load
/// selects it: parsed by [`parse`] and kept only where the vanilla
/// load's conditions allow the id. Positions are preserved (`None`
/// for a malformed or conditioned-out entry) instead of compacting
/// the survivors: the goat-horn table is indexed by Bedrock variant
/// and the song table by LevelEvent disc order, so dropping an entry
/// must leave its slot empty rather than shifting every later
/// variant/disc onto its neighbour's sound, duration and data.
fn embedded_definitions(
    table: &[(&str, &str)],
    kind: &str,
) -> Vec<Option<(String, Value)>> {
    table
        .iter()
        .map(|(id, json)| {
            let value = parse(Path::new(""), kind, id, json.as_bytes())?;
            PackOverlay::NONE
                .conditions
                .allows_id(&value, kind, id)
                .then(|| (id.to_string(), value))
        })
        .collect()
}

/// The embedded vanilla songs aligned to LevelEvent disc order,
/// selected by [`embedded_definitions`]: slot `n` is disc data
/// `n + 1`'s definition or `None`, never a later disc's. This one
/// selected table owns lookup, length and disc data alike -- a
/// by-id map beside it would be a second selection owner whose
/// survivors could disagree with the order table's.
fn vanilla_jukebox_songs_aligned() -> &'static [Option<(String, Value)>] {
    static SONGS: OnceLock<Vec<Option<(String, Value)>>> = OnceLock::new();
    SONGS.get_or_init(|| embedded_definitions(VANILLA_JUKEBOX_SONGS, "jukebox_song"))
}

/// The song name a disc item names (`music_disc_cat`, bare or
/// `minecraft:`-namespaced, is `cat`); `None` for a non-disc or an
/// invalid name. Canonicalized through [`canonical_id`] itself (the
/// `Identifier` rule the overlay ids above go through): a padded or
/// upper-case disc name (` Minecraft:Music_Disc_Cat `) names the same
/// song, and must not signal 0 / refuse to park where the canonical
/// name plays; a structurally or charset-invalid name
/// (`a:b:music_disc_cat`, whose last segment alone would have
/// matched, or `mine$craft:music_disc_cat`) names no song. A foreign
/// namespace names no vanilla song either: `mymod:music_disc_cat` is
/// a distinct (custom/plugin) item, not the vanilla disc, so it must
/// not park in a jukebox, signal a comparator output or play the
/// vanilla track -- the same foreign-namespace refusal the banner/
/// dye owners apply, where this suffix-only match admitted it.
/// An already-canonical bare or `minecraft:`-namespaced name whose
/// song part is plain `[a-z0-9_]` is borrowed straight from the
/// input: canonicalizing it is the identity, so this per-query path
/// (comparator / disc acceptance) allocates neither the canonical
/// id nor the song name. Every other spelling takes the
/// `canonical_id` path above unchanged.
fn disc_song_name(disc_item: &str) -> Option<std::borrow::Cow<'_, str>> {
    let plain = disc_item
        .strip_prefix("minecraft:music_disc_")
        .or_else(|| disc_item.strip_prefix("music_disc_"));
    if let Some(name) = plain {
        if !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Some(std::borrow::Cow::Borrowed(name));
        }
    }
    let canonical = canonical_id(disc_item)?;
    let (namespace, short) = canonical.split_once(':')?;
    (namespace == "minecraft")
        .then(|| {
            short
                .strip_prefix("music_disc_")
                .map(|name| std::borrow::Cow::Owned(name.to_owned()))
        })
        .flatten()
}

/// The vanilla song a disc item plays; `None` for a non-disc or a
/// disc with no vanilla song.
fn vanilla_jukebox_song(disc_item: &str) -> Option<&'static Value> {
    let name = disc_song_name(disc_item)?;
    // Every selected id is `minecraft:<name>`, so compare the name
    // part exactly instead of allocating a formatted id per lookup
    // (this runs on every comparator/disc-acceptance query).
    vanilla_jukebox_songs_aligned()
        .iter()
        .flatten()
        .find(|(song_id, _)| song_id.strip_prefix("minecraft:") == Some(&*name))
        .map(|(_, song)| song)
}

/// Whether `disc_item` is a disc a jukebox accepts by hand: it
/// plays a selected vanilla song, the same presence test
/// [`jukebox_comparator_output`] signals from (every vanilla
/// `comparator_output` is 1..=15, so presence and signal > 0 agree
/// on the embedded table). A name merely containing `music_disc`
/// (`music_disc_999`, `music_discfake`, `fake_music_disc_cat`)
/// plays no song and does not park, matching the hopper/dropper
/// slot acceptance in `src/containers.rs`.
pub fn jukebox_disc_accepted(disc_item: &str) -> bool {
    vanilla_jukebox_song(disc_item).is_some()
}

/// `JukeboxSong.comparatorOutput` of the song `disc_item` plays: the
/// comparator signal of a jukebox holding it, and the disc-acceptance
/// test (a disc with no vanilla song signals 0 and does not park).
pub fn jukebox_comparator_output(disc_item: &str) -> u8 {
    vanilla_jukebox_song(disc_item)
        .and_then(|song| song["comparator_output"].as_i64())
        .unwrap_or(0)
        .clamp(0, 15) as u8
}

/// `JukeboxSong.lengthInSeconds` of the song `disc_item` plays, in ticks
/// (the `load_songs` ceiling), for the playback redstone pulse. An
/// unknown disc (or a selected song with no positive length) falls
/// back to the longest vanilla track, so the pulse always eventually
/// clears instead of sticking on or dropping the tick it starts, at
/// the named cost of outliving a shorter unknown track.
pub fn jukebox_length_ticks(disc_item: &str) -> u64 {
    let ticks = |song: &Value| {
        (song["length_in_seconds"].as_f64().unwrap_or(0.0) * 20.0).ceil() as u64
    };
    vanilla_jukebox_song(disc_item)
        .map(ticks)
        .filter(|ticks| *ticks > 0)
        .unwrap_or_else(|| {
            vanilla_jukebox_songs_aligned()
                .iter()
                .flatten()
                .map(|(_, song)| ticks(song))
                .max()
                .unwrap_or(0)
        })
}

/// Bedrock LevelEvent 1006 disc data for the song `disc_item` plays:
/// its 1-based position in the vanilla disc order (the embedded
/// table's order above; 0 is stop, never returned here). A disc with
/// no vanilla song falls back to 1, the value the deleted hand-listed
/// order in `src/server.rs` returned, so an unknown disc still emits a
/// playable event instead of stop. Canonicalized exactly as
/// [`vanilla_jukebox_song`], so a disc that parks and pulses also
/// emits its own data.
pub fn jukebox_disc_data(disc_item: &str) -> i64 {
    let Some(name) = disc_song_name(disc_item) else {
        return 1;
    };
    // The selected aligned table is the owner, not the raw table: a
    // song the selection dropped (malformed or conditioned out)
    // signals no comparator output and does not park, so its empty
    // slot must not still emit its position as playable disc data.
    vanilla_jukebox_songs_aligned()
        .iter()
        .position(|slot| {
            slot.as_ref().is_some_and(|(song_id, _)| {
                song_id.strip_prefix("minecraft:") == Some(&*name)
            })
        })
        .map(|i| i as i64 + 1)
        .unwrap_or(1)
}

/// The vanilla goat-horn `instrument` definitions
/// (`data/minecraft/instrument`), embedded for the same reason as the
/// songs above, in Bedrock variant (aux/meta 0..=7) order: the
/// `regular_goat_horns` tag (ponder/sing/seek/feel) then
/// `screaming_goat_horns` (admire/call/yearn/dream). Vanilla values:
/// `use_duration` 7s, `range` 256, no `durability_damage`.
const VANILLA_GOAT_HORN_INSTRUMENTS: &[(&str, &str)] = &[
    ("minecraft:ponder_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.0","use_duration":7.0,"range":256.0}"#),
    ("minecraft:sing_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.1","use_duration":7.0,"range":256.0}"#),
    ("minecraft:seek_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.2","use_duration":7.0,"range":256.0}"#),
    ("minecraft:feel_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.3","use_duration":7.0,"range":256.0}"#),
    ("minecraft:admire_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.4","use_duration":7.0,"range":256.0}"#),
    ("minecraft:call_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.5","use_duration":7.0,"range":256.0}"#),
    ("minecraft:yearn_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.6","use_duration":7.0,"range":256.0}"#),
    ("minecraft:dream_goat_horn", r#"{"sound_event":"minecraft:item.goat_horn.sound.7","use_duration":7.0,"range":256.0}"#),
];

/// The embedded vanilla goat-horn instruments aligned to Bedrock
/// variant order, selected by [`embedded_definitions`]: slot `n` is
/// variant `n`'s definition or `None`, never a later variant's.
fn goat_horn_instruments_aligned() -> &'static [Option<(String, Value)>] {
    static INSTRUMENTS: OnceLock<Vec<Option<(String, Value)>>> = OnceLock::new();
    INSTRUMENTS
        .get_or_init(|| embedded_definitions(VANILLA_GOAT_HORN_INSTRUMENTS, "instrument"))
}

/// The selected embedded goat-horn definitions in variant order. The
/// catalog seeding (`Items::insert_goat_horn_instruments`) reads the
/// definitions from here instead of restating them; the per-variant
/// answers below read the aligned table instead, so a dropped entry
/// cannot shift them.
pub(super) fn goat_horn_instrument_definitions() -> &'static [(String, Value)] {
    static DEFINITIONS: OnceLock<Vec<(String, Value)>> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        goat_horn_instruments_aligned()
            .iter()
            .flatten()
            .cloned()
            .collect()
    })
}

/// The selected definition in Bedrock variant slot `variant`, or
/// `None` outside 0..=7 / for a dropped entry: the one aligned-slot
/// lookup the four per-variant answers below share.
fn goat_horn_definition(variant: usize) -> Option<&'static (String, Value)> {
    goat_horn_instruments_aligned().get(variant)?.as_ref()
}

/// Bedrock cue name of an instrument `sound_event`, in either
/// `SoundEvent.CODEC` form the parent module's `sound_event` owner
/// accepts when seeding the catalog from these same definitions
/// (a bare id string, or the inline `{sound_id}` object), with the
/// default namespace (`minecraft:` or a leading `:`) stripped as
/// Bedrock `PlaySound` names the cue. Reading only the string form
/// here diverged from that owner: an object-form definition seeded
/// a resolvable catalog instrument yet answered `None` here, which
/// the toot-cue caller in `src/animations.rs` `expect`s on. An
/// empty id names no cue and answers `None`, never an empty
/// `PlaySound` name. The spelling must already be the canonical
/// id (or its bare / empty-namespace form), the same
/// [`canonical_id`] rule the disc and overlay ids go through:
/// stripping only a literal `minecraft:` prefix returned a
/// whitespace-only, padded, upper-case or charset/structurally
/// invalid id (`" "`, `"minecraft: "`, `" Minecraft:Item.X "`,
/// `a:b:c`, `mine$craft:item.x`) verbatim as a bogus cue name no
/// client can play, where such an id names no sound at all. A
/// canonical foreign-namespace id is kept whole, as before.
fn bedrock_sound_name(sound_event: &Value) -> Option<&str> {
    let sound = match sound_event {
        Value::String(sound) => sound.as_str(),
        Value::Object(object) => object.get("sound_id")?.as_str()?,
        _ => return None,
    };
    let canonical = canonical_id(sound)?;
    if sound != canonical
        && canonical.strip_prefix("minecraft:") != Some(sound)
        && canonical.strip_prefix("minecraft") != Some(sound)
    {
        return None;
    }
    let name = sound
        .strip_prefix("minecraft:")
        .or_else(|| sound.strip_prefix(':'))
        .unwrap_or(sound);
    (!name.is_empty()).then_some(name)
}

/// Bedrock cue sound name for goat-horn variant 0..=7: the
/// instrument's `sound_event` as [`bedrock_sound_name`] reads it;
/// `None` outside 0..=7.
pub fn goat_horn_sound(variant: u8) -> Option<&'static str> {
    let (_, definition) = goat_horn_definition(usize::from(variant))?;
    bedrock_sound_name(&definition["sound_event"])
}

/// `Instrument.useDuration` of goat-horn variant 0..=7 in ticks
/// (`InstrumentItem.getUseDuration`: floor after the float
/// multiplication, via the parent module's `instrument_use_ticks`):
/// how long the toot pose holds and, in seconds, the horn's use
/// cooldown; `None` outside 0..=7.
pub fn goat_horn_use_duration_ticks(variant: u8) -> Option<u64> {
    let (_, definition) = goat_horn_definition(usize::from(variant))?;
    let seconds = definition["use_duration"].as_f64().unwrap_or(0.0) as f32;
    Some(instrument_use_ticks(seconds).max(0) as u64)
}

/// PlaySound volume of goat-horn variant 0..=7: Horizon's
/// `InstrumentItem` plays the instrument at `range / 16` (the
/// vanilla `range` 256 carries 256 blocks, volume 16), not the
/// hand-listed 1.0 (16-block carry) the toot cues sent before;
/// `None` outside 0..=7. A missing or negative `range` answers 0,
/// never a negative PlaySound volume (the same floor
/// [`goat_horn_use_duration_ticks`] applies to its ticks).
pub fn goat_horn_volume(variant: u8) -> Option<f32> {
    let (_, definition) = goat_horn_definition(usize::from(variant))?;
    let range = definition["range"].as_f64().unwrap_or(0.0) as f32;
    Some((range / 16.0).max(0.0))
}

/// Name of the goat-horn variant a creative entry's meta selects
/// (`ponder` .. `dream`, the instrument id less its namespace and
/// `_goat_horn` suffix); `None` when the meta is not a real variant.
pub fn goat_horn_variant_name(meta: u32) -> Option<&'static str> {
    let (id, _) = goat_horn_definition(usize::try_from(meta).ok()?)?;
    id.strip_prefix("minecraft:")?.strip_suffix("_goat_horn")
}

#[cfg(test)]
mod tests {
    use super::data_files;
    use horizon_world::loot::PackOverlay;
    use serde_json::json;
    use std::fs;

    // Counts log records naming one test's unique root, so the
    // selected-file test below can prove a malformed file that was
    // never selected is not parsed (and so not warned about).
    // Installed once for the whole test binary; records naming any
    // other root are ignored, and no other test reads the log.
    static LOG_MARKER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static LOG_MARKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    struct MarkedLogger;

    impl log::Log for MarkedLogger {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            if LOG_MARKER
                .get()
                .is_some_and(|marker| record.args().to_string().contains(marker.as_str()))
            {
                LOG_MARKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }

        fn flush(&self) {}
    }

    static MARKED_LOGGER: MarkedLogger = MarkedLogger;

    #[test]
    fn malformed_winning_overlay_stays_absent_and_never_uncovers_lower() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let mut overlay_files = Vec::new();
        for kind in ["jukebox_song", "enchantment"] {
            let dir = root.join("data/demo").join(kind);
            fs::create_dir_all(&dir).unwrap();
            // Root version and a valid lower pack version both exist; the
            // malformed top pack file must hide both, not uncover either.
            fs::write(
                dir.join("entry.json"),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
            overlay_files.push((
                format!("{kind}/demo:entry"),
                vec![
                    json!({"description": "lower"}).to_string().into_bytes(),
                    b"{malformed".to_vec(),
                ],
            ));
            // A valid winning overlay still replaces the root.
            fs::write(
                dir.join("other.json"),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
            overlay_files.push((
                format!("{kind}/demo:other"),
                vec![json!({"description": "winning"}).to_string().into_bytes()],
            ));
        }
        let overlay = PackOverlay {
            files: &overlay_files,
            ..PackOverlay::NONE
        };
        for kind in ["jukebox_song", "enchantment"] {
            let selected = data_files(&root, kind, &overlay);
            assert!(
                !selected.contains_key("demo:entry"),
                "{kind}: malformed winner uncovered a lower version: {selected:?}"
            );
            assert_eq!(selected["demo:other"]["description"], "winning");
            assert_eq!(selected.len(), 1);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn noncanonical_overlay_ids_replace_and_remove_the_canonical_root_id() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-qualified-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let mut overlay_files = Vec::new();
        for kind in ["jukebox_song", "enchantment"] {
            let dir = root.join("data/minecraft").join(kind);
            fs::create_dir_all(&dir).unwrap();
            for name in ["entry", "other", "third"] {
                fs::write(
                    dir.join(format!("{name}.json")),
                    json!({"description": "root"}).to_string(),
                )
                .unwrap();
            }
            // Bare and padded/upper-case ids name `minecraft:entry` and
            // `minecraft:third`; the empty-namespace malformed winner
            // removes `minecraft:other` instead of sitting beside it.
            overlay_files.push((
                format!("{kind}/entry"),
                vec![json!({"description": "bare"}).to_string().into_bytes()],
            ));
            overlay_files.push((format!("{kind}/:other"), vec![b"{malformed".to_vec()]));
            overlay_files.push((
                format!("{kind}/ Minecraft:Third "),
                vec![json!({"description": "padded"}).to_string().into_bytes()],
            ));
            // An entry with no versions selects nothing and must not
            // delete the root file it names.
            fs::write(
                dir.join("kept.json"),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
            overlay_files.push((format!("{kind}/minecraft:kept"), vec![]));
            // Structurally invalid overlay ids name no resource: they
            // must not leak an empty-string entry (or delete a root
            // file), even with a valid winning file.
            for invalid in [
                "minecraft:",
                "a:b:c",
                "   ",
                // Charset-invalid per `Identifier.isValidNamespace`/
                // `isValidPath`: no lookup can match these either.
                "minecraft:entry!",
                "mine$craft:entry",
                "..:entry",
            ] {
                overlay_files.push((
                    format!("{kind}/{invalid}"),
                    vec![json!({"description": "invalid"}).to_string().into_bytes()],
                ));
            }
            // An upper-case root folder/file names the canonical id.
            let upper_dir = root.join("data/Minecraft").join(kind);
            fs::create_dir_all(&upper_dir).unwrap();
            fs::write(
                upper_dir.join("Upper.json"),
                json!({"description": "upper root"}).to_string(),
            )
            .unwrap();
            // Two root files canonicalizing to one id: the file at the
            // canonical path is selected, the upper-case alias never
            // uncovers it -- valid canonical beats the alias, and a
            // malformed canonical stays absent instead of reviving it.
            fs::write(
                dir.join("pair.json"),
                json!({"description": "canonical"}).to_string(),
            )
            .unwrap();
            fs::write(
                upper_dir.join("Pair.json"),
                json!({"description": "alias"}).to_string(),
            )
            .unwrap();
            // A charset-invalid root file name selects nothing.
            fs::write(
                dir.join("bogus!.json"),
                json!({"description": "bogus"}).to_string(),
            )
            .unwrap();
            fs::write(dir.join("dupe.json"), "{malformed").unwrap();
            fs::write(
                upper_dir.join("Dupe.json"),
                json!({"description": "alias"}).to_string(),
            )
            .unwrap();
        }
        let overlay = PackOverlay {
            files: &overlay_files,
            ..PackOverlay::NONE
        };
        for kind in ["jukebox_song", "enchantment"] {
            let selected = data_files(&root, kind, &overlay);
            assert_eq!(selected.len(), 5, "{kind}: {selected:?}");
            assert_eq!(selected["minecraft:upper"]["description"], "upper root");
            assert_eq!(selected["minecraft:pair"]["description"], "canonical");
            assert!(!selected.contains_key("minecraft:dupe"), "{kind}");
            assert!(!selected.contains_key(""), "{kind}: invalid id leaked");
            assert_eq!(selected["minecraft:kept"]["description"], "root");
            assert_eq!(selected["minecraft:entry"]["description"], "bare");
            assert_eq!(selected["minecraft:third"]["description"], "padded");
            assert!(!selected.contains_key("minecraft:other"), "{kind}");
            assert!(
                selected.keys().all(|id| id.starts_with("minecraft:")),
                "{kind}: non-canonical id leaked: {selected:?}"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn non_object_winner_and_overlay_alias_order_never_uncover_or_override() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-object-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/jukebox_song");
        fs::create_dir_all(&dir).unwrap();
        for name in ["entry", "other", "third"] {
            fs::write(
                dir.join(format!("{name}.json")),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
        }
        // A non-object top file is malformed for an object codec: it
        // removes the root entry instead of minting a defaulted one.
        // The canonical overlay entry beats its bare alias in either
        // slice order, including when the canonical winner is malformed.
        let overlay_files = vec![
            ("jukebox_song/minecraft:entry".to_string(), vec![b"[]".to_vec()]),
            (
                "jukebox_song/other".to_string(),
                vec![json!({"description": "alias"}).to_string().into_bytes()],
            ),
            (
                "jukebox_song/minecraft:other".to_string(),
                vec![json!({"description": "canonical"}).to_string().into_bytes()],
            ),
            (
                "jukebox_song/minecraft:third".to_string(),
                vec![b"\"nope\"".to_vec()],
            ),
            (
                "jukebox_song/third".to_string(),
                vec![json!({"description": "alias"}).to_string().into_bytes()],
            ),
        ];
        let overlay = PackOverlay {
            files: &overlay_files,
            ..PackOverlay::NONE
        };
        let selected = data_files(&root, "jukebox_song", &overlay);
        assert_eq!(selected.len(), 1, "{selected:?}");
        assert_eq!(selected["minecraft:other"]["description"], "canonical");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn overlay_alias_and_duplicate_ties_are_slice_order_independent() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-tie-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/jukebox_song");
        fs::create_dir_all(&dir).unwrap();
        for name in ["entry", "other"] {
            fs::write(
                dir.join(format!("{name}.json")),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
        }
        // Two aliases of `minecraft:entry` (bare valid, empty-namespace
        // malformed) and the canonical `minecraft:other` key twice
        // (valid beside a non-object): whichever order the overlay slice
        // lists them in, the same entry must be selected, instead of
        // the last-listed alias/duplicate winning by accident.
        let entries = vec![
            (
                "jukebox_song/entry".to_string(),
                vec![json!({"description": "bare"}).to_string().into_bytes()],
            ),
            ("jukebox_song/:entry".to_string(), vec![b"{malformed".to_vec()]),
            (
                "jukebox_song/minecraft:other".to_string(),
                vec![json!({"description": "valid"}).to_string().into_bytes()],
            ),
            (
                "jukebox_song/minecraft:other".to_string(),
                vec![b"[]".to_vec()],
            ),
        ];
        let mut reversed = entries.clone();
        reversed.reverse();
        let mut results = Vec::new();
        for files in [&entries, &reversed] {
            let overlay = PackOverlay {
                files,
                ..PackOverlay::NONE
            };
            results.push(data_files(&root, "jukebox_song", &overlay));
        }
        assert_eq!(results[0], results[1], "slice order decided the winner");
        // The deterministic winners: bare `entry` (greatest alias raw
        // id) replaces the root, and the valid `other` object bytes
        // sort after the non-object `[]` bytes, so it replaces the
        // root too.
        assert_eq!(results[0].len(), 2, "{:?}", results[0]);
        assert_eq!(results[0]["minecraft:entry"]["description"], "bare");
        assert_eq!(results[0]["minecraft:other"]["description"], "valid");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bom_prefixed_root_and_winning_overlay_files_load() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-bom-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let bom = |value: serde_json::Value| {
            let mut bytes = b"\xef\xbb\xbf".to_vec();
            bytes.extend(value.to_string().into_bytes());
            bytes
        };
        let mut overlay_files = Vec::new();
        for kind in ["jukebox_song", "enchantment"] {
            let dir = root.join("data/demo").join(kind);
            fs::create_dir_all(&dir).unwrap();
            // A BOM'd root file loads instead of selecting nothing.
            fs::write(
                dir.join("entry.json"),
                bom(json!({"description": "root"})),
            )
            .unwrap();
            // A BOM'd winning overlay replaces the root instead of
            // deleting it as a malformed winner.
            fs::write(
                dir.join("other.json"),
                json!({"description": "root"}).to_string(),
            )
            .unwrap();
            overlay_files.push((
                format!("{kind}/demo:other"),
                vec![bom(json!({"description": "winning"}))],
            ));
        }
        let overlay = PackOverlay {
            files: &overlay_files,
            ..PackOverlay::NONE
        };
        for kind in ["jukebox_song", "enchantment"] {
            let selected = data_files(&root, kind, &overlay);
            assert_eq!(selected.len(), 2, "{kind}: {selected:?}");
            assert_eq!(selected["demo:entry"]["description"], "root");
            assert_eq!(selected["demo:other"]["description"], "winning");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_the_selected_enchantment_file_is_parsed_and_warned_about() {
        let root = std::env::temp_dir().join(format!(
            "horizon-condition-files-selected-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("data/minecraft/enchantment");
        fs::create_dir_all(&dir).unwrap();
        // A malformed root replaced by a valid canonical winner, with
        // a malformed bare alias and a malformed canonical duplicate
        // beside it: none of the three non-selected files is parsed,
        // so none warns as a skipped malformed enchantment.
        fs::write(dir.join("entry.json"), "{malformed").unwrap();
        // A malformed root with no overlay is the selected file: it
        // still warns exactly once and stays absent.
        fs::write(dir.join("other.json"), "{malformed").unwrap();
        let overlay_files = vec![
            (
                "enchantment/entry".to_string(),
                vec![b"{malformed".to_vec()],
            ),
            (
                "enchantment/minecraft:entry".to_string(),
                vec![b"[]".to_vec()],
            ),
            (
                "enchantment/minecraft:entry".to_string(),
                vec![json!({"description": "winning"}).to_string().into_bytes()],
            ),
        ];
        let overlay = PackOverlay {
            files: &overlay_files,
            ..PackOverlay::NONE
        };
        let _ = LOG_MARKER.set(root.display().to_string());
        let _ = log::set_logger(&MARKED_LOGGER);
        log::set_max_level(log::LevelFilter::Warn);
        LOG_MARKED.store(0, std::sync::atomic::Ordering::SeqCst);
        let selected = data_files(&root, "enchantment", &overlay);
        assert_eq!(selected.len(), 1, "{selected:?}");
        assert_eq!(selected["minecraft:entry"]["description"], "winning");
        assert_eq!(
            LOG_MARKED.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "a non-selected malformed file was parsed and warned about"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn vanilla_jukebox_songs_answer_comparator_and_length_for_every_disc() {
        use super::{
            jukebox_comparator_output, jukebox_disc_accepted, jukebox_disc_data,
            jukebox_length_ticks,
        };
        // (disc, comparator_output, length_in_seconds) for every 1.21.50
        // disc, the values the deleted src/ tables carried.
        let discs: &[(&str, u8, u64)] = &[
            ("music_disc_13", 1, 178),
            ("music_disc_cat", 2, 185),
            ("music_disc_blocks", 3, 345),
            ("music_disc_chirp", 4, 185),
            ("music_disc_far", 5, 174),
            ("music_disc_mall", 6, 197),
            ("music_disc_mellohi", 7, 96),
            ("music_disc_stal", 8, 150),
            ("music_disc_strad", 9, 188),
            ("music_disc_ward", 10, 251),
            ("music_disc_11", 11, 71),
            ("music_disc_wait", 12, 237),
            ("music_disc_otherside", 14, 195),
            ("music_disc_5", 15, 178),
            ("music_disc_pigstep", 13, 148),
            ("music_disc_relic", 14, 219),
            ("music_disc_creator", 12, 176),
            ("music_disc_creator_music_box", 11, 73),
            ("music_disc_precipice", 13, 299),
        ];
        assert_eq!(
            super::vanilla_jukebox_songs_aligned()
                .iter()
                .flatten()
                .count(),
            discs.len()
        );
        for (index, (disc, comparator, seconds)) in discs.iter().enumerate() {
            for item in [disc.to_string(), format!("minecraft:{disc}")] {
                assert!(jukebox_disc_accepted(&item), "{item}");
                assert_eq!(jukebox_comparator_output(&item), *comparator, "{item}");
                assert_eq!(jukebox_length_ticks(&item), seconds * 20, "{item}");
                // LevelEvent data is the 1-based vanilla disc order.
                assert_eq!(jukebox_disc_data(&item), index as i64 + 1, "{item}");
            }
        }
        // Padded / upper-case names canonicalize to the same song.
        assert_eq!(jukebox_comparator_output(" Minecraft:Music_Disc_Cat "), 2);
        assert_eq!(jukebox_length_ticks("MUSIC_DISC_CAT"), 185 * 20);
        assert_eq!(jukebox_disc_data(" Minecraft:Music_Disc_Cat "), 2);
        // No vanilla song: no comparator signal, and the playback pulse
        // falls back to the longest vanilla track (blocks).
        for item in [
            "minecraft:music_disc_999",
            // Merely containing `music_disc` is not a disc: the
            // hand-insert arm's old substring check parked and
            // played these as disc data 1.
            "minecraft:music_discfake",
            "minecraft:fake_music_disc_cat",
            // Near misses of a real song name: the lookup compares
            // the whole name part, so a prefix/suffix of `cat` (or a
            // sub-path under it) is not the cat disc.
            "minecraft:music_disc_cat2",
            "minecraft:music_disc_ca",
            "minecraft:music_disc_cat/extra",
            "minecraft:stone",
            "",
            // Structurally invalid: the last segment alone is a real
            // disc, but the name as a whole names no item.
            "a:b:music_disc_cat",
            "music_disc cat",
            // Charset-invalid namespace: names no item, plays nothing.
            "mine$craft:music_disc_cat",
            // Foreign namespace: a distinct custom item, not the
            // vanilla disc -- it must not park or play vanilla cat.
            "mymod:music_disc_cat",
        ] {
            assert!(!jukebox_disc_accepted(item), "{item}");
            assert_eq!(jukebox_comparator_output(item), 0, "{item}");
            assert_eq!(jukebox_length_ticks(item), 345 * 20, "{item}");
            // Never stop (0): unknown discs fall back to data 1.
            assert_eq!(jukebox_disc_data(item), 1, "{item}");
        }
    }

    #[test]
    fn disc_song_name_borrows_already_canonical_names() {
        use std::borrow::Cow;
        // Already-canonical spellings borrow the song name from the
        // input (no canonical-id or name allocation per query) and
        // answer exactly what the canonicalizing path answers.
        for (item, name) in [
            ("music_disc_cat", "cat"),
            ("minecraft:music_disc_cat", "cat"),
            ("minecraft:music_disc_13", "13"),
            ("music_disc_creator_music_box", "creator_music_box"),
        ] {
            assert!(
                matches!(super::disc_song_name(item), Some(Cow::Borrowed(got)) if got == name),
                "{item}"
            );
        }
        // Non-canonical spellings still canonicalize (owned), and
        // names outside the plain fast path keep their old answers:
        // a sub-path name, the empty song name, and refusals.
        for (item, name) in [
            (" Minecraft:Music_Disc_Cat ", Some("cat")),
            ("MUSIC_DISC_CAT", Some("cat")),
            (":music_disc_cat", Some("cat")),
            ("minecraft:music_disc_cat/extra", Some("cat/extra")),
            ("minecraft:music_disc_", Some("")),
            ("mymod:music_disc_cat", None),
            ("a:b:music_disc_cat", None),
            ("mine$craft:music_disc_cat", None),
            ("minecraft:stone", None),
        ] {
            assert_eq!(super::disc_song_name(item).as_deref(), name, "{item}");
        }
        assert!(matches!(
            super::disc_song_name(" Minecraft:Music_Disc_Cat "),
            Some(Cow::Owned(_))
        ));
    }

    #[test]
    fn vanilla_goat_horn_instruments_answer_sound_and_variant_for_every_aux() {
        use super::{
            goat_horn_instrument_definitions, goat_horn_sound, goat_horn_use_duration_ticks,
            goat_horn_variant_name, goat_horn_volume,
        };
        // (variant name, sound_event) in Bedrock aux order, the values
        // the deleted items.rs / src/items.rs tables carried.
        let variants: &[(&str, &str)] = &[
            ("ponder", "minecraft:item.goat_horn.sound.0"),
            ("sing", "minecraft:item.goat_horn.sound.1"),
            ("seek", "minecraft:item.goat_horn.sound.2"),
            ("feel", "minecraft:item.goat_horn.sound.3"),
            ("admire", "minecraft:item.goat_horn.sound.4"),
            ("call", "minecraft:item.goat_horn.sound.5"),
            ("yearn", "minecraft:item.goat_horn.sound.6"),
            ("dream", "minecraft:item.goat_horn.sound.7"),
        ];
        let definitions = goat_horn_instrument_definitions();
        assert_eq!(definitions.len(), variants.len());
        for (index, (name, sound)) in variants.iter().enumerate() {
            assert_eq!(
                definitions[index].0,
                format!("minecraft:{name}_goat_horn")
            );
            assert_eq!(definitions[index].1["sound_event"], *sound);
            assert_eq!(definitions[index].1["use_duration"], 7.0);
            assert_eq!(definitions[index].1["range"], 256.0);
            assert_eq!(
                goat_horn_sound(index as u8),
                sound.strip_prefix("minecraft:")
            );
            assert_eq!(goat_horn_variant_name(index as u32), Some(*name));
            // use_duration 7s floors to 140 ticks for every variant:
            // the toot pose duration / horn cooldown the deleted
            // src/animations.rs and src/items.rs values carried.
            assert_eq!(goat_horn_use_duration_ticks(index as u8), Some(140));
            // range 256 plays at volume range/16 = 16, the toot
            // PlaySound volume the deleted 1.0s understated.
            assert_eq!(goat_horn_volume(index as u8), Some(16.0));
        }
        assert_eq!(goat_horn_volume(8), None);
        assert_eq!(goat_horn_use_duration_ticks(8), None);
        assert_eq!(goat_horn_sound(8), None);
        assert_eq!(goat_horn_variant_name(8), None);
        assert_eq!(goat_horn_variant_name(u32::MAX), None);
    }

    #[test]
    fn goat_horn_sound_reads_both_sound_event_codec_forms() {
        use super::bedrock_sound_name;
        // Both `SoundEvent.CODEC` forms, each default-namespace
        // spelling, name the same Bedrock cue.
        for value in [
            json!("minecraft:item.goat_horn.sound.0"),
            json!("item.goat_horn.sound.0"),
            json!(":item.goat_horn.sound.0"),
            json!({"sound_id": "minecraft:item.goat_horn.sound.0"}),
            json!({"sound_id": "item.goat_horn.sound.0", "range": 256.0}),
        ] {
            assert_eq!(
                bedrock_sound_name(&value),
                Some("item.goat_horn.sound.0"),
                "{value}"
            );
        }
        // A canonical foreign-namespace id is kept whole.
        assert_eq!(
            bedrock_sound_name(&json!("mymod:item.goat_horn.sound.0")),
            Some("mymod:item.goat_horn.sound.0")
        );
        // No id, an empty id and a non-id name no cue; neither does
        // a whitespace-only, padded, upper-case or charset/
        // structurally invalid spelling, which previously came back
        // verbatim as a bogus PlaySound cue name.
        for value in [
            json!(""),
            json!("minecraft:"),
            json!(":"),
            json!(" "),
            json!("minecraft: "),
            json!(" Minecraft:item.goat_horn.sound.0 "),
            json!("minecraft:Item.Goat_Horn.Sound.0"),
            json!("a:b:c"),
            json!("mine$craft:item.goat_horn.sound.0"),
            json!({"sound_id": "minecraft:item.goat_horn.sound.0!"}),
            json!({"range": 256.0}),
            json!({"sound_id": 7}),
            json!(7),
        ] {
            assert_eq!(bedrock_sound_name(&value), None, "{value}");
        }
    }

    #[test]
    fn embedded_selection_preserves_table_positions() {
        // A malformed or conditioned-out embedded entry leaves its
        // slot empty: compacting the survivors would answer variant
        // `n` (or disc order `n`) with the next entry's definition.
        let table: &[(&str, &str)] = &[
            ("minecraft:first", r#"{"description":"first"}"#),
            ("minecraft:broken", "[]"),
            (
                "minecraft:conditioned",
                r#"{"neoforge:conditions":[{"type":"neoforge:mod_loaded","modid":"no_such_mod"}]}"#,
            ),
            ("minecraft:last", r#"{"description":"last"}"#),
        ];
        let selected = super::embedded_definitions(table, "instrument");
        assert_eq!(selected.len(), table.len());
        assert_eq!(selected[0].as_ref().unwrap().0, "minecraft:first");
        assert!(selected[1].is_none(), "malformed entry kept its slot");
        assert!(selected[2].is_none(), "conditioned-out entry kept its slot");
        assert_eq!(selected[3].as_ref().unwrap().0, "minecraft:last");
    }
}
