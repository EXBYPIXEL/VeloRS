//! Caller audit 2026-12-16 (grep src+crates, no cargo):
//! the fixed/flat, checkerboard, definition, and
//! default overworld arms are production-routed:
//! `config` validates the `flat-biome` and
//! `checkerboard-biomes` keys through this module at
//! parse/load and stores them canonical (both out of
//! the parse-only census: `config::PARSE_ONLY_KEYS`
//! is 22 keys, `ALL_PARSE_ONLY_KEYS` 27, neither key
//! in either list), and `server::World`
//! routes both into production chunk generation
//! (below), so a non-default value changes generated
//! chunks. Multi-noise / preset / registered / mapped
//! definition arms are chunk-wired through the same
//! installed-source seam (below), and the overworld
//! arm is `worldgen::Gen`'s default selection
//! (`OVERWORLD_ARM_IS_LIVE` is `true`). Remaining
//! honesty flags [`VANILLA_OFFSETS_TRANSCRIBED`] and
//! [`VANILLA_END_EROSION_IDENTITY_PROVEN`] stay
//! `false`; the End erosion identity is unproven.
//!
//! Bedrock boundary over the vendored Horizon biome
//! sources (`horizon_world::worldgen::biome_source`,
//! LGPL-3.0-or-later, same licence as this tree; this
//! note is the attribution). Horizon decides the sample
//! (`FixedBiomeSource`, `CheckerboardBiomeSource`,
//! `EndBiomeSource`, and definition resolution via
//! `BiomeSourceDefinition::resolve` ->
//! `ResolvedBiomeSource` -> `BiomeSourceResolver`); this
//! file only maps Java biome names to Bedrock numeric
//! ids. The overworld multi-noise arm delegates to the
//! existing `crate::biome_params::BiomeSearcher` (the
//! overworld authority is `live48::biome` behind that
//! searcher; `worldgen::Gen` routes its default
//! surface/cave selection through this arm and holds
//! no direct-searcher duplicate).
//!
//! Production callers, exactly:
//! - Fixed/flat: LIVE and server-routed.
//!   `server::World::from_config` snapshots
//!   `config.flat_biome_id()` verbatim (error included);
//!   `World::chunk` (the sole production generation
//!   entry) installs it on the cached `Gen` for that
//!   chunk only (`gen.set_flat_biome_id`, previous value
//!   restored after, panic included) and passes it to
//!   the dimension flat/disabled fallback
//!   (`dimensions::generate_dimension_chunk_options_
//!   with_flat_biome`). `Gen::generate`'s flat/void
//!   branch calls `generate_flat_or_void_with_flat_
//!   biome(cx, cz, self.flat_biome_id.clone())`: for a
//!   true flat world it propagates the result's error
//!   (fail-closed in `World::chunk`, never a substitute
//!   plains chunk) and samples
//!   [`BedrockBiomeSource::fixed_biomes_at_quarts`] for
//!   all 256 columns all-or-nothing (a bad id errors
//!   before any column is filled); void and
//!   generation-disabled non-flat stay plains without
//!   consulting the value. The legacy infallible plains
//!   wrapper is deleted. Config validation via
//!   [`BedrockBiomeSource::flat_from_config`] remains
//!   live at parse/load (invalid = config error naming
//!   the value, never silently plains), and a
//!   non-default `flat-biome` now reaches chunk fill.
//! - End: LIVE diagnostic, zero delta.
//!   `dimensions::generate_dimension_chunk_options`
//!   (non-nether branch) calls
//!   `dimensions::end_biome_diagnostic(seed, centre
//!   column)` once per chunk, routing to
//!   [`end_biome_diagnostic_for_seed`]; the writer
//!   reduces it explicitly (`diagnostic.bedrock_id()`,
//!   `Err(_) => BIOME_THE_END`, `debug_assert_eq!` 9).
//!   Bedrock 1.21.50 has only `the_end` (id 9); Java's
//!   five-way split (centre / highlands / midlands /
//!   small islands / barrens) survives in
//!   [`EndBiomeDiagnostic`] up to that write, but every
//!   variant's `bedrock_id()` is 9 and no ids were
//!   invented for the four Java-only biomes. Executing
//!   is not vanilla proof: the erosion field's identity
//!   with vanilla's router `erosion` slot is unproven
//!   ([`VANILLA_END_EROSION_IDENTITY_PROVEN`] is
//!   `false`; no pinned vanilla `noise_settings/end`
//!   document exists in-repo).
//! - Overworld arm (`BedrockBiomeSource::overworld`
//!   via `sample_climate`/`sample_cave_climate`):
//!   LIVE as the default selection. `worldgen::Gen`
//!   holds one instance per search role
//!   (`biome_source` surface at depth 0,
//!   `cave_biome_source` cave competition), replacing
//!   its former direct `BiomeSearcher` fields in the
//!   same change that flipped
//!   `OVERWORLD_ARM_IS_LIVE` to `true`; tie state and
//!   answers are identical (same searcher behind the
//!   arm, separate surface/cave instances as before,
//!   reset via `reset_previous` on cache trim /
//!   selection install).
//! - Checkerboard sampling: LIVE and server-routed.
//!   `config`'s `checkerboard-biomes` parse/load
//!   resolves each member through
//!   [`BedrockBiomeSource::flat_from_config`] and calls
//!   `validate_checkerboard_config_entry` (`pub(crate)`)
//!   on the resolved members + scale before storing
//!   anything, so an invalid scale/member is a config
//!   error naming the value, never clamped, defaulted,
//!   or dropped. `server::World` snapshots the value,
//!   rebuilds `config.checkerboard_source()` per chunk
//!   (`checkerboard_source_snapshot`), and routes it
//!   through `worldgen::with_cached_gen_checkerboard_
//!   source` in `World::chunk` (install/generate/
//!   restore; its error fails the chunk closed, never a
//!   substitute multi-noise chunk); spawn search sees
//!   the same selection via `Gen::with_options_and_
//!   checkerboard_source`. The installed board IS the
//!   biome source in worldgen column/cave selection
//!   (`installed_biome_at_quart_origin` ->
//!   `sample_quart`), bypassing the multi-noise cache.
//!   Default empty = none selected, changes nothing;
//!   setting it does not alter `level-type`. The
//!   `biome_params::checkerboard_biome_at_quart` wrapper
//!   remains test-only; production samples the
//!   installed source directly.
//! - JSON/definition path ([`decode_definition`],
//!   [`resolve_definition`], [`resolve_definition_json`],
//!   [`encode_definition`], [`ResolvedBiomeSampler`]):
//!   LIVE via config. `flat-biome` and
//!   `checkerboard-biomes` accept a Horizon JSON
//!   definition document (value starting with `{`)
//!   beside their properties grammar; config routes it
//!   through [`definition_from_config_json`] (decode +
//!   resolve + encode-canonicalise + one
//!   [`ResolvedBiomeSampler`] sample cross-checked
//!   against the converted source), so a JSON fixed
//!   definition changes flat chunk fill and a JSON
//!   checkerboard changes column/cave biome selection
//!   exactly as the properties forms do. The stored
//!   canonical form stays the properties grammar
//!   (`flat-biome=desert`, `checkerboard-biomes=
//!   scale=2;desert,plains`): the JSON document is
//!   NOT the server.properties grammar and is never
//!   rendered back into it. Multi-noise / preset /
//!   registered / mapped documents on
//!   `checkerboard-biomes` (the biome-source selection
//!   key) decode, resolve, and install as the chunk
//!   biome source: worldgen passes its production
//!   climate sample + depth into `sample_quart`, the
//!   multi-noise/preset arms answer through the
//!   single-owner `live48::biome` searcher behind
//!   `biome_params::BiomeSearcher` (preset overworld =
//!   that same shared searcher, no second owner), and
//!   registered/mapped arms sample Horizon's resolved
//!   source with the same climate lanes. Their stored
//!   form stays the JSON document verbatim (no
//!   properties grammar can restate them). On
//!   `flat-biome` every non-fixed arm still refuses
//!   with [`BiomeSourceLaneError::
//!   UnsupportedDefinitionArm`] naming it: a flat
//!   world has one biome, and substituting one arm's
//!   centre sample would be a silent lie. The bundled overworld preset table is
//!   this tree's own points, NOT a transcribed vanilla
//!   table: offsets are still the local
//!   `BUILDER_OFFSET = 0.0`, unverified against vanilla
//!   ([`VANILLA_OFFSETS_TRANSCRIBED`] is `false`). The
//!   `minecraft:nether` preset has NO bundled table in
//!   this tree: without a caller-supplied table it errors
//!   `MissingPresetTable` naming the preset -- no nether
//!   table is invented here.
//!
//! This pass deleted only zero-caller dead `pub`
//! wrappers (grep-verified across src+crates excluding
//! this file's tests; the retained core entry each
//! wrapped is named in the lane report): name-based
//! fixed/checkerboard constructors, block-position
//! sample forms, one-shot resolved sampling, the JSON
//! encode wrapper, sampler possible-list delegations,
//! diagnostic name/identity accessors,
//! `SampleInputs::climate`, and the constant-climate
//! helper (now a test-local helper). The
//! fixed/checkerboard arms were kept and have since
//! been server-routed into chunk output (above); the
//! JSON/definition path is config-routed (below).
//!
//! The overworld arm is live as the default
//! selection (above); the remaining honesty flags
//! (offsets, End erosion) stay `false`.
//!
//! `sample_climate` / `sample_cave_climate` are
//! `pub(crate)` production methods called by
//! `worldgen::Gen`'s default surface/cave selection;
//! the `try_*` forms serve `sample_quart` and tests. `sample_climate`'s panics — on a
//! non-overworld source and on an unusable (non-finite /
//! out-of-bound) climate sample — are unreachable from
//! `sample_quart`, which excludes
//! fixed/checkerboard/End and then routes the overworld
//! arm through the fallible `try_sample_climate`, so a
//! corrupt climate sample is `Err(MissingClimate)`
//! there, never a crash. Both panics are
//! internal-misuse guards only, with the `try_*` forms
//! for unknown-kind sources and for samples that must
//! fail as errors.

use std::collections::{BTreeMap, BTreeSet};

use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
use horizon_world::worldgen::DecodeError;
use horizon_world::worldgen::biome_source::{
    classify_end_erosion, end_erosion_sample_position as horizon_end_erosion_sample_position,
    BiomeSet, BiomeSourceCatalog, BiomeSourceDefinition, BiomeSourceError,
    BiomeSourceResolver, CheckerboardBiomeSource, CheckerboardError, EndBiomeSource,
    EndErosionBiome, FixedBiomeSource, ResolvedBiomeSource,
};
use horizon_world::worldgen::climate::{ClimateSampler, ClimateVolume};

use crate::biome_params::{
    bedrock_id_for_java_name, java_name_for_bedrock_id, BEDROCK_BIOME_NAMES,
};
// Overworld-arm imports: production since the arm is
// routed in `sample_quart` (module header).
use crate::biome_params::{climate_target, is_cave_biome, BiomeSearcher};
use crate::commands::BIOME_NAMES;
use crate::dimensions::{BIOME_HELL, BIOME_SOULSAND_VALLEY, BIOME_THE_END};

/// Whether the overworld points' offsets were transcribed from
/// vanilla's preset list. They were not: every offset is the
/// local `BUILDER_OFFSET = 0.0` in `biome_params.rs`, unverified
/// against vanilla (no preset table exists in-repo). Kept as a
/// named constant so no caller can mistake this wrapper for a
/// vanilla-exact multi-noise source.
pub const VANILLA_OFFSETS_TRANSCRIBED: bool = false;

/// The five Java End biomes Horizon's `EndBiomeSource` chooses
/// between. Bedrock has only `the_end`; see the module header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EndBiome {
    Center,
    Highlands,
    Midlands,
    Islands,
    Barrens,
}

impl EndBiome {
    pub const ALL: [EndBiome; 5] = [
        EndBiome::Center,
        EndBiome::Highlands,
        EndBiome::Midlands,
        EndBiome::Islands,
        EndBiome::Barrens,
    ];

    /// Namespaced Java name, exactly as Horizon's runtime
    /// resolves `BiomeSourceDefinition::End`.
    pub const fn java_name(self) -> &'static str {
        match self {
            EndBiome::Center => "minecraft:the_end",
            EndBiome::Highlands => "minecraft:end_highlands",
            EndBiome::Midlands => "minecraft:end_midlands",
            EndBiome::Islands => "minecraft:small_end_islands",
            EndBiome::Barrens => "minecraft:end_barrens",
        }
    }

    /// Inverse of [`Self::java_name`], accepting every spelling
    /// Horizon's identifier decoder normalises to the
    /// `minecraft:` namespace (bare `the_end`, empty-namespace
    /// `:the_end`, namespaced `minecraft:the_end` — the same
    /// grammar `is_end_erosion_function` already accepts for
    /// density functions). A foreign namespace is a different
    /// biome however similar its path: `velors:the_end` is
    /// `None`, never collapsed to Bedrock id 9.
    pub fn from_java_name(name: &str) -> Option<EndBiome> {
        let bare = bare_minecraft_name(name)?;
        EndBiome::ALL
            .into_iter()
            .find(|biome| biome.java_name().strip_prefix("minecraft:") == Some(bare))
    }

    /// Bedrock numeric id. All five collapse to `the_end` (9):
    /// Bedrock 1.21.50 defines no highlands/midlands/islands/
    /// barrens biome, so inventing ids would corrupt the wire
    /// biome storage.
    pub fn bedrock_id(self) -> i32 {
        BIOME_THE_END
    }
}

/// Inputs a sample may need, depending on the source kind.
/// Fixed/checkerboard need none; End needs `erosion`; the
/// overworld multi-noise arm needs `climate5` + `depth`.
/// Missing inputs are errors, never silently defaulted.
pub struct SampleInputs<'a> {
    pub erosion: Option<(&'a dyn DensitySampler, &'a mut SamplerContext)>,
    /// (temperature, humidity, continentalness, erosion,
    /// weirdness), as `worldgen::Gen::climate_at` returns.
    pub climate5: Option<[f64; 5]>,
    /// Depth axis value (see `biome_params::depth_at`); 0 at the
    /// surface.
    pub depth: f64,
}

impl SampleInputs<'_> {
    pub fn none() -> Self {
        SampleInputs {
            erosion: None,
            climate5: None,
            depth: 0.0,
        }
    }
}

#[derive(Debug)]
pub enum BiomeSourceLaneError {
    Checkerboard(CheckerboardError),
    Sample(SampleError),
    /// End sample outside the central circle without an
    /// erosion sampler supplied by the caller (see the
    /// erosion identity contract at [`end_erosion_sampler`]).
    MissingErosion,
    /// `end_biome_quart` on a source that is not the End source.
    NotEndSource,
    /// `try_sample_climate` / `try_sample_cave_climate` on a
    /// source that is not the overworld multi-noise arm
    /// (pass21; the mirror of [`Self::NotEndSource`], so a
    /// caller holding an unknown-kind source need not risk
    /// `sample_climate`'s panic).
    NotOverworldSource,
    /// Overworld sample without a climate sample.
    MissingClimate,
    /// `sample_prepared` on a multi-noise/region source
    /// without the volume `prepare_volume` returned for it.
    /// Horizon's runtime would silently fall back to a
    /// scalar climate resample; this lane refuses, so a
    /// caller that lost its volume cannot quietly lose the
    /// bulk path (or sample fields the prepared extent
    /// never covered).
    MissingVolume,
    /// `sample_prepared` on a stateless source
    /// (fixed/checkerboard/End/registered, or a mapper over
    /// one) handed a climate volume. Horizon's runtime
    /// ignores the volume for those arms — extent checks
    /// included — so a volume prepared for another source
    /// or extent would be silently discarded and the
    /// wiring mistake masked; this lane refuses it.
    UnexpectedVolume,
    /// `sample_prepared` handed a volume prepared for a
    /// different climate sampler or resolved source than
    /// the sampling sampler's. Horizon's `ClimateVolume`
    /// carries no provenance, so its runtime silently
    /// answers from the other sampler's fields; this lane
    /// stamps volumes at `prepare_volume` (see
    /// `PreparedClimateVolume`) and refuses the mismatch
    /// before any sampling or tie-state change.
    MismatchedVolume,
    /// A Java biome name with no Bedrock id in
    /// `biome_params::BEDROCK_BIOME_NAMES` and not an End biome.
    UnknownJavaBiome(String),
    /// A raw Bedrock biome id with no entry in
    /// `commands::BIOME_NAMES` (pass23): `fixed` /
    /// `checkerboard` refuse it at construction instead of
    /// sampling an invented id onto the wire.
    UnknownBedrockBiomeId(i32),
    /// Checkerboard `scale` outside the vanilla codec range
    /// `0..=62`: [`BedrockBiomeSource::checkerboard`] and
    /// the definition entry points ([`resolve_definition`],
    /// encode) refuse it at entry, naming the scale,
    /// instead of passing Horizon's unrestricted runtime
    /// scale through (where the shift distance would
    /// silently mask modulo 32 and alias another cell
    /// size). Warn, never clamp: the scale is not clamped
    /// to `0`/`62` and not defaulted to the codec's absent-
    /// field default `2`. Distinct from [`Self::Decode`]:
    /// that is the JSON codec refusing a document, this is
    /// this lane refusing a config/definition value.
    InvalidCheckerboardScale(i32),
    /// Vendored resolver failure with no lane variant of its
    /// own (definition-driven sources). Pass12 audit: the
    /// checkerboard/sample failures the vendored resolver
    /// wraps are NOT reported here — they unwrap to
    /// [`Self::Checkerboard`] / [`Self::Sample`], the same
    /// variants the direct sources return for the same
    /// failure, so a caller matching those variants cannot
    /// miss the definition-driven path. The decode failure
    /// unwraps to [`Self::Decode`] for the same reason (that
    /// variant arrived in pass20, after the pass12 unwrap,
    /// and the conversion was not updated with it).
    Resolved(BiomeSourceError),
    /// Horizon's JSON codec refused a definition (pass20:
    /// [`decode_definition`]) —
    /// unknown biome/preset/source, malformed JSON, or a
    /// scale outside the codec's `0..=62`. Kept distinct
    /// from [`Self::UnknownJavaBiome`]: that is this lane's
    /// Bedrock-id mapping refusing a name Horizon accepted,
    /// this is Horizon refusing the document itself.
    Decode(DecodeError),
    /// Checkerboard `#tag` set (JSON decode): this lane's
    /// catalog registers no biome tags, so every `#tag`
    /// checkerboard fails — previously as Horizon's generic
    /// `Decode(Field("unknown biome tag"))` (or a `Registry`
    /// string inside a holder-set object), which named
    /// neither the tag nor the reason. Payload is the tag
    /// exactly as written, `#` included. No tag membership
    /// is invented or bundled to make it pass; listing the
    /// biomes explicitly is the supported form until a real
    /// tag registry is supplied.
    UnregisteredBiomeTag(String),
    /// Multi-noise preset with no external quantized table
    /// supplied to [`resolve_definition`]: Horizon's
    /// `MissingPreset` carries no name, so the caller could
    /// not tell which preset's table to supply (or that a
    /// table, not a different document, is what is missing
    /// — the preset holder itself decoded fine). Payload is
    /// the canonical preset name. No vanilla preset table
    /// is bundled or invented; supplying one in `presets`
    /// is the only way through.
    MissingPresetTable(String),
    /// Inline biome holder object where a biome id string
    /// belongs (`"biome": {...}`, a checkerboard list entry
    /// object, a multi-noise entry's `"biome": {...}`):
    /// vanilla's holder grammar admits an inline biome
    /// definition there, Horizon's codec reads only id
    /// strings, and the refusal previously surfaced as a
    /// bare serde type error naming neither field nor fix.
    /// Payload is the field path (`biome`, `biomes[]`,
    /// `biomes[].biome`). Distinct from the supported
    /// inline forms: a checkerboard holder-set object
    /// (`neoforge:or`/`and`/`not`/`any`) and a multi-noise
    /// inline preset object (`"preset": {"preset": ...}`)
    /// still decode.
    InlineBiomeHolder(&'static str),
    /// A decoded+resolved JSON definition whose arm the
    /// config surface cannot route into chunk generation
    /// yet (multi-noise / preset / registered / mapped
    /// via `flat-biome` / `checkerboard-biomes`, or a
    /// non-fixed arm via `flat-biome`, non-checkerboard
    /// via `checkerboard-biomes`). Payload names the arm.
    /// The document itself is valid Horizon grammar; the
    /// refusal is this lane's routing limit, stated
    /// instead of silently substituting another source.
    UnsupportedDefinitionArm(String),
}

impl From<DecodeError> for BiomeSourceLaneError {
    fn from(e: DecodeError) -> Self {
        Self::Decode(e)
    }
}

impl std::fmt::Display for BiomeSourceLaneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Exhaustive match, no wildcard arm: a new variant
        // must get its own message here instead of silently
        // inheriting a generic one. Every message is
        // prefixed with the variant that produced it
        // (`Resolved(Biome): ...` for the nested resolver
        // arms), so a log line names both the variant and
        // its cause -- in particular a direct
        // `Checkerboard`/`Sample`/`Decode` failure is
        // distinguishable from the same inner failure
        // arriving wrapped in `Resolved`.
        // The refusals a document/config author can act on
        // get a sentence naming the fix; wrapped Horizon
        // failures delegate to the inner error's Display
        // (they previously fell through to this lane's
        // Debug form, e.g. `Decode(Field("scale"))`,
        // discarding Horizon's own message). The three config-value
        // refusals below previously fell through to bare
        // Debug (`InvalidCheckerboardScale(63)`), naming
        // neither the accepted range nor that the value is
        // refused rather than clamped/defaulted — the exact
        // facts their variant docs promise the caller.
        match self {
            Self::InvalidCheckerboardScale(scale) => write!(
                f,
                "InvalidCheckerboardScale: checkerboard scale {scale} is outside the \
                 vanilla codec range 0..=62; it is refused, \
                 not clamped to the range or defaulted to 2"
            ),
            Self::UnknownBedrockBiomeId(id) => write!(
                f,
                "UnknownBedrockBiomeId: Bedrock biome id {id} is not a registered \
                 Bedrock biome; name a real biome id instead \
                 of sampling an invented one"
            ),
            Self::UnknownJavaBiome(name) => write!(
                f,
                "UnknownJavaBiome: Java biome {name} has no Bedrock biome id in \
                 this lane's table; it is refused, not mapped \
                 to a substitute biome"
            ),
            Self::UnregisteredBiomeTag(tag) => write!(
                f,
                "UnregisteredBiomeTag: biome tag {tag} is not registered in this lane's \
                 catalog (no tag membership is bundled); list the \
                 checkerboard biomes explicitly instead"
            ),
            Self::MissingPresetTable(name) => write!(
                f,
                "MissingPresetTable: multi-noise preset {name} has no external \
                 quantized preset table supplied (none is \
                 bundled); pass one for {name} in `presets`"
            ),
            Self::InlineBiomeHolder(field) => write!(
                f,
                "InlineBiomeHolder: inline biome holder object at `{field}` is not \
                 supported; name a registered biome id string \
                 instead"
            ),
            Self::UnsupportedDefinitionArm(arm) => write!(
                f,
                "UnsupportedDefinitionArm: biome source definition arm {arm} \
                 decodes and resolves but cannot be routed \
                 into chunk generation from this config key \
                 yet; it is refused, not substituted"
            ),
            // Wiring refusals get the same treatment: bare
            // Debug (`MissingVolume`) names neither what the
            // caller must supply nor that nothing was sampled
            // or silently substituted in its place.
            Self::MissingErosion => write!(
                f,
                "MissingErosion: End sample outside the central circle needs an \
                 erosion sampler; none was supplied and no \
                 erosion value was fabricated"
            ),
            Self::NotEndSource => write!(
                f,
                "NotEndSource: end biome sample requested from a source that \
                 is not the End source; check the source kind \
                 before sampling"
            ),
            Self::NotOverworldSource => write!(
                f,
                "NotOverworldSource: climate sample requested from a source that is \
                 not the overworld multi-noise arm; check the \
                 source kind before sampling"
            ),
            Self::MissingClimate => write!(
                f,
                "MissingClimate: overworld sample needs a climate sample; none \
                 usable was supplied and no climate was \
                 defaulted"
            ),
            Self::MissingVolume => write!(
                f,
                "MissingVolume: prepared sample needs the climate volume \
                 `prepare_volume` returned for this source; \
                 none was supplied and no scalar resample was \
                 substituted"
            ),
            Self::UnexpectedVolume => write!(
                f,
                "UnexpectedVolume: stateless source was handed a climate volume \
                 it cannot use; the volume was refused, not \
                 silently discarded"
            ),
            Self::MismatchedVolume => write!(
                f,
                "MismatchedVolume: climate volume was prepared for a different \
                 sampler or source than the one sampling; \
                 prepare a volume for this source instead"
            ),
            Self::Checkerboard(e) => write!(f, "Checkerboard: {e}"),
            Self::Sample(e) => write!(f, "Sample: {e}"),
            // Horizon's `BiomeSourceError` Display is its
            // Debug form, so delegating the whole `Resolved`
            // arm printed `Registered("modid:chaos")`,
            // `Biome(OutsideVolume)`, `Regions(Version(3))`
            // and bare `MissingPreset` — discarding the
            // inner errors' own sentences (both `BiomeError`
            // and `RegionError` Display properly) and, for
            // the two payload-less/name-only variants,
            // naming neither the cause nor the fix. Match
            // the inner variant instead: wrapped failures
            // delegate to the inner Display, the rest get a
            // sentence. The checkerboard/sample/decode arms
            // cannot arrive via `From` (it unwraps them),
            // but `Resolved` is constructible directly, so
            // they delegate too rather than Debug-print.
            Self::Resolved(BiomeSourceError::Registered(name)) => write!(
                f,
                "Resolved(Registered): registered biome source {name} is gone or no \
                 longer fits this world's biomes; use a \
                 built-in biome source instead"
            ),
            Self::Resolved(BiomeSourceError::MissingPreset) => write!(
                f,
                "Resolved(MissingPreset): multi-noise preset has no external quantized \
                 preset table supplied (none is bundled); \
                 supply one in `presets`"
            ),
            Self::Resolved(BiomeSourceError::Biome(e)) => {
                write!(f, "Resolved(Biome): {e}")
            }
            Self::Resolved(BiomeSourceError::Regions(e)) => {
                write!(f, "Resolved(Regions): {e}")
            }
            Self::Resolved(BiomeSourceError::Checkerboard(e)) => {
                write!(f, "Resolved(Checkerboard): {e}")
            }
            Self::Resolved(BiomeSourceError::Sample(e)) => {
                write!(f, "Resolved(Sample): {e}")
            }
            Self::Resolved(BiomeSourceError::Decode(e)) => {
                write!(f, "Resolved(Decode): {e}")
            }
            Self::Decode(e) => write!(f, "Decode: {e}"),
        }
    }
}
impl std::error::Error for BiomeSourceLaneError {
    /// Wrapped Horizon failures stay reachable through the
    /// standard error chain: without this, `source()` was
    /// `None` for every variant, so a caller logging the
    /// chain (or downcasting the cause) lost the inner
    /// checkerboard/sample/decode/resolver error entirely
    /// even though each inner type is itself an `Error`.
    /// Lane-native refusals have no inner error: `None`.
    /// `Resolved` unwraps one more level where Horizon
    /// wrapped a real inner error: `BiomeSourceError`'s
    /// own `Error` impl is empty (its `source()` is
    /// `None`, its Display is Debug), so returning the
    /// wrapper severed the chain there -- a caller could
    /// neither log the `BiomeError`/`RegionError` sentence
    /// nor downcast the cause to it, the same loss the
    /// Display impl above avoids by matching the inner
    /// variant. `MissingPreset`/`Registered` wrap no
    /// inner error, so the wrapper itself stays the
    /// source and their identity survives boxing.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Checkerboard(e) => Some(e),
            Self::Sample(e) => Some(e),
            Self::Decode(e) => Some(e),
            Self::Resolved(BiomeSourceError::Biome(e)) => Some(e),
            Self::Resolved(BiomeSourceError::Regions(e)) => Some(e),
            Self::Resolved(BiomeSourceError::Checkerboard(e)) => {
                Some(e)
            }
            Self::Resolved(BiomeSourceError::Sample(e)) => Some(e),
            Self::Resolved(BiomeSourceError::Decode(e)) => Some(e),
            // Registered/MissingPreset wrap no inner error:
            // the wrapper itself stays the source (above).
            // Named explicitly, not via a wildcard, so a
            // future `BiomeSourceError` variant cannot
            // silently inherit that treatment.
            Self::Resolved(
                e @ (BiomeSourceError::Registered(_)
                | BiomeSourceError::MissingPreset),
            ) => Some(e),
            // Lane-native refusals wrap nothing. Every
            // variant is named (no `_` arm): adding a
            // variant must force a source() decision here
            // instead of silently reporting no cause --
            // the End diagnostic refusals
            // (`MissingErosion`/`NotEndSource`) included.
            Self::MissingErosion
            | Self::NotEndSource
            | Self::NotOverworldSource
            | Self::MissingClimate
            | Self::MissingVolume
            | Self::UnexpectedVolume
            | Self::MismatchedVolume
            | Self::UnknownJavaBiome(_)
            | Self::UnknownBedrockBiomeId(_)
            | Self::InvalidCheckerboardScale(_)
            | Self::UnregisteredBiomeTag(_)
            | Self::MissingPresetTable(_)
            | Self::InlineBiomeHolder(_)
            | Self::UnsupportedDefinitionArm(_) => None,
        }
    }
}
impl From<CheckerboardError> for BiomeSourceLaneError {
    fn from(e: CheckerboardError) -> Self {
        Self::Checkerboard(e)
    }
}
impl From<SampleError> for BiomeSourceLaneError {
    fn from(e: SampleError) -> Self {
        Self::Sample(e)
    }
}
impl From<BiomeSourceError> for BiomeSourceLaneError {
    fn from(e: BiomeSourceError) -> Self {
        // Pass12: unwrap the two failures that already have
        // lane variants. Previously an empty checkerboard or
        // a failing erosion sampler reached the caller as
        // `Checkerboard(..)` / `Sample(..)` from the direct
        // sources but as `Resolved(Checkerboard(..))` /
        // `Resolved(Sample(..))` from a resolved definition —
        // the same Horizon failure under two names, so a
        // match on the direct variants silently missed the
        // definition-driven path. Pass20 then added the
        // `Decode` lane variant (for `decode_definition`)
        // without extending this unwrap, so the same Horizon
        // decode failure was `Decode(..)` direct but
        // `Resolved(Decode(..))` via a resolved definition.
        // Everything else (biome/region/registered
        // failures) has no lane variant and stays
        // `Resolved`. `MissingPreset` stays `Resolved` here
        // too — this conversion has no definition to take
        // the preset name from; `resolve_definition`, which
        // does, reports it as `MissingPresetTable(name)`.
        // Exhaustive, no `other =>` catch-all: a future
        // Horizon variant must be classified here (lane
        // variant of its own vs `Resolved`) instead of
        // silently landing in `Resolved`, where a caller
        // matching the typed variants would miss it.
        match e {
            BiomeSourceError::Checkerboard(e) => Self::Checkerboard(e),
            BiomeSourceError::Sample(e) => Self::Sample(e),
            BiomeSourceError::Decode(e) => Self::Decode(e),
            BiomeSourceError::Biome(e) => {
                Self::Resolved(BiomeSourceError::Biome(e))
            }
            BiomeSourceError::Regions(e) => {
                Self::Resolved(BiomeSourceError::Regions(e))
            }
            BiomeSourceError::MissingPreset => {
                Self::Resolved(BiomeSourceError::MissingPreset)
            }
            BiomeSourceError::Registered(name) => {
                Self::Resolved(BiomeSourceError::Registered(name))
            }
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod decode_unwrap_tests {
    use super::*;

    /// Regression: a Horizon decode failure must reach the
    /// caller as `Decode(..)` on both routes — direct
    /// (`From<DecodeError>`, as `decode_definition` returns)
    /// and wrapped in `BiomeSourceError` by the vendored
    /// resolver — never `Resolved(Decode(..))` on one of
    /// them, or a match on `Decode` misses that path.
    #[test]
    fn decode_failure_unwraps_on_both_routes() {
        assert!(matches!(
            BiomeSourceLaneError::from(DecodeError::Field("scale")),
            BiomeSourceLaneError::Decode(DecodeError::Field("scale"))
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Decode(
                DecodeError::Field("scale")
            )),
            BiomeSourceLaneError::Decode(DecodeError::Field("scale"))
        ));
    }

    /// Regression: a gone registered source stays
    /// `Resolved(Registered(name))`, payload intact, but
    /// must Display a sentence naming the source and the
    /// fix — Horizon's `BiomeSourceError` Display is its
    /// Debug form, so plain delegation printed
    /// `Registered("modid:chaos")` and nothing actionable.
    #[test]
    fn registered_failure_stays_resolved_and_displays_fix() {
        let error = BiomeSourceLaneError::from(
            BiomeSourceError::Registered("modid:chaos".to_owned()),
        );
        assert!(matches!(
            &error,
            BiomeSourceLaneError::Resolved(
                BiomeSourceError::Registered(name)
            ) if name == "modid:chaos"
        ));
        let text = error.to_string();
        assert!(text.contains("modid:chaos"), "{text}");
        assert!(text.contains("gone or no longer fits"), "{text}");
        assert!(text.contains("built-in biome source"), "{text}");
        assert!(!text.starts_with("Registered("), "{text}");
    }

    /// Regression: the same unwrap promise covers the
    /// checkerboard and sample failures — direct
    /// (`From<CheckerboardError>` / `From<SampleError>`) and
    /// wrapped in `BiomeSourceError` by the vendored
    /// resolver must land on the same lane variant, never
    /// `Resolved(Checkerboard(..))` / `Resolved(Sample(..))`
    /// on the definition-driven route. Failures with no
    /// lane variant stay `Resolved`, payload intact.
    #[test]
    fn checkerboard_and_sample_failures_unwrap_on_both_routes() {
        assert!(matches!(
            BiomeSourceLaneError::from(CheckerboardError::EmptyBiomes),
            BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            )
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            )),
            BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            )
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(SampleError::ZeroGradientPeriod),
            BiomeSourceLaneError::Sample(
                SampleError::ZeroGradientPeriod
            )
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Sample(
                SampleError::ZeroGradientPeriod
            )),
            BiomeSourceLaneError::Sample(
                SampleError::ZeroGradientPeriod
            )
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::MissingPreset),
            BiomeSourceLaneError::Resolved(
                BiomeSourceError::MissingPreset
            )
        ));
    }

    /// Regression: wrapped Horizon failures must Display
    /// the inner error's message, not this lane's Debug
    /// form (`Decode(Field("scale"))`), which discarded
    /// Horizon's own wording for every wrapped variant.
    #[test]
    fn wrapped_failures_display_inner_message() {
        assert_eq!(
            BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            )
            .to_string(),
            format!("Checkerboard: {}", CheckerboardError::EmptyBiomes)
        );
        assert_eq!(
            BiomeSourceLaneError::Sample(
                SampleError::ZeroGradientPeriod
            )
            .to_string(),
            format!("Sample: {}", SampleError::ZeroGradientPeriod)
        );
        // `Resolved` must not delegate to Horizon's
        // `BiomeSourceError` Display — that is its Debug
        // form, so `Biome(..)`/`Regions(..)` printed the
        // wrapper (`Biome(OutsideVolume)`) instead of the
        // inner sentence, and `MissingPreset` printed
        // bare. Inner failures delegate to the inner
        // Display; `MissingPreset` gets the fix sentence.
        assert_eq!(
            BiomeSourceLaneError::Resolved(BiomeSourceError::Biome(
                horizon_world::worldgen::biome::BiomeError::OutsideVolume
            ))
            .to_string(),
            "Resolved(Biome): biome query is outside the prepared quart volume"
        );
        assert_eq!(
            BiomeSourceLaneError::Resolved(BiomeSourceError::Regions(
                horizon_world::worldgen::biome_source::region_selector::RegionError::Version(3)
            ))
            .to_string(),
            "Resolved(Regions): unknown region selector version 3"
        );
        let preset = BiomeSourceLaneError::Resolved(
            BiomeSourceError::MissingPreset,
        )
        .to_string();
        assert!(preset.contains("no external quantized"), "{preset}");
        assert!(preset.contains("`presets`"), "{preset}");
        assert_ne!(preset, "MissingPreset");
        assert_eq!(
            BiomeSourceLaneError::Decode(DecodeError::Field("scale"))
                .to_string(),
            format!("Decode: {}", DecodeError::Field("scale"))
        );
        // The checkerboard/sample/decode arms cannot arrive
        // via `From` (it unwraps them), but `Resolved` is
        // constructible directly, so those arms must also
        // delegate to the inner Display — the pins above
        // cover only the direct lane variants and the
        // `Biome`/`Regions`/`MissingPreset` resolved arms,
        // leaving these three free to regress to the
        // wrapper's Debug form (`Checkerboard(EmptyBiomes)`)
        // unnoticed.
        assert_eq!(
            BiomeSourceLaneError::Resolved(
                BiomeSourceError::Checkerboard(
                    CheckerboardError::EmptyBiomes
                )
            )
            .to_string(),
            format!(
                "Resolved(Checkerboard): {}",
                CheckerboardError::EmptyBiomes
            )
        );
        assert_eq!(
            BiomeSourceLaneError::Resolved(BiomeSourceError::Sample(
                SampleError::ZeroGradientPeriod
            ))
            .to_string(),
            format!(
                "Resolved(Sample): {}",
                SampleError::ZeroGradientPeriod
            )
        );
        assert_eq!(
            BiomeSourceLaneError::Resolved(BiomeSourceError::Decode(
                DecodeError::Field("scale")
            ))
            .to_string(),
            format!("Resolved(Decode): {}", DecodeError::Field("scale"))
        );
    }

    /// Regression: wrapped Horizon failures must be the
    /// `source()` of the lane error (standard error chain),
    /// and lane-native refusals must have no source. The
    /// empty `Error` impl previously reported `None` for
    /// all of them, severing the chain at this lane.
    #[test]
    fn wrapped_failures_are_the_error_source() {
        use std::error::Error as _;

        let checkerboard = BiomeSourceLaneError::Checkerboard(
            CheckerboardError::EmptyBiomes,
        );
        assert_eq!(
            checkerboard.source().map(ToString::to_string),
            Some(CheckerboardError::EmptyBiomes.to_string())
        );

        let sample = BiomeSourceLaneError::Sample(
            SampleError::ZeroGradientPeriod,
        );
        assert_eq!(
            sample.source().map(ToString::to_string),
            Some(SampleError::ZeroGradientPeriod.to_string())
        );

        let decode = BiomeSourceLaneError::Decode(
            DecodeError::Field("scale"),
        );
        assert_eq!(
            decode.source().map(ToString::to_string),
            Some(DecodeError::Field("scale").to_string())
        );

        let resolved = BiomeSourceLaneError::Resolved(
            BiomeSourceError::MissingPreset,
        );
        assert_eq!(
            resolved.source().map(ToString::to_string),
            Some(BiomeSourceError::MissingPreset.to_string())
        );
        // MissingPreset/Registered wrap no inner error, so
        // the wrapper itself must stay the source with its
        // identity intact for downcasting (see `source()`).
        // String equality alone would also pass for a
        // fabricated error printing the same text, and
        // Registered was not pinned at all: regressing it
        // to `None` severed the chain unnoticed.
        assert!(matches!(
            resolved
                .source()
                .and_then(|e| e.downcast_ref::<BiomeSourceError>()),
            Some(BiomeSourceError::MissingPreset)
        ));
        let registered = BiomeSourceLaneError::Resolved(
            BiomeSourceError::Registered("modid:chaos".to_owned()),
        );
        assert!(matches!(
            registered
                .source()
                .and_then(|e| e.downcast_ref::<BiomeSourceError>()),
            Some(BiomeSourceError::Registered(name))
                if name == "modid:chaos"
        ));

        // `Resolved` wrapping a real inner error must
        // expose that inner error, not the
        // `BiomeSourceError` wrapper: the wrapper's
        // `Error` impl is empty, so returning it severed
        // the chain (its Display is Debug,
        // `Biome(OutsideVolume)`) and downcasting the
        // cause to `BiomeError`/`RegionError` failed.
        // These are the two inner failures with no lane
        // variant, i.e. the ones actually reachable via
        // `From<BiomeSourceError>`.
        let resolved_biome = BiomeSourceLaneError::Resolved(
            BiomeSourceError::Biome(
                horizon_world::worldgen::biome::BiomeError::OutsideVolume,
            ),
        );
        let source =
            resolved_biome.source().expect("inner biome error");
        assert_eq!(
            source.to_string(),
            "biome query is outside the prepared quart volume"
        );
        assert!(source
            .downcast_ref::<horizon_world::worldgen::biome::BiomeError>()
            .is_some());

        let resolved_regions = BiomeSourceLaneError::Resolved(
            BiomeSourceError::Regions(
                horizon_world::worldgen::biome_source::region_selector::RegionError::Version(3),
            ),
        );
        let source =
            resolved_regions.source().expect("inner region error");
        assert_eq!(
            source.to_string(),
            "unknown region selector version 3"
        );
        assert!(source
            .downcast_ref::<horizon_world::worldgen::biome_source::region_selector::RegionError>()
            .is_some());

        // Lane-native refusals wrap nothing -- every one
        // of them, End diagnostic refusals included, so
        // the exhaustive `source()` match cannot gain a
        // variant that reports a fabricated cause (or
        // lose one to a wildcard) unnoticed.
        for error in [
            BiomeSourceLaneError::MissingErosion,
            BiomeSourceLaneError::NotEndSource,
            BiomeSourceLaneError::NotOverworldSource,
            BiomeSourceLaneError::MissingClimate,
            BiomeSourceLaneError::MissingVolume,
            BiomeSourceLaneError::UnexpectedVolume,
            BiomeSourceLaneError::MismatchedVolume,
            BiomeSourceLaneError::UnknownJavaBiome(
                "minecraft:no_such_biome".to_owned(),
            ),
            BiomeSourceLaneError::UnknownBedrockBiomeId(999),
            BiomeSourceLaneError::InvalidCheckerboardScale(63),
            BiomeSourceLaneError::UnregisteredBiomeTag(
                "#minecraft:is_overworld".to_owned(),
            ),
            BiomeSourceLaneError::MissingPresetTable(
                "minecraft:overworld".to_owned(),
            ),
            BiomeSourceLaneError::InlineBiomeHolder("biomes[].biome"),
        ] {
            assert!(error.source().is_none(), "{error:?}");
        }
    }

    /// Regression: the config-value refusals must Display
    /// the offending value plus the fix, not bare Debug —
    /// a config author seeing `InvalidCheckerboardScale(63)`
    /// learns neither the `0..=62` range nor that the scale
    /// was refused instead of clamped/defaulted.
    #[test]
    fn config_value_refusals_display_value_and_fix() {
        let scale =
            BiomeSourceLaneError::InvalidCheckerboardScale(63).to_string();
        assert!(scale.contains("63"), "{scale}");
        assert!(scale.contains("0..=62"), "{scale}");
        assert!(scale.contains("not clamped"), "{scale}");

        let id =
            BiomeSourceLaneError::UnknownBedrockBiomeId(999).to_string();
        assert!(id.contains("999"), "{id}");
        assert!(id.contains("not a registered"), "{id}");

        let name = BiomeSourceLaneError::UnknownJavaBiome(
            "minecraft:no_such_biome".to_owned(),
        )
        .to_string();
        assert!(name.contains("minecraft:no_such_biome"), "{name}");
        assert!(name.contains("no Bedrock biome id"), "{name}");

        // The three document refusals added after this test
        // was written carry the same Display promise in
        // their variant docs; pin them here too, or a
        // refactor dropping one match arm silently returns
        // it to bare Debug (`UnregisteredBiomeTag("#x")`).
        let tag = BiomeSourceLaneError::UnregisteredBiomeTag(
            "#minecraft:is_overworld".to_owned(),
        )
        .to_string();
        assert!(tag.contains("#minecraft:is_overworld"), "{tag}");
        assert!(tag.contains("not registered"), "{tag}");
        assert!(tag.contains("explicitly"), "{tag}");

        let preset = BiomeSourceLaneError::MissingPresetTable(
            "minecraft:overworld".to_owned(),
        )
        .to_string();
        assert!(preset.contains("minecraft:overworld"), "{preset}");
        assert!(preset.contains("none is"), "{preset}");
        assert!(preset.contains("presets"), "{preset}");

        let holder =
            BiomeSourceLaneError::InlineBiomeHolder("biomes[].biome")
                .to_string();
        assert!(holder.contains("biomes[].biome"), "{holder}");
        assert!(holder.contains("not"), "{holder}");
        assert!(holder.contains("id string"), "{holder}");
    }

    /// Regression: wiring refusals must Display what the
    /// caller must supply/check, not bare Debug — a log
    /// line reading only `MissingVolume` does not say a
    /// `prepare_volume` volume was required or that no
    /// scalar resample silently replaced it.
    #[test]
    fn wiring_refusals_display_the_fix() {
        let cases = [
            (BiomeSourceLaneError::MissingErosion, "erosion sampler"),
            (BiomeSourceLaneError::NotEndSource, "not the End source"),
            (
                BiomeSourceLaneError::NotOverworldSource,
                "not the overworld",
            ),
            (BiomeSourceLaneError::MissingClimate, "climate sample"),
            (BiomeSourceLaneError::MissingVolume, "prepare_volume"),
            (
                BiomeSourceLaneError::UnexpectedVolume,
                "not silently discarded",
            ),
            (
                BiomeSourceLaneError::MismatchedVolume,
                "different sampler or source",
            ),
        ];
        for (error, needle) in cases {
            let text = error.to_string();
            assert!(text.contains(needle), "{text}");
            // A sentence, never the bare Debug variant name.
            assert!(text.contains(' '), "{text}");
        }
    }

    /// Every lane variant -- `Resolved` expanded to all
    /// seven inner `BiomeSourceError` variants -- must
    /// Display a message prefixed with its own variant
    /// name and naming its cause. The table is the pin
    /// for the exhaustive, no-wildcard Display match: a
    /// variant added without a message (or a wrapped arm
    /// regressing to bare inner delegation, making direct
    /// and `Resolved(..)` failures indistinguishable)
    /// fails here. Distinctness is asserted too, so no
    /// two variants may share one message.
    #[test]
    fn display_names_every_variant_and_its_cause() {
        let cases: Vec<(BiomeSourceLaneError, &str, String)> = vec![
            (
                BiomeSourceLaneError::Checkerboard(
                    CheckerboardError::EmptyBiomes,
                ),
                "Checkerboard: ",
                CheckerboardError::EmptyBiomes.to_string(),
            ),
            (
                BiomeSourceLaneError::Sample(
                    SampleError::ZeroGradientPeriod,
                ),
                "Sample: ",
                SampleError::ZeroGradientPeriod.to_string(),
            ),
            (
                BiomeSourceLaneError::MissingErosion,
                "MissingErosion: ",
                "erosion sampler".to_owned(),
            ),
            (
                BiomeSourceLaneError::NotEndSource,
                "NotEndSource: ",
                "not the End source".to_owned(),
            ),
            (
                BiomeSourceLaneError::NotOverworldSource,
                "NotOverworldSource: ",
                "not the overworld multi-noise arm".to_owned(),
            ),
            (
                BiomeSourceLaneError::MissingClimate,
                "MissingClimate: ",
                "climate sample".to_owned(),
            ),
            (
                BiomeSourceLaneError::MissingVolume,
                "MissingVolume: ",
                "prepare_volume".to_owned(),
            ),
            (
                BiomeSourceLaneError::UnexpectedVolume,
                "UnexpectedVolume: ",
                "silently discarded".to_owned(),
            ),
            (
                BiomeSourceLaneError::MismatchedVolume,
                "MismatchedVolume: ",
                "different sampler or source".to_owned(),
            ),
            (
                BiomeSourceLaneError::UnknownJavaBiome(
                    "minecraft:no_such_biome".to_owned(),
                ),
                "UnknownJavaBiome: ",
                "minecraft:no_such_biome".to_owned(),
            ),
            (
                BiomeSourceLaneError::UnknownBedrockBiomeId(999),
                "UnknownBedrockBiomeId: ",
                "999".to_owned(),
            ),
            (
                BiomeSourceLaneError::InvalidCheckerboardScale(63),
                "InvalidCheckerboardScale: ",
                "63".to_owned(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Registered(
                        "modid:chaos".to_owned(),
                    ),
                ),
                "Resolved(Registered): ",
                "modid:chaos".to_owned(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::MissingPreset,
                ),
                "Resolved(MissingPreset): ",
                "no external quantized".to_owned(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Biome(
                        horizon_world::worldgen::biome::BiomeError::OutsideVolume,
                    ),
                ),
                "Resolved(Biome): ",
                "outside the prepared quart volume".to_owned(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Regions(
                        horizon_world::worldgen::biome_source::region_selector::RegionError::Version(3),
                    ),
                ),
                "Resolved(Regions): ",
                "unknown region selector version 3".to_owned(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Checkerboard(
                        CheckerboardError::EmptyBiomes,
                    ),
                ),
                "Resolved(Checkerboard): ",
                CheckerboardError::EmptyBiomes.to_string(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Sample(
                        SampleError::ZeroGradientPeriod,
                    ),
                ),
                "Resolved(Sample): ",
                SampleError::ZeroGradientPeriod.to_string(),
            ),
            (
                BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Decode(DecodeError::Field(
                        "scale",
                    )),
                ),
                "Resolved(Decode): ",
                DecodeError::Field("scale").to_string(),
            ),
            (
                BiomeSourceLaneError::Decode(DecodeError::Field(
                    "scale",
                )),
                "Decode: ",
                DecodeError::Field("scale").to_string(),
            ),
            (
                BiomeSourceLaneError::UnregisteredBiomeTag(
                    "#minecraft:is_overworld".to_owned(),
                ),
                "UnregisteredBiomeTag: ",
                "#minecraft:is_overworld".to_owned(),
            ),
            (
                BiomeSourceLaneError::MissingPresetTable(
                    "minecraft:overworld".to_owned(),
                ),
                "MissingPresetTable: ",
                "minecraft:overworld".to_owned(),
            ),
            (
                BiomeSourceLaneError::InlineBiomeHolder(
                    "biomes[].biome",
                ),
                "InlineBiomeHolder: ",
                "biomes[].biome".to_owned(),
            ),
        ];
        // 17 lane variants, with `Resolved` counted once
        // per inner variant (7) instead of once: 23 cases.
        assert_eq!(cases.len(), 23);
        let mut seen = std::collections::HashSet::new();
        for (error, prefix, cause) in cases {
            let text = error.to_string();
            assert!(
                text.starts_with(prefix),
                "{error:?} displayed {text:?}, want prefix {prefix:?}"
            );
            assert!(
                text.contains(&cause),
                "{error:?} displayed {text:?}, want cause {cause:?}"
            );
            // A sentence naming the cause, never the bare
            // Debug form of the variant.
            assert!(text.len() > prefix.len(), "{text}");
            assert!(seen.insert(text), "duplicate Display message");
        }
    }

    /// Regression: the typed tag/preset/holder refusals
    /// are lane-native only. Their payloads stay exact
    /// (tag `#` included, canonical preset name, holder
    /// field path) and they wrap no inner error, boxed
    /// or not. No `From` route may fabricate them: bare
    /// `MissingPreset` carries no name to build
    /// `MissingPresetTable(name)` from, so it stays
    /// `Resolved(MissingPreset)` with the wrapper as its
    /// source; and the generic decode failures these
    /// variants replaced (`Field("unknown biome tag")`,
    /// a `Registry` string) stay `Decode(..)` with that
    /// inner error as source, on both the direct and
    /// resolver-wrapped routes -- reclassifying them in
    /// `From` would invent a tag/field the conversion
    /// never scanned for.
    #[test]
    fn typed_tag_preset_holder_errors_are_lane_native_not_from() {
        use std::error::Error as _;

        let tag = BiomeSourceLaneError::UnregisteredBiomeTag(
            "#minecraft:is_overworld".to_owned(),
        );
        assert!(matches!(
            &tag,
            BiomeSourceLaneError::UnregisteredBiomeTag(name)
                if name == "#minecraft:is_overworld"
        ));
        let preset = BiomeSourceLaneError::MissingPresetTable(
            "minecraft:overworld".to_owned(),
        );
        assert!(matches!(
            &preset,
            BiomeSourceLaneError::MissingPresetTable(name)
                if name == "minecraft:overworld"
        ));
        let holder =
            BiomeSourceLaneError::InlineBiomeHolder("biomes[].biome");
        assert!(matches!(
            &holder,
            BiomeSourceLaneError::InlineBiomeHolder(field)
                if *field == "biomes[].biome"
        ));
        for error in [tag, preset, holder] {
            assert!(error.source().is_none(), "{error:?}");
            let boxed: Box<dyn std::error::Error> = Box::new(error);
            assert!(boxed.source().is_none(), "{boxed}");
        }

        let from_preset = BiomeSourceLaneError::from(
            BiomeSourceError::MissingPreset,
        );
        assert!(matches!(
            &from_preset,
            BiomeSourceLaneError::Resolved(
                BiomeSourceError::MissingPreset
            )
        ));
        assert!(!matches!(
            &from_preset,
            BiomeSourceLaneError::MissingPresetTable(_)
        ));
        assert!(matches!(
            from_preset
                .source()
                .and_then(|e| e.downcast_ref::<BiomeSourceError>()),
            Some(BiomeSourceError::MissingPreset)
        ));

        for inner in [
            DecodeError::Field("unknown biome tag"),
            DecodeError::Registry(
                "unknown biome tag: #minecraft:is_overworld"
                    .to_owned(),
            ),
        ] {
            let inner_text = inner.to_string();
            let error = BiomeSourceLaneError::from(inner);
            assert!(
                matches!(&error, BiomeSourceLaneError::Decode(_)),
                "{error:?}"
            );
            assert!(!matches!(
                &error,
                BiomeSourceLaneError::UnregisteredBiomeTag(_)
                    | BiomeSourceLaneError::InlineBiomeHolder(_)
            ));
            assert_eq!(
                error.source().map(ToString::to_string),
                Some(inner_text)
            );
        }
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Decode(
                DecodeError::Field("unknown biome tag")
            )),
            BiomeSourceLaneError::Decode(DecodeError::Field(
                "unknown biome tag"
            ))
        ));
    }
}

/// Full End answer, preserved instead of discarded: the
/// five-way variant Horizon picked, the exact erosion value
/// it consumed to pick it, and where that value was sampled.
/// `erosion`/`erosion_position` are `None` in the central
/// circle, where Horizon bypasses erosion — never a
/// fabricated 0.0. The value is captured inside the same
/// single sample Horizon makes (see `CapturingErosion`), so
/// it cannot disagree with the variant the way a caller's
/// resample could with a stateful/cached sampler.
/// `#[must_use]`: reducing this to `bedrock_id()` alone
/// (always 9 on Bedrock) is exactly the discard this type
/// exists to prevent; do it explicitly if that is intended.
#[derive(Clone, Copy, Debug)]
#[must_use = "End diagnostic carries the variant and erosion; \
              call bedrock_id() explicitly to discard them"]
pub struct EndBiomeDiagnostic {
    pub biome: EndBiome,
    pub quart: [i32; 3],
    pub erosion: Option<f32>,
    pub erosion_position: Option<[i32; 3]>,
    /// Samples Horizon actually took: 0 in the centre, 1
    /// outside it (pinned by test). Anything else means the
    /// vendored source changed its sampling contract.
    pub erosion_samples: usize,
}

/// Bit-exact equality, matching the capture contract
/// above: the derived `PartialEq` compared `erosion` as
/// `f32`, so two diagnostics carrying the identical NaN
/// erosion sample (Horizon's Barrens fall-through) compared
/// unequal — a repeatability check on the same seeded
/// sample could never pass — while `0.0` and `-0.0`
/// diagnostics compared equal despite the capture
/// deliberately preserving signed zero. Comparing the
/// erosion bits makes equality mean "same deciding
/// sample", and is reflexive, so `Eq` holds.
impl PartialEq for EndBiomeDiagnostic {
    fn eq(&self, other: &Self) -> bool {
        self.biome == other.biome
            && self.quart == other.quart
            && self.erosion.map(f32::to_bits)
                == other.erosion.map(f32::to_bits)
            && self.erosion_position == other.erosion_position
            && self.erosion_samples == other.erosion_samples
    }
}

impl Eq for EndBiomeDiagnostic {}

/// Hash over exactly the fields `PartialEq` compares, with
/// erosion as its bits: `f32` has no `Hash`, so this cannot
/// be derived, and without it the bit-exact `Eq` above
/// cannot be used where repeatability checks naturally go —
/// a `HashSet`/`HashMap` keyed by diagnostic. Hashing the
/// bits keeps the contract (equal diagnostics, including
/// identical NaN payloads, hash equal) instead of
/// reintroducing a normalized-float view of the sample.
impl std::hash::Hash for EndBiomeDiagnostic {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.biome.hash(state);
        self.quart.hash(state);
        self.erosion.map(f32::to_bits).hash(state);
        self.erosion_position.hash(state);
        self.erosion_samples.hash(state);
    }
}

impl EndBiomeDiagnostic {
    /// Bedrock wire id (9 for every variant today).
    pub fn bedrock_id(self) -> i32 {
        self.biome.bedrock_id()
    }
}

/// Additive sample result that does not discard the End
/// variant at the Bedrock collapse: `bedrock_id` is exactly
/// what [`BedrockBiomeSource::sample_quart`] returns (9 for
/// every End variant), and `end_variant` is `Some` exactly
/// for the End source, carrying which of the five Java
/// variants Horizon picked. Non-End sources report `None`,
/// never a fabricated `Center`. Existing `sample_quart`
/// callers are unchanged; a caller that needs the variant
/// (e.g. per-column instead of centre-column-only) adopts
/// [`BedrockBiomeSource::sample_quart_report`] instead of
/// re-deriving it from id 9, which cannot distinguish them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "sample report carries the End variant; \
              read bedrock_id explicitly to discard it"]
pub struct BiomeSampleReport {
    pub bedrock_id: i32,
    pub end_variant: Option<EndBiome>,
}

/// Whether quart cell `quart` is inside Horizon's central
/// 64-chunk circle, where `EndBiomeSource` bypasses erosion.
/// Same arithmetic Horizon uses; pinned against it by the
/// centre-gate test.
fn end_is_centre_quart(quart: [i32; 3]) -> bool {
    let block = horizon_core::biome::block_from_quart(quart);
    let (cx, cz) = (i64::from(block[0] >> 4), i64::from(block[2] >> 4));
    cx * cx + cz * cz <= 4096
}

/// Erosion sampler wrapper recording the exact
/// (position, value) Horizon consumes, so the diagnostic
/// reports the deciding sample instead of resampling.
/// `DensitySampler: Debug + Send + Sync`, so the recording
/// state cannot be `Cell` (not `Sync`): the first-sample
/// capture is a `Mutex` (first writer wins, as before) and
/// the count is atomic. No `unsafe impl Sync`.
#[derive(Debug)]
struct CapturingErosion<'a> {
    inner: &'a dyn DensitySampler,
    captured: std::sync::Mutex<Option<([i32; 3], f32)>>,
    samples: std::sync::atomic::AtomicUsize,
}

impl DensitySampler for CapturingErosion<'_> {
    fn sample_value(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let value = self.inner.sample_value(context, position)?;
        {
            let mut captured = self.captured.lock().unwrap();
            if captured.is_none() {
                *captured = Some((position, value));
            }
        }
        self.samples
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(value)
    }
}

/// Sampler for the centre-with-no-erosion path: Horizon must
/// never sample it there. If the centre gate ever drifts
/// from Horizon's, sampling this errors and the caller maps
/// it to `MissingErosion` — the previous `ConstantSampler
/// (0.0)` would instead have silently fabricated Midlands.
#[derive(Debug)]
struct NeverErosion {
    // Atomic, not `Cell`: `DensitySampler` requires `Sync`.
    sampled: std::sync::atomic::AtomicBool,
}

impl DensitySampler for NeverErosion {
    fn sample_value(
        &self,
        _: &mut SamplerContext,
        _: [i32; 3],
    ) -> Result<f32, SampleError> {
        self.sampled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Err(SampleError::SurfaceSearchOverflow)
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod erosion_wrapper_tests {
    use super::*;

    #[derive(Debug)]
    struct PositionSampler;

    impl DensitySampler for PositionSampler {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            position: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(position[0] as f32 / 1000.0)
        }
    }

    #[test]
    fn capturing_erosion_keeps_first_sample_and_counts_successes() {
        // The diagnostic must report the sample that decided
        // the variant: if Horizon ever samples twice, the
        // first capture wins (a last-writer capture would
        // report a value/position that decided nothing),
        // while the count still exposes the second sample.
        // Values pass through untouched either way.
        let inner = PositionSampler;
        let capturing = CapturingErosion {
            inner: &inner,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        let mut context = SamplerContext::default();
        assert_eq!(
            capturing.sample_value(&mut context, [250, 64, -8]).unwrap(),
            0.25
        );
        assert_eq!(
            capturing.sample_value(&mut context, [-500, 64, 8]).unwrap(),
            -0.5
        );
        assert_eq!(
            *capturing.captured.lock().unwrap(),
            Some(([250, 64, -8], 0.25))
        );
        assert_eq!(
            capturing.samples.load(std::sync::atomic::Ordering::Relaxed),
            2
        );

        // A failed inner sample propagates as-is and records
        // nothing: no fabricated capture, no counted sample.
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let capturing = CapturingErosion {
            inner: &failing,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        assert!(matches!(
            capturing.sample_value(&mut context, [0, 64, 0]),
            Err(SampleError::SurfaceSearchOverflow)
        ));
        assert_eq!(*capturing.captured.lock().unwrap(), None);
        assert_eq!(
            capturing.samples.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
        // The never-sampler's flag is the centre-drift alarm:
        // unset before, set by the sample that must not happen.
        assert!(failing
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[derive(Debug)]
    struct FlakySampler {
        calls: std::sync::atomic::AtomicUsize,
        fail_on: usize,
    }

    impl DensitySampler for FlakySampler {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            position: [i32; 3],
        ) -> Result<f32, SampleError> {
            let call = self
                .calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if call == self.fail_on {
                Err(SampleError::SurfaceSearchOverflow)
            } else {
                Ok(position[0] as f32 / 1000.0)
            }
        }
    }

    #[test]
    fn capturing_erosion_failure_neither_blocks_nor_erases_capture() {
        // The pin above covers success-then-success and a
        // lone failure on a fresh wrapper, but not a failure
        // interleaved on the SAME wrapper: a capture that
        // latched on the failed attempt (or counted it)
        // would block the first real sample from ever being
        // recorded, and one that cleared state on error
        // would erase the deciding sample after the fact.
        let mut context = SamplerContext::default();

        // Fail first, then succeed: the success is the first
        // capture and the only counted sample.
        let flaky = FlakySampler {
            calls: std::sync::atomic::AtomicUsize::new(0),
            fail_on: 0,
        };
        let capturing = CapturingErosion {
            inner: &flaky,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        assert!(matches!(
            capturing.sample_value(&mut context, [999, 64, 0]),
            Err(SampleError::SurfaceSearchOverflow)
        ));
        assert_eq!(
            capturing.sample_value(&mut context, [250, 64, -8]).unwrap(),
            0.25
        );
        assert_eq!(
            *capturing.captured.lock().unwrap(),
            Some(([250, 64, -8], 0.25))
        );
        assert_eq!(
            capturing.samples.load(std::sync::atomic::Ordering::Relaxed),
            1
        );

        // Succeed first, then fail: the error propagates and
        // the deciding capture/count survive untouched.
        let flaky = FlakySampler {
            calls: std::sync::atomic::AtomicUsize::new(0),
            fail_on: 1,
        };
        let capturing = CapturingErosion {
            inner: &flaky,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        assert_eq!(
            capturing.sample_value(&mut context, [-500, 64, 8]).unwrap(),
            -0.5
        );
        assert!(matches!(
            capturing.sample_value(&mut context, [999, 64, 0]),
            Err(SampleError::SurfaceSearchOverflow)
        ));
        assert_eq!(
            *capturing.captured.lock().unwrap(),
            Some(([-500, 64, 8], -0.5))
        );
        assert_eq!(
            capturing.samples.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }

    #[derive(Debug)]
    struct FixedSampler(f32);

    impl DensitySampler for FixedSampler {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            _: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(self.0)
        }
    }

    #[test]
    fn capturing_erosion_passes_non_finite_values_bit_exact() {
        // The wrapper must report the sample Horizon actually
        // consumed, bit for bit: sanitizing, clamping, or
        // defaulting a non-finite erosion value here would
        // make the diagnostic disagree with the variant
        // Horizon's comparisons picked from that same value
        // (NaN falls through to Barrens, +inf to Highlands,
        // -inf to Islands). Signed zero likewise must not
        // be normalized away in the capture.
        let mut context = SamplerContext::default();
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -0.0,
            f32::MIN_POSITIVE,
        ] {
            let inner = FixedSampler(value);
            let capturing = CapturingErosion {
                inner: &inner,
                captured: std::sync::Mutex::new(None),
                samples: std::sync::atomic::AtomicUsize::new(0),
            };
            let returned = capturing
                .sample_value(&mut context, [123, -64, 456])
                .unwrap();
            assert_eq!(returned.to_bits(), value.to_bits());
            let captured = capturing.captured.lock().unwrap();
            let (position, captured_value) =
                captured.expect("successful sample must capture");
            assert_eq!(position, [123, -64, 456]);
            assert_eq!(captured_value.to_bits(), value.to_bits());
            assert_eq!(
                capturing
                    .samples
                    .load(std::sync::atomic::Ordering::Relaxed),
                1
            );
        }
    }

    #[test]
    fn capturing_erosion_concurrent_samples_capture_exactly_once() {
        // The wrapper exists because `DensitySampler` is
        // `Sync` and generation samples from many threads,
        // yet every pin above is single-threaded: a
        // check-then-set capture outside the lock (or a
        // non-atomic count) would pass them all while two
        // racing samples both "win" or a count increment
        // is lost, so the diagnostic could report a sample
        // that decided nothing or under-report
        // `erosion_samples`. Race distinct positions and
        // pin the invariants that must hold for whichever
        // thread wins: exactly one capture, its value is
        // the value its own position produces (never a
        // torn position/value pair), and every successful
        // sample is counted exactly once.
        const THREADS: i32 = 16;
        let inner = PositionSampler;
        let capturing = CapturingErosion {
            inner: &inner,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        std::thread::scope(|scope| {
            for i in 0..THREADS {
                let capturing = &capturing;
                scope.spawn(move || {
                    let mut context = SamplerContext::default();
                    let x = (i + 1) * 100;
                    assert_eq!(
                        capturing
                            .sample_value(&mut context, [x, 64, -x])
                            .unwrap(),
                        x as f32 / 1000.0
                    );
                });
            }
        });
        let (position, value) = capturing
            .captured
            .lock()
            .unwrap()
            .expect("racing successes must capture exactly one sample");
        assert_eq!(position[1], 64);
        assert_eq!(position[2], -position[0]);
        assert!((100..=THREADS * 100).contains(&position[0]));
        assert_eq!(position[0] % 100, 0);
        assert_eq!(value, position[0] as f32 / 1000.0);
        assert_eq!(
            capturing
                .samples
                .load(std::sync::atomic::Ordering::Relaxed),
            THREADS as usize
        );
    }

    #[test]
    fn diagnostic_equality_is_bit_exact_for_erosion() {
        // Regression: derived `PartialEq` made identical
        // NaN-erosion diagnostics unequal (repeatability
        // checks on a seeded Barrens sample could never
        // pass) and `0.0`/`-0.0` diagnostics equal (erasing
        // the signed zero the capture preserves).
        let diagnostic = |erosion: Option<f32>| EndBiomeDiagnostic {
            biome: EndBiome::Barrens,
            quart: [300, 16, 0],
            erosion,
            erosion_position: Some([1208, 64, 8]),
            erosion_samples: 1,
        };
        assert_eq!(
            diagnostic(Some(f32::NAN)),
            diagnostic(Some(f32::NAN))
        );
        // A different NaN payload is a different sample.
        assert_ne!(
            diagnostic(Some(f32::NAN)),
            diagnostic(Some(f32::from_bits(
                f32::NAN.to_bits() | 1
            )))
        );
        assert_ne!(diagnostic(Some(0.0)), diagnostic(Some(-0.0)));
        assert_eq!(
            diagnostic(Some(f32::INFINITY)),
            diagnostic(Some(f32::INFINITY))
        );
        assert_ne!(diagnostic(None), diagnostic(Some(0.0)));
        // Every non-erosion field still distinguishes
        // diagnostics on its own: pinning only
        // `erosion_samples` would let `PartialEq` drop
        // `biome`, `quart`, or `erosion_position` (merging
        // repeatability results from different variants,
        // cells, or sample sites) unnoticed.
        let mut other = diagnostic(Some(f32::NAN));
        other.erosion_samples = 0;
        assert_ne!(diagnostic(Some(f32::NAN)), other);
        let mut other = diagnostic(Some(f32::NAN));
        other.biome = EndBiome::Center;
        assert_ne!(diagnostic(Some(f32::NAN)), other);
        let mut other = diagnostic(Some(f32::NAN));
        other.quart = [301, 16, 0];
        assert_ne!(diagnostic(Some(f32::NAN)), other);
        let mut other = diagnostic(Some(f32::NAN));
        other.erosion_position = Some([1209, 64, 8]);
        assert_ne!(diagnostic(Some(f32::NAN)), other);
        let mut other = diagnostic(Some(f32::NAN));
        other.erosion_position = None;
        assert_ne!(diagnostic(Some(f32::NAN)), other);

        // `Hash` must agree with the bit-exact `Eq`, or a
        // repeatability set never dedups the seeded NaN
        // diagnostic it exists to compare, while signed
        // zeros stay two distinct deciding samples.
        let mut seen = std::collections::HashSet::new();
        assert!(seen.insert(diagnostic(Some(f32::NAN))));
        assert!(!seen.insert(diagnostic(Some(f32::NAN))));
        assert!(seen.insert(diagnostic(Some(0.0))));
        assert!(seen.insert(diagnostic(Some(-0.0))));
        assert_eq!(seen.len(), 3);
    }
}

/// One biome source at the Bedrock boundary: Horizon decides,
/// this returns Bedrock numeric ids. The inner enum is
/// private (pass23) so the raw-id validation in
/// [`Self::fixed`] / [`Self::checkerboard`] cannot be
/// bypassed by constructing a variant directly.
pub struct BedrockBiomeSource {
    inner: BedrockBiomeSourceInner,
}

enum BedrockBiomeSourceInner {
    Fixed(FixedBiomeSource<i32>),
    Checkerboard {
        source: CheckerboardBiomeSource<i32>,
        /// Kept for `possible_bedrock_ids`; Horizon's
        /// checkerboard list is private.
        biomes: Vec<i32>,
        /// Kept for `checkerboard_scale` (config JSON
        /// route); Horizon's scale is private.
        scale: i32,
    },
    End(EndBiomeSource<EndBiome>),
    /// Overworld multi-noise over the existing local point list
    /// (offsets unverified — see module header). One instance
    /// per generation thread / search role, so the
    /// previous-result tie behaviour matches vanilla's searcher;
    /// call [`BedrockBiomeSource::reset_previous`] between
    /// walks when an instance is reused across them.
    /// Production variant, routed by `sample_quart`
    /// and live as `worldgen::Gen`'s default selection
    /// (module header).
    Overworld { searcher: BiomeSearcher },
    /// Definition-selected multi-noise / preset arm:
    /// Horizon's entries searched by the single-owner
    /// `live48::biome` searcher behind
    /// `biome_params::BiomeSearcher`, fed the production
    /// climate sample + depth worldgen already computes
    /// (`SampleInputs::climate5`/`depth`). Possible
    /// reports are the definition's own entries, not
    /// the overworld table.
    Climate {
        searcher: BiomeSearcher,
        possible_ids: Vec<i32>,
        possible_names: Vec<String>,
    },
    /// Definition-selected registered / mapped arm:
    /// Horizon's resolved source sampled directly
    /// (registered reads quart only; a mapper over a
    /// climate base reads the same production climate
    /// lanes, supplied as constant samplers per query).
    /// Tie state of a climate base under a mapper is
    /// per-query fresh — Horizon exposes no retained
    /// resolver this owned arm can hold without
    /// self-reference; named here, not hidden.
    Resolved {
        resolved: Box<ResolvedBiomeSource>,
        possible_ids: Vec<i32>,
        possible_names: Vec<String>,
    },
}

/// Raw Bedrock id validation (pass23): an id is real iff
/// `commands::BIOME_NAMES` carries it — the full Bedrock
/// table, including the hill/deep variants and nether/End
/// ids the overworld-only `BEDROCK_BIOME_NAMES` omits.
fn validate_bedrock_id(bedrock_id: i32) -> Result<i32, BiomeSourceLaneError> {
    if BIOME_NAMES.iter().any(|(id, _)| *id == bedrock_id) {
        Ok(bedrock_id)
    } else {
        Err(BiomeSourceLaneError::UnknownBedrockBiomeId(bedrock_id))
    }
}

/// Vanilla checkerboard codec scale range. The codec's
/// absent-field default is `2`; that default applies only
/// to a JSON document with no `scale` field, never as a
/// fallback for an out-of-range value.
const CHECKERBOARD_SCALE_RANGE: std::ops::RangeInclusive<i32> = 0..=62;

/// Checkerboard scale validation shared by the direct
/// constructor and every definition entry point: an
/// out-of-range scale is refused naming it (warn, never
/// clamp to the range or default to `2`), because
/// Horizon's runtime scale is unrestricted and its shift
/// distance (`scale + 2`) masks modulo 32, so e.g. scale
/// `63` would silently sample with shift `1`, aliasing
/// scale `-1`/`31` cell sizes instead of erroring.
fn validate_checkerboard_scale(
    scale: i32,
) -> Result<i32, BiomeSourceLaneError> {
    if CHECKERBOARD_SCALE_RANGE.contains(&scale) {
        Ok(scale)
    } else {
        Err(BiomeSourceLaneError::InvalidCheckerboardScale(scale))
    }
}

/// Combined checkerboard config-entry validation: the
/// single gate a config surface must pass before it may
/// select a checkerboard, checking `scale` and `members`
/// together so a config author gets one refusal naming
/// the offending value instead of a source that errors
/// (or silently samples another cell size / biome) at
/// generation time. `members` are raw Bedrock biome ids
/// in board order; a name-based config resolves its
/// spellings to ids first (an unknown name refuses there
/// as [`BiomeSourceLaneError::UnknownJavaBiome`]) — this
/// validator invents no name grammar of its own.
///
/// Check order matches [`BedrockBiomeSource::checkerboard`]
/// (which re-runs this validator, so the two can never
/// drift): scale first, then emptiness, then members in
/// list order. Typed refusals, never a repair:
/// - scale outside the vanilla codec range `0..=62` is
///   [`BiomeSourceLaneError::InvalidCheckerboardScale`]
///   naming it — not clamped, not defaulted to `2`;
/// - an empty member list is
///   [`CheckerboardError::EmptyBiomes`] — no default
///   biome is substituted;
/// - the first unknown member id is
///   [`BiomeSourceLaneError::UnknownBedrockBiomeId`]
///   naming it — the member is not dropped.
/// A single member and repeated members are valid (a
/// degenerate / weighted board, exactly as the direct
/// constructor accepts).
///
/// Production caller: `config`'s checkerboard
/// parse/load passes the resolved members + scale here
/// before storing anything, and the typed refusal
/// propagates to the config author as a config error;
/// only on `Ok` does the same entry reach
/// [`BedrockBiomeSource::checkerboard`] via
/// `Config::checkerboard_source`, which `server::World`
/// routes into chunk generation (module header). This
/// validator alone selects nothing.
pub(crate) fn validate_checkerboard_config_entry(
    members: &[i32],
    scale: i32,
) -> Result<(), BiomeSourceLaneError> {
    validate_checkerboard_scale(scale)?;
    if members.is_empty() {
        return Err(CheckerboardError::EmptyBiomes.into());
    }
    for member in members {
        validate_bedrock_id(*member)?;
    }
    Ok(())
}

#[cfg(all(test, feature = "g1-tests"))]
mod checkerboard_config_entry_tests {
    use super::*;
    use crate::biome_params::{BIOME_DESERT, BIOME_PLAINS};

    /// Valid entries pass whole: both scale boundaries,
    /// the codec default scale, a single member, repeated
    /// members, and nether/End ids (real Bedrock ids, as
    /// raw-id validation accepts them everywhere here).
    #[test]
    fn config_entry_accepts_valid_scale_and_members() {
        for scale in [0, 2, 62] {
            assert!(
                validate_checkerboard_config_entry(
                    &[BIOME_PLAINS, BIOME_DESERT],
                    scale
                )
                .is_ok(),
                "scale {scale}"
            );
        }
        assert!(
            validate_checkerboard_config_entry(&[BIOME_DESERT], 5).is_ok()
        );
        assert!(validate_checkerboard_config_entry(
            &[BIOME_PLAINS, BIOME_PLAINS, BIOME_DESERT],
            0
        )
        .is_ok());
        assert!(validate_checkerboard_config_entry(
            &[BIOME_HELL, BIOME_THE_END],
            2
        )
        .is_ok());
    }

    /// Each defect refuses with its own typed error, and
    /// scale outranks both member defects, so a config
    /// carrying two errors reports the scale first —
    /// the direct constructor's order.
    #[test]
    fn config_entry_refusals_are_typed_and_scale_first() {
        for scale in [-1, 63, i32::MAX, i32::MIN] {
            assert!(
                matches!(
                    validate_checkerboard_config_entry(
                        &[BIOME_PLAINS],
                        scale
                    ),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "scale {scale}"
            );
        }
        // Scale first: over an empty list and over an
        // unknown member alike.
        assert!(matches!(
            validate_checkerboard_config_entry(&[], -1),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(-1))
        ));
        assert!(matches!(
            validate_checkerboard_config_entry(&[9999], 63),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
        // Empty members at any in-range scale: EmptyBiomes,
        // never a substituted default biome.
        for scale in [0, 2, 62] {
            assert!(
                matches!(
                    validate_checkerboard_config_entry(&[], scale),
                    Err(BiomeSourceLaneError::Checkerboard(
                        CheckerboardError::EmptyBiomes
                    ))
                ),
                "scale {scale}"
            );
        }
        // First unknown member in list order is named.
        for (members, named) in [
            (vec![9999, -1], 9999),
            (vec![BIOME_PLAINS, -1, 9999], -1),
        ] {
            assert!(
                matches!(
                    validate_checkerboard_config_entry(&members, 0),
                    Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                        if got == named
                ),
                "members {members:?}"
            );
        }
    }

    /// Full scale sweep on the two routes the other
    /// sweeps do not cover: the config-entry gate
    /// (`validate_checkerboard_config_entry`, which
    /// `config`'s `checkerboard-biomes` parse/load runs
    /// before storing anything, including its empty-list
    /// scale probe) and the one-shot
    /// `biome_params::checkerboard_biome_at_quart`
    /// wrapper. Those pins sample only 0/2/62 inside and
    /// -1/63/extremes outside, so a hole (e.g. rejecting
    /// 31, the first masked-shift alias) or an off-by-one
    /// or clamp in either route would pass them. Every
    /// codec scale 0..=62 is accepted on both routes --
    /// the wrapper sampling exactly as the direct source
    /// at that scale, never clamped/defaulted -- and
    /// every scale in the neighbouring bands refuses
    /// typed, naming itself, scale-first over the empty
    /// list on the config gate.
    #[test]
    fn config_entry_and_wrapper_scale_sweep_is_exact() {
        let ids = vec![BIOME_PLAINS, BIOME_DESERT];
        for scale in 0..=62 {
            assert!(
                validate_checkerboard_config_entry(&ids, scale)
                    .is_ok(),
                "config-entry scale {scale}"
            );
            // The config scale probe: an empty list at an
            // in-range scale reaches the emptiness refusal,
            // proving the probe did not refuse the scale.
            assert!(
                matches!(
                    validate_checkerboard_config_entry(&[], scale),
                    Err(BiomeSourceLaneError::Checkerboard(
                        CheckerboardError::EmptyBiomes
                    ))
                ),
                "config-entry probe scale {scale}"
            );
            let mut direct =
                BedrockBiomeSource::checkerboard(ids.clone(), scale)
                    .unwrap();
            assert_eq!(
                crate::biome_params::checkerboard_biome_at_quart(
                    ids.clone(),
                    scale,
                    [4, 0, -4],
                )
                .unwrap(),
                direct
                    .sample_quart([4, 0, -4], &mut SampleInputs::none())
                    .unwrap(),
                "wrapper scale {scale}"
            );
        }
        for scale in (-64..=-1).chain(63..=128) {
            assert!(
                matches!(
                    validate_checkerboard_config_entry(&ids, scale),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "config-entry scale {scale}"
            );
            // Scale first: the empty-list probe reports the
            // scale, not EmptyBiomes, so `config` can name
            // the offending scale before resolving members.
            assert!(
                matches!(
                    validate_checkerboard_config_entry(&[], scale),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "config-entry probe scale {scale}"
            );
            assert!(
                matches!(
                    crate::biome_params::checkerboard_biome_at_quart(
                        ids.clone(),
                        scale,
                        [0, 0, 0],
                    ),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "wrapper scale {scale}"
            );
        }
    }

    /// The validator and the constructor it guards agree
    /// on every entry shape: `Ok` together, or the same
    /// typed refusal. A config that passes entry
    /// validation can therefore never fail construction
    /// for a scale/member reason, and one that fails
    /// entry could never have constructed either.
    #[test]
    fn config_entry_agrees_with_checkerboard_constructor() {
        let cases: Vec<(Vec<i32>, i32)> = vec![
            (vec![BIOME_PLAINS, BIOME_DESERT], 0),
            (vec![BIOME_DESERT], 62),
            (vec![], 2),
            (vec![BIOME_PLAINS], -1),
            (vec![9999], 63),
            (vec![BIOME_PLAINS, 9999], 2),
        ];
        for (members, scale) in cases {
            let entry =
                validate_checkerboard_config_entry(&members, scale);
            let built =
                BedrockBiomeSource::checkerboard(members.clone(), scale);
            match (entry, built) {
                (Ok(()), Ok(_)) => {}
                (Err(entry_err), Err(built_err)) => assert_eq!(
                    format!("{entry_err:?}"),
                    format!("{built_err:?}"),
                    "members {members:?} scale {scale}"
                ),
                (entry, built) => panic!(
                    concat!(
                        "entry/constructor disagree: {:?} ",
                        "scale {} entry_ok={} built_ok={}"
                    ),
                    members,
                    scale,
                    entry.is_ok(),
                    built.is_ok()
                ),
            }
        }
    }

    /// Encode and resolve agree on checkerboard members:
    /// resolving the encoded document reports exactly
    /// the member ids/names resolving the written
    /// definition reports (canonicalised — the `hell`
    /// alias is `nether_wastes` / `BIOME_HELL` on both
    /// routes, never dropped or substituted), and the
    /// member defects refuse on both routes instead of
    /// one route silently repairing them.
    #[test]
    fn checkerboard_encode_and_resolve_agree_on_members() {
        let cases: Vec<(Vec<&str>, Vec<&str>, Vec<i32>, i32)> = vec![
            (
                vec!["minecraft:plains", "minecraft:desert"],
                vec!["minecraft:plains", "minecraft:desert"],
                vec![BIOME_PLAINS, BIOME_DESERT],
                0,
            ),
            (
                vec!["minecraft:desert"],
                vec!["minecraft:desert"],
                vec![BIOME_DESERT],
                62,
            ),
            (
                vec!["minecraft:hell", "minecraft:plains"],
                vec!["minecraft:nether_wastes", "minecraft:plains"],
                vec![BIOME_HELL, BIOME_PLAINS],
                2,
            ),
        ];
        for (written, canonical, ids, scale) in cases {
            let definition = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(
                    written.iter().map(|n| n.to_string()).collect(),
                ),
                scale,
            };
            let encoded = encode_definition(&definition).unwrap();
            let decoded = decode_definition(&encoded).unwrap();
            assert_eq!(
                decoded,
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(
                        canonical.iter().map(|n| n.to_string()).collect(),
                    ),
                    scale,
                },
                "written {written:?} encoded {encoded}"
            );
            let mut expected_ids = ids.clone();
            expected_ids.sort_unstable();
            let mut expected_names: Vec<String> =
                canonical.iter().map(|n| n.to_string()).collect();
            expected_names.sort();
            for route in [&definition, &decoded] {
                let resolved =
                    resolve_definition(route, &BTreeMap::new(), 42)
                        .unwrap();
                let mut got_ids =
                    possible_bedrock_ids_resolved(&resolved).unwrap();
                got_ids.sort_unstable();
                assert_eq!(got_ids, expected_ids, "written {written:?}");
                let mut got_names =
                    possible_java_names_resolved(&resolved).unwrap();
                got_names.sort();
                assert_eq!(
                    got_names, expected_names,
                    "written {written:?}"
                );
            }
        }
        // Empty members refuse identically on both routes.
        let empty = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![]),
            scale: 2,
        };
        assert!(matches!(
            encode_definition(&empty),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        assert!(matches!(
            resolve_definition(&empty, &BTreeMap::new(), 42),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        // An unknown member is never silently dropped:
        // encode refuses it with the codec's typed
        // unknown-biome field error (its re-decode checks
        // every member against the catalog), while
        // resolve itself carries the written names
        // through (Horizon's checkerboard constructor
        // checks only emptiness) and the possible-ids
        // report then refuses naming the unknown member.
        // Pin both routes exactly: an untyped `is_err`
        // or an `if let Ok` guard would pass even if
        // encode failed for an unrelated reason or
        // resolve started refusing (or silently dropping
        // the member) instead.
        let unknown = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:plains".into(),
                "minecraft:nope".into(),
            ]),
            scale: 2,
        };
        assert!(matches!(
            encode_definition(&unknown),
            Err(BiomeSourceLaneError::Decode(
                DecodeError::Field("unknown biome")
            ))
        ));
        let resolved =
            resolve_definition(&unknown, &BTreeMap::new(), 42)
                .expect("resolve carries written member names");
        assert!(matches!(
            possible_bedrock_ids_resolved(&resolved),
            Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                if got == "minecraft:nope"
        ));
    }

    /// Repeats are board slots, not duplicates: a board
    /// naming one biome under both its alias and its
    /// canonical spelling (`hell` / `nether_wastes`, one
    /// Bedrock id) plus a repeated plains keeps all five
    /// members, in order, through construction, the
    /// canonical-member report, sampling, the
    /// definition encode/decode round-trip, and a
    /// reload of that round-trip (re-encode/re-decode
    /// stable, board rebuilt from the reloaded
    /// canonical members identical). Only the
    /// possible-biome *set* reports dedupe -- and a
    /// board rebuilt from that deduped set would sample
    /// a different row, which is exactly the dedupe
    /// misuse `checkerboard_members` exists to prevent.
    #[test]
    fn checkerboard_repeats_preserved_canonical_members() {
        let members = vec![
            BIOME_HELL,
            BIOME_PLAINS,
            BIOME_HELL,
            BIOME_DESERT,
            BIOME_PLAINS,
        ];
        let mut board =
            BedrockBiomeSource::checkerboard(members.clone(), 0).unwrap();
        assert_eq!(board.checkerboard_members(), Some(&members[..]));
        assert_eq!(
            board.checkerboard_canonical_members().unwrap(),
            Some(vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:nether_wastes".to_owned(),
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
            ])
        );
        // Set reports dedupe (Horizon possible-biomes);
        // the board does not.
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![BIOME_HELL, BIOME_PLAINS, BIOME_DESERT]
        );
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ]
        );
        // Sampling walks all five slots (scale 0, quart
        // steps of 4): cell 2 is the repeated hell and
        // cell 4 the repeated plains -- a deduped
        // 3-member board would answer desert/plains
        // there instead.
        let row: Vec<i32> = (0..5)
            .map(|qx| {
                board
                    .sample_quart([qx * 4, 0, 0], &mut SampleInputs::none())
                    .unwrap()
            })
            .collect();
        assert_eq!(row, members);
        // Non-checkerboard arms have no board to report.
        let fixed = BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap();
        assert_eq!(fixed.checkerboard_members(), None);
        assert_eq!(fixed.checkerboard_canonical_members().unwrap(), None);
        let end = BedrockBiomeSource::end();
        assert_eq!(end.checkerboard_members(), None);
        assert_eq!(end.checkerboard_canonical_members().unwrap(), None);

        // Definition route: alias + canonical spellings
        // canonicalise per slot, repeats included, and
        // survive encode -> decode exactly; only the
        // resolved possible-id set collapses them.
        let written = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:hell".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:nether_wastes".to_owned(),
                "minecraft:desert".to_owned(),
                "plains".to_owned(),
            ]),
            scale: 0,
        };
        let canonical = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:nether_wastes".to_owned(),
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
            ]),
            scale: 0,
        };
        let encoded = encode_definition(&written).unwrap();
        let reloaded = decode_definition(&encoded).unwrap();
        assert_eq!(reloaded, canonical, "encoded {encoded}");
        // Reload is stable, not a one-way flush:
        // re-encoding the reloaded canonical board
        // yields the identical document (no slot
        // deduped, reordered, or re-aliased on the
        // second load), encoding the canonical board
        // directly agrees, and decoding the re-encoded
        // document is still the same five-member board.
        let re_encoded = encode_definition(&reloaded).unwrap();
        assert_eq!(re_encoded, encoded, "reload re-encode drift");
        assert_eq!(
            encode_definition(&canonical).unwrap(),
            encoded,
            "canonical board encodes as the written board"
        );
        assert_eq!(
            decode_definition(&re_encoded).unwrap(),
            canonical
        );
        // Rebuilding a board from the reloaded
        // canonical members keeps every repeat slot:
        // same member ids, same canonical report, and
        // same sampled row as the original board. A
        // reload that collapsed repeats (e.g. via the
        // possible-biome set) would re-weight cells
        // 2 and 4 and fail here.
        let BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(reloaded_names),
            scale: reloaded_scale,
        } = &reloaded
        else {
            panic!("reloaded checkerboard stays direct: {reloaded:?}");
        };
        assert_eq!(*reloaded_scale, 0);
        let reloaded_ids: Vec<i32> = reloaded_names
            .iter()
            .map(|name| bedrock_id_for_name(name).unwrap())
            .collect();
        assert_eq!(reloaded_ids, members);
        let mut rebuilt = BedrockBiomeSource::checkerboard(
            reloaded_ids,
            *reloaded_scale,
        )
        .unwrap();
        assert_eq!(
            rebuilt.checkerboard_members(),
            Some(&members[..])
        );
        assert_eq!(
            rebuilt.checkerboard_canonical_members().unwrap(),
            board.checkerboard_canonical_members().unwrap()
        );
        let rebuilt_row: Vec<i32> = (0..5)
            .map(|qx| {
                rebuilt
                    .sample_quart(
                        [qx * 4, 0, 0],
                        &mut SampleInputs::none(),
                    )
                    .unwrap()
            })
            .collect();
        assert_eq!(rebuilt_row, members);
        let resolved =
            resolve_definition(&written, &BTreeMap::new(), 42).unwrap();
        let mut possible =
            possible_bedrock_ids_resolved(&resolved).unwrap();
        possible.sort_unstable();
        assert_eq!(
            possible,
            vec![BIOME_PLAINS, BIOME_DESERT, BIOME_HELL]
        );
    }

    /// Grammar/restart equivalence: every accepted
    /// `checkerboard-biomes` spelling of one board
    /// (alias vs canonical vs namespaced vs decimal id,
    /// signed/leading-zero scale, stray whitespace)
    /// stores the one canonical properties form, and a
    /// restart -- a fresh `Config` re-parsing the
    /// rendered properties, twice -- rebuilds a board
    /// sampling identically to the direct constructor
    /// and to the JSON-definition grammar's board, with
    /// repeat slots intact. Reordering members or
    /// changing scale is a different board, and a
    /// grammar refusal (bare list, out-of-range scale)
    /// never becomes a valid board across the restart.
    #[test]
    fn checkerboard_grammar_restart_equivalence() {
        use crate::config::Config;
        let members = vec![
            BIOME_HELL,
            BIOME_PLAINS,
            BIOME_HELL,
            BIOME_DESERT,
            BIOME_PLAINS,
        ];
        let canonical =
            "scale=0;nether_wastes,plains,nether_wastes,\
             desert,plains";
        let grid = |board: &mut BedrockBiomeSource| {
            let mut cells = Vec::new();
            for qz in -2..3 {
                for qx in -5..5 {
                    cells.push(
                        board
                            .sample_quart(
                                [qx * 4, 0, qz * 4],
                                &mut SampleInputs::none(),
                            )
                            .unwrap(),
                    );
                }
            }
            cells
        };
        let mut direct =
            BedrockBiomeSource::checkerboard(members.clone(), 0)
                .unwrap();
        let want = grid(&mut direct);
        // The repeat slots are sampled, not deduped away.
        assert_eq!(&want[25..30], &members[..]);

        for spelling in [
            "scale=0;hell,plains,nether_wastes,desert,plains",
            " scale = +00 ; minecraft:hell , 1 , \
             :nether_wastes , 2 , plains ",
        ] {
            let mut cfg = Config::default();
            cfg.apply("checkerboard-biomes", spelling).unwrap();
            assert_eq!(cfg.checkerboard_biomes, canonical, "{spelling}");
            assert_eq!(
                cfg.encoded_checkerboard_biomes().unwrap(),
                canonical,
                "{spelling}"
            );
            assert_eq!(
                cfg.checkerboard_entry().unwrap(),
                Some((members.clone(), 0)),
                "{spelling}"
            );
            let mut board = cfg.checkerboard_source().unwrap().unwrap();
            assert_eq!(
                board.checkerboard_members(),
                Some(&members[..]),
                "{spelling}"
            );
            assert_eq!(grid(&mut board), want, "{spelling}");

            // Restart twice: render -> fresh re-parse must
            // keep the canonical form, entry, and sampling.
            let mut current = cfg;
            for restart in 0..2 {
                let rendered = current.render_properties();
                assert!(
                    rendered.contains(&format!(
                        "\ncheckerboard-biomes={canonical}\n"
                    )),
                    "restart {restart} {spelling}: {rendered}"
                );
                let mut fresh = Config::default();
                let errors = fresh.apply_properties_text(&rendered);
                assert!(errors.is_empty(), "restart {restart}: {errors:?}");
                assert_eq!(fresh.checkerboard_biomes, canonical);
                assert_eq!(
                    fresh.checkerboard_entry().unwrap(),
                    Some((members.clone(), 0))
                );
                let mut board =
                    fresh.checkerboard_source().unwrap().unwrap();
                assert_eq!(grid(&mut board), want, "restart {restart}");
                current = fresh;
            }
        }

        // JSON-definition grammar names the same board:
        // encode -> decode -> rebuild samples identically.
        let definition = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:nether_wastes".to_owned(),
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
            ]),
            scale: 0,
        };
        let decoded =
            decode_definition(&encode_definition(&definition).unwrap())
                .unwrap();
        assert_eq!(decoded, definition);
        let BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(decoded_names),
            scale: decoded_scale,
        } = &decoded
        else {
            panic!("decoded checkerboard stays direct: {decoded:?}");
        };
        let decoded_ids: Vec<i32> = decoded_names
            .iter()
            .map(|name| bedrock_id_for_name(name).unwrap())
            .collect();
        assert_eq!(decoded_ids, members);
        let mut json_board = BedrockBiomeSource::checkerboard(
            decoded_ids,
            *decoded_scale,
        )
        .unwrap();
        assert_eq!(grid(&mut json_board), want);

        // Non-equivalence: member order and scale are the
        // board, so neither change may collapse onto it.
        let mut reordered = Config::default();
        reordered
            .apply(
                "checkerboard-biomes",
                "scale=0;plains,hell,nether_wastes,desert,plains",
            )
            .unwrap();
        assert_ne!(
            reordered.checkerboard_entry().unwrap(),
            Some((members.clone(), 0))
        );
        let mut reordered_board =
            reordered.checkerboard_source().unwrap().unwrap();
        assert_ne!(grid(&mut reordered_board), want);
        let mut rescaled = Config::default();
        rescaled
            .apply(
                "checkerboard-biomes",
                "scale=1;hell,plains,nether_wastes,desert,plains",
            )
            .unwrap();
        assert_eq!(
            rescaled.checkerboard_entry().unwrap(),
            Some((members.clone(), 1))
        );

        // Refused grammar stays refused and leaves the
        // running board untouched (no restart repair).
        let mut cfg = Config::default();
        cfg.apply("checkerboard-biomes", canonical).unwrap();
        for bad in ["hell,plains", "scale=63;hell,plains"] {
            let err = cfg.apply("checkerboard-biomes", bad).unwrap_err();
            assert!(err.contains("checkerboard-biomes"), "{bad}: {err}");
            assert_eq!(cfg.checkerboard_biomes, canonical, "{bad}");
            assert_eq!(
                cfg.checkerboard_entry().unwrap(),
                Some((members.clone(), 0)),
                "{bad}"
            );
        }
    }

    /// Grammar/restart equivalence at the edges the
    /// scale-0 board above does not reach: the codec
    /// boundary scale 62 (single member and decimal-id
    /// spellings), the explicit codec-default scale 2,
    /// and scale 31 (the first masked-shift alias) all
    /// store canonically and rebuild the identical
    /// board across two restarts -- never clamped to
    /// 62/2, aliased, or defaulted. The empty grammar
    /// is the no-board selection and stays no-board
    /// across a restart, including clearing a set
    /// board (the cleared board must not resurrect),
    /// and every refused spelling (empty member list,
    /// trailing comma, `#tag`, unknown member, a
    /// second `;`, wrongly-cased `SCALE=`, negative
    /// and overflowing scales) leaves the running
    /// board untouched through the restart too.
    #[test]
    fn checkerboard_grammar_restart_boundary_and_empty() {
        use crate::config::Config;
        let grid = |board: &mut BedrockBiomeSource| {
            let mut cells = Vec::new();
            for qy in [-64, 0, 320] {
                for qz in [-1024, -4, 0, 4, 1024] {
                    for qx in [-1024, -4, 0, 4, 1024] {
                        cells.push(
                            board
                                .sample_quart(
                                    [qx, qy, qz],
                                    &mut SampleInputs::none(),
                                )
                                .unwrap(),
                        );
                    }
                }
            }
            cells
        };

        let cases: Vec<(&str, &str, Vec<i32>, i32)> = vec![
            (
                "scale=62;desert",
                "scale=62;desert",
                vec![BIOME_DESERT],
                62,
            ),
            (
                "scale=62;2,1",
                "scale=62;desert,plains",
                vec![BIOME_DESERT, BIOME_PLAINS],
                62,
            ),
            (
                " scale = +02 ; minecraft:desert , plains ",
                "scale=2;desert,plains",
                vec![BIOME_DESERT, BIOME_PLAINS],
                2,
            ),
            (
                "scale=31;desert,plains",
                "scale=31;desert,plains",
                vec![BIOME_DESERT, BIOME_PLAINS],
                31,
            ),
        ];
        for (spelling, canonical, members, scale) in cases {
            let mut direct = BedrockBiomeSource::checkerboard(
                members.clone(),
                scale,
            )
            .unwrap();
            let want = grid(&mut direct);
            let mut cfg = Config::default();
            cfg.apply("checkerboard-biomes", spelling).unwrap();
            assert_eq!(cfg.checkerboard_biomes, canonical, "{spelling}");
            assert_eq!(
                cfg.encoded_checkerboard_biomes().unwrap(),
                canonical,
                "{spelling}"
            );
            assert_eq!(
                cfg.checkerboard_entry().unwrap(),
                Some((members.clone(), scale)),
                "{spelling}"
            );
            let mut board = cfg.checkerboard_source().unwrap().unwrap();
            assert_eq!(
                board.checkerboard_members(),
                Some(&members[..]),
                "{spelling}"
            );
            assert_eq!(grid(&mut board), want, "{spelling}");

            let mut current = cfg;
            for restart in 0..2 {
                let rendered = current.render_properties();
                assert!(
                    rendered.contains(&format!(
                        "\ncheckerboard-biomes={canonical}\n"
                    )),
                    "restart {restart} {spelling}: {rendered}"
                );
                let mut fresh = Config::default();
                let errors = fresh.apply_properties_text(&rendered);
                assert!(
                    errors.is_empty(),
                    "restart {restart}: {errors:?}"
                );
                assert_eq!(fresh.checkerboard_biomes, canonical);
                assert_eq!(
                    fresh.checkerboard_entry().unwrap(),
                    Some((members.clone(), scale))
                );
                let mut board =
                    fresh.checkerboard_source().unwrap().unwrap();
                assert_eq!(grid(&mut board), want, "restart {restart}");
                current = fresh;
            }
        }

        // Empty grammar: the default and an explicit
        // clear are the same no-board selection, and a
        // restart keeps it no-board (a cleared board
        // never resurrects from the rendered file).
        let mut cfg = Config::default();
        assert_eq!(cfg.checkerboard_biomes, "");
        assert_eq!(cfg.encoded_checkerboard_biomes().unwrap(), "");
        assert_eq!(cfg.checkerboard_entry().unwrap(), None);
        assert!(cfg.checkerboard_source().unwrap().is_none());
        cfg.apply("checkerboard-biomes", "scale=2;desert,plains")
            .unwrap();
        assert!(cfg.checkerboard_entry().unwrap().is_some());
        cfg.apply("checkerboard-biomes", "   ").unwrap();
        assert_eq!(cfg.checkerboard_biomes, "");
        assert_eq!(cfg.checkerboard_entry().unwrap(), None);
        assert!(cfg.checkerboard_source().unwrap().is_none());
        let rendered = cfg.render_properties();
        assert!(
            rendered.contains("\ncheckerboard-biomes=\n"),
            "{rendered}"
        );
        let mut fresh = Config::default();
        let errors = fresh.apply_properties_text(&rendered);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes, "");
        assert_eq!(fresh.checkerboard_entry().unwrap(), None);
        assert!(fresh.checkerboard_source().unwrap().is_none());
        // Clearing is not sticky-dead: a board set after
        // the clear survives its own restart.
        fresh
            .apply("checkerboard-biomes", "scale=2;desert,plains")
            .unwrap();
        let rendered = fresh.render_properties();
        let mut restarted = Config::default();
        let errors = restarted.apply_properties_text(&rendered);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            restarted.checkerboard_entry().unwrap(),
            Some((vec![BIOME_DESERT, BIOME_PLAINS], 2))
        );

        // Refused grammar stays refused and the running
        // board survives every refusal plus the restart.
        let canonical = "scale=2;desert,plains";
        let members = vec![BIOME_DESERT, BIOME_PLAINS];
        let mut direct =
            BedrockBiomeSource::checkerboard(members.clone(), 2)
                .unwrap();
        let want = grid(&mut direct);
        let mut cfg = Config::default();
        cfg.apply("checkerboard-biomes", canonical).unwrap();
        for bad in [
            "scale=2;",
            "scale=2;desert,",
            "scale=2;#minecraft:plains",
            "scale=2;desert,nope",
            "scale=2;desert;plains",
            "SCALE=2;desert,plains",
            "scale=-1;desert,plains",
        ] {
            let err = cfg.apply("checkerboard-biomes", bad).unwrap_err();
            assert!(err.contains("checkerboard-biomes"), "{bad}: {err}");
            assert_eq!(cfg.checkerboard_biomes, canonical, "{bad}");
            assert_eq!(
                cfg.checkerboard_entry().unwrap(),
                Some((members.clone(), 2)),
                "{bad}"
            );
        }
        // An overflowing scale names the typed range
        // refusal, never a clamp or the codec default.
        let err = cfg
            .apply(
                "checkerboard-biomes",
                "scale=99999999999999999999;desert,plains",
            )
            .unwrap_err();
        assert!(
            err.contains("InvalidCheckerboardScale"),
            "{err}"
        );
        assert_eq!(cfg.checkerboard_biomes, canonical);
        let rendered = cfg.render_properties();
        let mut fresh = Config::default();
        let errors = fresh.apply_properties_text(&rendered);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes, canonical);
        assert_eq!(
            fresh.checkerboard_entry().unwrap(),
            Some((members.clone(), 2))
        );
        let mut board = fresh.checkerboard_source().unwrap().unwrap();
        assert_eq!(grid(&mut board), want);
    }
}

// Production honesty-flag pin: the two unconditional
// flags must stay `false` in every build, not only under
// `cfg(test)`, until the proof named on each constant
// lands in the same change that flips it. The overworld
// arm's flag is `true` (live in `worldgen::Gen`),
// pinned compile-time in the `cfg(test)` module below.
const _: () = {
    assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
};

#[cfg(all(test, feature = "g1-tests"))]
mod overworld_arm_live_tests {
    use super::*;

    // Compile-time pin, not only a runtime test: the
    // overworld arm is live in `worldgen::Gen` (flag
    // `true`); the offsets/End-erosion flags stay
    // `false` until their proof lands.
    const _: () = {
        assert!(BedrockBiomeSource::OVERWORLD_ARM_IS_LIVE);
        assert!(BedrockBiomeSource::overworld_arm_is_live());
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    };

    /// The overworld arm is `worldgen::Gen`'s default
    /// surface/cave selection (module header): its
    /// live flag is `true`, pinned here. The re-exported
    /// offsets flag (`VANILLA_OFFSETS_TRANSCRIBED`,
    /// re-exported via `biome_params`) is retained
    /// `pub` alongside it and likewise stays `false`:
    /// do not demote or delete it while external refs
    /// exist.
    #[test]
    fn overworld_arm_is_live_is_true() {
        assert!(BedrockBiomeSource::OVERWORLD_ARM_IS_LIVE);
        assert!(BedrockBiomeSource::overworld_arm_is_live());
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    /// Source pin: the overworld arm is routed in this
    /// module's entry in production -- variant,
    /// constructor, live flag/query, climate-sample
    /// methods, and searcher imports carry no
    /// `#[cfg(test)]` gate, and `sample_quart`'s
    /// fallthrough routes to `try_sample_climate`
    /// unconditionally (no `cfg(not(test))`
    /// `unreachable!` twin). The flag reads `true`:
    /// `worldgen::Gen` routes its default selection
    /// through this arm with no direct-searcher
    /// duplicate. Needles are `concat!`-split so this
    /// test's own literals never match themselves.
    #[test]
    fn overworld_arm_routed_in_module_entry_and_live() {
        const SOURCE: &str = include_str!("biome_source.rs");
        for (label, needle) in [
            (
                "searcher imports",
                concat!(
                    "use crate::biome_params::{climate_target, ",
                    "is_cave_biome, BiomeSearcher};"
                ),
            ),
            (
                "Overworld variant",
                concat!("    Overworld { searcher: ", "BiomeSearcher },"),
            ),
            (
                "OVERWORLD_ARM_IS_LIVE",
                concat!(
                    "    pub(crate) const OVERWORLD_ARM_IS_LIVE: ",
                    "bool = true;"
                ),
            ),
            (
                "overworld constructor",
                concat!("    pub(crate) fn over", "world() -> Self {"),
            ),
            (
                "try_sample_climate",
                concat!("    pub(crate) fn try_sample_", "climate("),
            ),
            (
                "try_sample_cave_climate",
                concat!(
                    "    pub(crate) fn try_sample_cave_",
                    "climate("
                ),
            ),
        ] {
            assert_eq!(
                SOURCE.matches(needle).count(),
                1,
                "{label} must be exactly one production \
                 declaration"
            );
            assert!(
                !SOURCE.contains(&format!("#[cfg(test)]\n{needle}")),
                "{label} must not be cfg(test)-gated"
            );
        }
        // The quart entry routes the arm unconditionally:
        // exactly one quart-path try_sample_climate call,
        // and no cfg(not(test)) fallthrough twin in the
        // main impl.
        assert_eq!(
            SOURCE
                .matches(concat!(
                    "self.try_sample_climate(climate5, inputs.",
                    "depth)"
                ))
                .count(),
            1,
            "one quart-path try_sample_climate call"
        );
        let impl_start = SOURCE
            .find(concat!(
                "\nimpl BedrockBiomeSource {\n    /// Fixed source"
            ))
            .expect("main BedrockBiomeSource impl");
        let impl_section = &SOURCE[impl_start
            ..SOURCE[impl_start..]
                .find("fn dedup_first_occurrence")
                .map(|offset| impl_start + offset)
                .expect("dedup_first_occurrence")];
        assert!(
            !impl_section.contains(concat!("cfg(not(", "test))")),
            "no cfg(not(test)) twin in impl: sample_quart \
             routes the overworld arm in production"
        );
        assert!(
            !impl_section.contains(concat!("\n    #[allow(", "dead_code)]")),
            "no dead_code disguise for the uncalled arm"
        );
        assert!(BedrockBiomeSource::OVERWORLD_ARM_IS_LIVE);
    }
}

impl BedrockBiomeSource {
    /// Fixed source for a raw Bedrock id, validated against
    /// `commands::BIOME_NAMES` (pass23): an unknown id is
    /// [`BiomeSourceLaneError::UnknownBedrockBiomeId`],
    /// never sampled onto the wire.
    pub fn fixed(bedrock_id: i32) -> Result<Self, BiomeSourceLaneError> {
        Ok(BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Fixed(FixedBiomeSource {
                biome: validate_bedrock_id(bedrock_id)?,
            }),
        })
    }

    /// Fixed biome for a whole set of quart cells (e.g. a
    /// flat/void chunk's 256 columns), all-or-nothing: the
    /// id is validated once, before any cell is sampled,
    /// and a failure propagates as
    /// [`BiomeSourceLaneError::UnknownBedrockBiomeId`]
    /// naming the id. No cell is ever filled with a
    /// substitute biome — in particular plains is returned
    /// only when plains is the id actually requested.
    /// Callers must propagate (or explicitly handle) the
    /// error; mapping it to a default biome with
    /// `unwrap_or(..)` would silently rewrite the world
    /// type's biome, which is the defect this entry point
    /// exists to remove from the per-column call site.
    /// An empty `quarts` still validates the id, so a bad
    /// configured biome cannot hide behind zero columns.
    pub fn fixed_biomes_at_quarts(
        bedrock_id: i32,
        quarts: &[[i32; 3]],
    ) -> Result<Vec<i32>, BiomeSourceLaneError> {
        let mut source = Self::fixed(bedrock_id)?;
        quarts
            .iter()
            .map(|quart| source.sample_quart(*quart, &mut SampleInputs::none()))
            .collect()
    }

    /// Flat-world biome from a config value: the fallible
    /// constructor a flat-biome config surface must route
    /// through, so a bad configured biome is refused where
    /// it is read instead of silently becoming plains at
    /// sample time (the per-column `unwrap_or(BIOME_PLAINS)`
    /// this lane exists to remove; see
    /// [`Self::fixed_biomes_at_quarts`]). Accepted forms,
    /// after trimming surrounding whitespace (config values
    /// routinely carry it):
    /// - a biome name in any spelling
    ///   [`bedrock_id_for_name`] accepts — bare `desert`,
    ///   empty-namespace `:desert`, namespaced
    ///   `minecraft:desert`, the two Bedrock aliases
    ///   (`hell`, `soulsand_valley`), and their canonical
    ///   Java names (`nether_wastes`, `soul_sand_valley`)
    ///   — alias and canonical spellings are one biome
    ///   here and on the resolved path, never one
    ///   accepted while the other is refused;
    /// - a whole-string decimal Bedrock id (`2`), validated
    ///   exactly as [`Self::fixed`] validates a raw id.
    /// Everything else is an error naming the (trimmed)
    /// value, never a substitute biome: empty/whitespace-
    /// only and unknown or foreign-namespace names are
    /// [`BiomeSourceLaneError::UnknownJavaBiome`], an
    /// unknown numeric id is
    /// [`BiomeSourceLaneError::UnknownBedrockBiomeId`].
    /// In particular an absent/empty value does NOT default
    /// to plains here — defaulting is the config surface's
    /// explicit choice to make before calling, not a
    /// fallback hidden in validation. Names are matched
    /// case-sensitively, as at every other name entry point
    /// in this lane (`Plains` is refused, not normalised).
    /// Every Bedrock name in `commands::BIOME_NAMES` and
    /// both Bedrock aliases resolve here to exactly the id
    /// the resolved-definition path
    /// (`bedrock_id_for_resolved_name`) answers for the
    /// same spelling — pinned exhaustively by test. The
    /// one deliberate difference from that path: the four
    /// Java-only End names (`end_highlands`,
    /// `end_midlands`, `small_end_islands`,
    /// `end_barrens`) are refused here, not collapsed to
    /// `the_end` (9) — that collapse belongs to resolved
    /// definitions only, never to direct fixed/config
    /// construction (see [`bedrock_id_for_name`]); a flat
    /// config naming the End writes `the_end` or `9`.
    /// Production caller pin (2026-12-16, grep
    /// config/server/worldgen; source-pinned by
    /// `flat_from_config_config_entry_pinned_server_routed`):
    /// the config entry IS wired -- `config::canonical_flat_biome`
    /// routes every `flat-biome` parse/apply/clamp value
    /// through this constructor (canonical bare-name
    /// storage, invalid = config error, never plains),
    /// `Config::flat_biome_source`/`flat_biome_id` re-run
    /// it for direct field writes, and checkerboard
    /// members resolve through it too. The chunk fill IS
    /// wired: `server::World` snapshots
    /// `config.flat_biome_id()` and installs it per chunk
    /// (module header), `worldgen::Gen::generate`'s
    /// flat/void branch passes the installed value to
    /// `generate_flat_or_void_with_flat_biome`, the
    /// legacy plains wrapper is deleted, and `flat-biome`
    /// is out of `config::PARSE_ONLY_KEYS` -- a
    /// non-default value changes generated flat chunks.
    /// Live at config validation AND in chunk output.
    pub fn flat_from_config(
        value: &str,
    ) -> Result<Self, BiomeSourceLaneError> {
        let value = value.trim();
        // Horizon JSON definition form: `flat-biome=
        // {"type":"minecraft:fixed","biome":...}` routes
        // through the definition path (decode + resolve
        // + encode + sampler cross-check); only the
        // fixed arm is a flat biome, every other arm is
        // UnsupportedDefinitionArm naming it.
        if value.starts_with('{') {
            return definition_from_config_json(value, 0)
                .and_then(|(definition, source)| {
                    if matches!(
                        definition,
                        BiomeSourceDefinition::Fixed(_)
                    ) {
                        Ok(source)
                    } else {
                        Err(BiomeSourceLaneError::
                            UnsupportedDefinitionArm(
                                definition_arm_name(&definition)
                                    .to_owned(),
                            ))
                    }
                });
        }
        // No fallback between the two accepted forms: a
        // numeric-shaped value (optional sign, then only
        // ASCII digits) is decided by the id path alone.
        // Previously a parse failure -- an id outside
        // `i32`, e.g. `2147483648` -- fell through to the
        // name lookup, so its refusal depended on no
        // numeric name existing in the biome tables; a
        // future numeric table row would have silently
        // resolved an out-of-range id to that biome
        // instead of refusing it. Overflow now refuses
        // here, naming the trimmed value, and never
        // wraps, clamps, or substitutes plains.
        let digits = value
            .strip_prefix('+')
            .or_else(|| value.strip_prefix('-'))
            .unwrap_or(value);
        if !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
        {
            return match value.parse::<i32>() {
                Ok(bedrock_id) => Self::fixed(bedrock_id),
                Err(_) => Err(
                    BiomeSourceLaneError::UnknownJavaBiome(
                        value.to_owned(),
                    ),
                ),
            };
        }
        // Non-decimal numeric spellings are decided here
        // too, never by falling through to the name
        // lookup: hex/binary/octal (`0x2`, `0b10`, `0o2`,
        // including the i32-boundary spellings
        // `0x7fffffff` / `0x80000000`), float/scientific
        // (`2.0`, `.5`, `2e0`), digit-grouped (`1_0`),
        // namespaced digits (`minecraft:2`, `:2`),
        // non-ASCII digits, and `inf`/`nan` are not a
        // whole-string decimal id and not a biome name.
        // Refusing them in this branch (same error, same
        // trimmed echo as the name lookup returns today)
        // makes the refusal structural: a future numeric
        // row in a biome table cannot silently resolve
        // one instead. A digit-led token is numeric-shaped
        // by construction here -- every accepted name
        // starts with a letter after the optional
        // namespace -- so no accepted spelling is caught.
        // Strip any namespace segments (`minecraft:`,
        // `:`, foreign or doubled) so namespaced digits
        // are seen as the numeric token they carry.
        let mut numeric_body = value;
        while let Some((namespace, rest)) =
            numeric_body.split_once(':')
        {
            if namespace
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            {
                numeric_body = rest;
            } else {
                break;
            }
        }
        let numeric_body = numeric_body
            .strip_prefix('+')
            .or_else(|| numeric_body.strip_prefix('-'))
            .unwrap_or(numeric_body);
        let mut numeric_chars = numeric_body.chars();
        let numeric_shaped = match numeric_chars.next() {
            Some(first)
                if first.is_ascii_digit() || first.is_numeric() =>
            {
                numeric_body.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || c.is_numeric()
                        || c.is_whitespace()
                        || matches!(c, '.' | '_' | '+' | '-' | ':')
                })
            }
            Some('.') => numeric_chars
                .next()
                .is_some_and(|c| c.is_ascii_digit()),
            _ => {
                numeric_body.eq_ignore_ascii_case("inf")
                    || numeric_body.eq_ignore_ascii_case("infinity")
                    || numeric_body.eq_ignore_ascii_case("nan")
            }
        };
        if numeric_shaped {
            // flat_non_decimal_numeric_refused_before_name_lookup
            return Err(BiomeSourceLaneError::UnknownJavaBiome(
                value.to_owned(),
            ));
        }
        Self::fixed(bedrock_id_for_name(value)?)
    }

    /// Vanilla checkerboard. `scale` must be in the vanilla
    /// codec range `0..=62`, validated first at entry: an
    /// out-of-range scale is
    /// [`BiomeSourceLaneError::InvalidCheckerboardScale`]
    /// naming it, even though Horizon's runtime scale is
    /// unrestricted (its shift distance masks modulo 32, so
    /// scale 63 / -1 / `i32::MAX` would silently sample as
    /// some other cell size instead of erroring). Every id
    /// is then validated as in [`Self::fixed`] (the first
    /// unknown id errors, naming it), and an empty list is
    /// [`CheckerboardError::EmptyBiomes`] at construction —
    /// Horizon defers that failure to sampling, but a source
    /// that can never answer is a config error, so this lane
    /// refuses it where it is made instead of handing the
    /// caller a source whose every sample errors.
    pub fn checkerboard(
        bedrock_ids: Vec<i32>,
        scale: i32,
    ) -> Result<Self, BiomeSourceLaneError> {
        // Scale + members through the shared config-entry
        // validator, so direct construction and the config
        // surface refuse identically.
        validate_checkerboard_config_entry(&bedrock_ids, scale)?;
        // Non-empty above, so Horizon's own construction
        // cannot fail; propagate rather than expect anyway.
        let source = CheckerboardBiomeSource::new(bedrock_ids.clone(), scale)?;
        Ok(BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Checkerboard {
                source,
                biomes: bedrock_ids,
                scale,
            },
        })
    }

    /// The checkerboard board itself: member Bedrock ids
    /// in board order, repeats preserved, or `None` for
    /// every non-checkerboard arm. This is the list
    /// sampling indexes (`cell % len`), so a repeated
    /// member is a weighted slot, not a duplicate to
    /// drop: `[hell, plains, hell]` samples differently
    /// from `[hell, plains]`. Never reconstruct a board
    /// from [`Self::possible_bedrock_ids`] /
    /// [`Self::possible_java_names`] -- those are
    /// Horizon possible-biome *set* reports and dedupe
    /// repeats by design; rebuilding from them silently
    /// re-weights the board. Canonical-name twin:
    /// [`Self::checkerboard_canonical_members`].
    pub fn checkerboard_members(&self) -> Option<&[i32]> {
        match &self.inner {
            BedrockBiomeSourceInner::Checkerboard { biomes, .. } => {
                Some(biomes)
            }
            _ => None,
        }
    }

    /// Checkerboard scale, or `None` for every
    /// non-checkerboard arm. Twin of
    /// [`Self::checkerboard_members`] for the config
    /// JSON route, which must recover the exact scale
    /// a definition carried.
    pub fn checkerboard_scale(&self) -> Option<i32> {
        match &self.inner {
            BedrockBiomeSourceInner::Checkerboard {
                scale, ..
            } => Some(*scale),
            _ => None,
        }
    }

    /// [`Self::checkerboard_members`] as canonical
    /// namespaced Java names, same order, repeats
    /// preserved: alias and canonical spellings of one
    /// biome (`hell` / `nether_wastes`, both id
    /// `BIOME_HELL`) each keep their own slot, both
    /// reported as `minecraft:nether_wastes`, never
    /// collapsed into one member. `Ok(None)` for every
    /// non-checkerboard arm; a stored id with no Java
    /// name is [`BiomeSourceLaneError::UnknownBedrockBiomeId`]
    /// naming the first such id, as in
    /// [`Self::try_possible_java_names`] (unreachable
    /// for constructible sources, whose ids are
    /// validated at construction).
    pub fn checkerboard_canonical_members(
        &self,
    ) -> Result<Option<Vec<String>>, BiomeSourceLaneError> {
        match self.checkerboard_members() {
            None => Ok(None),
            Some(members) => members
                .iter()
                .map(|id| {
                    java_name_for_id(*id).ok_or(
                        BiomeSourceLaneError::UnknownBedrockBiomeId(*id),
                    )
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Some),
        }
    }

    /// The vanilla End source, five-way Java split intact.
    pub fn end() -> Self {
        BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::End(EndBiomeSource {
                center: EndBiome::Center,
                highlands: EndBiome::Highlands,
                midlands: EndBiome::Midlands,
                islands: EndBiome::Islands,
                barrens: EndBiome::Barrens,
            }),
        }
    }

    /// Whether this type's overworld arm is live in
    /// production. It is: `true`, pinned by test
    /// (`overworld_arm_is_live_is_true`).
    /// `worldgen::Gen`'s default surface/cave selection
    /// routes through it (module header).
    /// See [`Self::overworld`].
    pub(crate) const OVERWORLD_ARM_IS_LIVE: bool = true;

    /// [`Self::OVERWORLD_ARM_IS_LIVE`] as a query, for
    /// in-crate audits/tests that ask `is_live` rather than
    /// reading the constant. `true`: the arm has a
    /// real production caller with an output effect
    /// (`worldgen::Gen` default selection).
    pub(crate) const fn overworld_arm_is_live() -> bool {
        Self::OVERWORLD_ARM_IS_LIVE
    }

    /// Overworld multi-noise source over
    /// `biome_params::BiomeSearcher` (behind it,
    /// `live48::biome` is the overworld authority).
    /// Live ([`Self::OVERWORLD_ARM_IS_LIVE`] is
    /// `true`): `worldgen::Gen` constructs one per
    /// search role for its default surface/cave
    /// selection, with no direct-searcher duplicate.
    /// One instance per generation thread / search
    /// role; call [`Self::reset_previous`] between
    /// walks.
    ///
    /// [`VANILLA_OFFSETS_TRANSCRIBED`] stays `false`:
    /// offsets are unverified against vanilla.
    pub(crate) fn overworld() -> Self {
        BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Overworld {
                searcher: BiomeSearcher::overworld(),
            },
        }
    }

    /// Bedrock biome id at quart cell `quart` (block >> 2).
    pub fn sample_quart(
        &mut self,
        quart: [i32; 3],
        inputs: &mut SampleInputs<'_>,
    ) -> Result<i32, BiomeSourceLaneError> {
        // Sequential dispatch, not one match: the End and
        // overworld arms call `&mut self` methods, which a
        // live `&mut self.inner` match borrow would forbid.
        if let BedrockBiomeSourceInner::Fixed(source) = &mut self.inner {
            return Ok(*source.noise_biome(quart));
        }
        if let BedrockBiomeSourceInner::Checkerboard { source, .. } = &mut self.inner {
            return Ok(*source.noise_biome(quart)?);
        }
        if matches!(self.inner, BedrockBiomeSourceInner::End(_)) {
            return Ok(self.end_biome_quart(quart, inputs)?.bedrock_id());
        }
        if matches!(self.inner, BedrockBiomeSourceInner::Resolved { .. }) {
            return self.sample_resolved(quart, inputs);
        }
        // Only the overworld / climate arms can reach
        // here; fixed/checkerboard/End/resolved all
        // returned above.
        // Routed in production (module header); the arm
        // is live as Gen's default selection.
        let result = {
            let climate5 = inputs
                .climate5
                .ok_or(BiomeSourceLaneError::MissingClimate)?;
            // Fallible form, not `sample_climate`: this is a
            // `Result` API, so an unusable climate/depth sample
            // is `MissingClimate` here (and through
            // `sample_quart_report`), never the panic the
            // infallible `sample_climate` reserves for callers
            // that already know the kind and sample are usable.
            self.try_sample_climate(climate5, inputs.depth)
        };
        result
    }

    /// [`Self::sample_quart`] plus the End variant it would
    /// otherwise discard (see [`BiomeSampleReport`]): same
    /// sampling, same errors, same Bedrock id; the End arm
    /// additionally reports the five-way variant, every
    /// other arm reports `end_variant: None`. Additive —
    /// no existing caller changes.
    pub fn sample_quart_report(
        &mut self,
        quart: [i32; 3],
        inputs: &mut SampleInputs<'_>,
    ) -> Result<BiomeSampleReport, BiomeSourceLaneError> {
        if matches!(self.inner, BedrockBiomeSourceInner::End(_)) {
            let biome = self.end_biome_quart(quart, inputs)?;
            return Ok(BiomeSampleReport {
                bedrock_id: biome.bedrock_id(),
                end_variant: Some(biome),
            });
        }
        Ok(BiomeSampleReport {
            bedrock_id: self.sample_quart(quart, inputs)?,
            end_variant: None,
        })
    }

    /// The five-way End answer before the Bedrock collapse to
    /// id 9. Errors `MissingErosion` outside the central circle
    /// when no erosion sampler was supplied; inside it Horizon
    /// never samples erosion, so no sampler is needed there.
    /// Prefer [`Self::end_biome_diagnostic_quart`] when the
    /// erosion value/position matter — this form drops them.
    pub fn end_biome_quart(
        &mut self,
        quart: [i32; 3],
        inputs: &mut SampleInputs<'_>,
    ) -> Result<EndBiome, BiomeSourceLaneError> {
        Ok(self.end_biome_diagnostic_quart(quart, inputs)?.biome)
    }

    /// End answer with nothing discarded: variant, exact
    /// erosion value/position Horizon consumed, and sample
    /// count (see [`EndBiomeDiagnostic`]). Outside the centre
    /// a missing sampler is `MissingErosion`, never a default
    /// value; inside it erosion is not sampled even when a
    /// sampler is supplied, and the diagnostic says so
    /// (`erosion: None`, `erosion_samples: 0`).
    pub fn end_biome_diagnostic_quart(
        &mut self,
        quart: [i32; 3],
        inputs: &mut SampleInputs<'_>,
    ) -> Result<EndBiomeDiagnostic, BiomeSourceLaneError> {
        let BedrockBiomeSourceInner::End(source) = &mut self.inner else {
            // Not an End source: no End answer exists, and none
            // is fabricated.
            return Err(BiomeSourceLaneError::NotEndSource);
        };
        match inputs.erosion.as_mut() {
            Some((erosion, context)) => {
                let capturing = CapturingErosion {
                    inner: *erosion,
                    captured: std::sync::Mutex::new(None),
                    samples: std::sync::atomic::AtomicUsize::new(0),
                };
                let biome = *source.noise_biome(quart, &capturing, context)?;
                let captured = *capturing.captured.lock().unwrap();
                Ok(EndBiomeDiagnostic {
                    biome,
                    quart,
                    erosion: captured.map(|(_, value)| value),
                    erosion_position: captured.map(|(position, _)| position),
                    erosion_samples: capturing
                        .samples
                        .load(std::sync::atomic::Ordering::Relaxed),
                })
            }
            None if end_is_centre_quart(quart) => {
                // Horizon bypasses erosion in the centre; the
                // never-sampler turns any gate drift into
                // MissingErosion instead of a fabricated biome.
                let never = NeverErosion {
                    sampled: std::sync::atomic::AtomicBool::new(false),
                };
                let mut context = SamplerContext::default();
                let result = source.noise_biome(quart, &never, &mut context);
                if never
                    .sampled
                    .load(std::sync::atomic::Ordering::Relaxed)
                {
                    return Err(BiomeSourceLaneError::MissingErosion);
                }
                Ok(EndBiomeDiagnostic {
                    biome: *result?,
                    quart,
                    erosion: None,
                    erosion_position: None,
                    erosion_samples: 0,
                })
            }
            None => Err(BiomeSourceLaneError::MissingErosion),
        }
    }

    /// Overworld arm only: climate sample + depth -> Bedrock id.
    /// Panics on a non-overworld source (programmer error, like
    /// `BiomeSearcher::find` on an empty list); use
    /// [`Self::try_sample_climate`] or [`Self::sample_quart`]
    /// when the kind is not known.
    pub(crate) fn sample_climate(&mut self, climate5: [f64; 5], depth: f64) -> i32 {
        Self::expect_climate(self.try_sample_climate(climate5, depth))
    }

    /// The one infallible-over-fallible climate mapping,
    /// shared by [`Self::sample_climate`] and
    /// [`Self::sample_cave_climate`] so their panic
    /// contract (wrong arm vs unusable sample) cannot
    /// drift apart; each delegates to its fallible twin
    /// and unwraps through here.
    #[track_caller]
    fn expect_climate<T>(result: Result<T, BiomeSourceLaneError>) -> T {
        match result {
            Ok(value) => value,
            Err(BiomeSourceLaneError::NotOverworldSource) => {
                panic!("sample_climate on a non-overworld biome source")
            }
            Err(_) => {
                panic!("sample_climate with an unusable climate/depth sample")
            }
        }
    }

    /// Fallible [`Self::sample_climate`] (pass21): a
    /// non-overworld source is
    /// [`BiomeSourceLaneError::NotOverworldSource`], never a
    /// panic and never a fabricated id — the same contract
    /// the End arm already had via `NotEndSource`. An
    /// unusable climate/depth sample (any lane non-finite
    /// after the f32 narrowing vanilla applies, or
    /// quantizing past the searcher's ±500_000_000 fitness
    /// bound, ±50_000.0 unquantized) is
    /// [`BiomeSourceLaneError::MissingClimate`]: there is no
    /// usable climate to sample, exactly as when
    /// `climate5` is absent. Previously such a sample
    /// reached `BiomeSearcher::find_climate`'s assert and
    /// panicked through this `Result` API (and through
    /// [`Self::sample_quart`] / [`Self::sample_quart_report`]
    /// / [`Self::try_sample_cave_climate`]), crashing the
    /// caller instead of letting it handle a corrupt
    /// sample the way it handles a missing one. The check
    /// mirrors `biome_params`'
    /// `assert_climate_query_within_fitness_bound` lane for
    /// lane (f32 narrowing, Horizon's `quantize` =
    /// `(v * 10_000.0) as i64`, same bound), so no query
    /// the searcher accepts is refused and none it panics
    /// on slips through; it runs before the search, so a
    /// refused sample leaves the previous-result tie state
    /// untouched and the source usable for the next query.
    pub(crate) fn try_sample_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Result<i32, BiomeSourceLaneError> {
        let searcher = match &mut self.inner {
            BedrockBiomeSourceInner::Overworld { searcher } => searcher,
            BedrockBiomeSourceInner::Climate { searcher, .. } => searcher,
            _ => return Err(BiomeSourceLaneError::NotOverworldSource),
        };
        let target = climate_target(climate5, depth);
        if !climate_lanes_usable(target.map(|lane| lane as f32)) {
            return Err(BiomeSourceLaneError::MissingClimate);
        }
        Ok(searcher.find_climate(target))
    }

    /// Cave competition: the winning biome only if it is a cave
    /// biome (lush/dripstone/deep dark), else `None`. This is
    /// the exact filter `worldgen::Gen::cave_biome_at` applies
    /// today, moved behind the wrapper. Panics on a
    /// non-overworld source, like [`Self::sample_climate`];
    /// see [`Self::try_sample_cave_climate`].
    pub(crate) fn sample_cave_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Option<i32> {
        // Delegate to the fallible twin (the one cave
        // filter) rather than re-filtering here, so the
        // infallible and fallible cave answers cannot
        // drift; panics map as in `sample_climate`.
        Self::expect_climate(self.try_sample_cave_climate(climate5, depth))
    }

    /// Fallible [`Self::sample_cave_climate`] (pass21):
    /// `Ok(None)` means the overworld winner is not a cave
    /// biome; a non-overworld source is
    /// [`BiomeSourceLaneError::NotOverworldSource`], so the
    /// two "no cave biome" answers stay distinguishable.
    pub(crate) fn try_sample_cave_climate(
        &mut self,
        climate5: [f64; 5],
        depth: f64,
    ) -> Result<Option<i32>, BiomeSourceLaneError> {
        let biome = self.try_sample_climate(climate5, depth)?;
        Ok(if is_cave_biome(biome) {
            Some(biome)
        } else {
            None
        })
    }

    /// Registered / mapped arm sample: Horizon's
    /// resolved source over the production climate
    /// lanes. A climate base under a mapper requires
    /// `inputs.climate5` (missing = `MissingClimate`,
    /// never a fabricated centre sample) and a usable
    /// one: a corrupt lane/depth (non-finite after the
    /// f32 narrowing, or quantizing past the fitness
    /// bound) is `MissingClimate` too, exactly as on
    /// the overworld/climate arms — previously it was
    /// handed to Horizon as constant samplers, where
    /// NaN quantizes to 0 and an out-of-bound lane
    /// saturates, silently answering for a centre-ish
    /// sample the caller never supplied. Registered
    /// and stateless bases never read climate, so none
    /// is demanded of them and a uniformly supplied
    /// corrupt sample is ignored there, as on the
    /// fixed/checkerboard arms. Erosion lane is the
    /// climate sample's own erosion value.
    fn sample_resolved(
        &mut self,
        quart: [i32; 3],
        inputs: &mut SampleInputs<'_>,
    ) -> Result<i32, BiomeSourceLaneError> {
        let BedrockBiomeSourceInner::Resolved { resolved, .. } =
            &self.inner
        else {
            return Err(BiomeSourceLaneError::NotOverworldSource);
        };
        let lanes: [f32; 6] = match inputs.climate5 {
            // Axis order is `climate_target`'s alone (the
            // single owner the overworld arm uses), not a
            // hand-ordered copy that could drift from it.
            Some(c) => climate_target(c, inputs.depth)
                .map(|lane| lane as f32),
            None if resolved.uses_climate_volume() => {
                return Err(BiomeSourceLaneError::MissingClimate);
            }
            None => [0.0; 6],
        };
        if resolved.uses_climate_volume()
            && !climate_lanes_usable(lanes)
        {
            return Err(BiomeSourceLaneError::MissingClimate);
        }
        let climate = ClimateSampler::new(lanes.map(|v| {
            std::sync::Arc::new(
                horizon_core::density::ConstantSampler(v),
            ) as std::sync::Arc<dyn DensitySampler>
        }));
        let erosion = horizon_core::density::ConstantSampler(lanes[3]);
        let mut sampler =
            ResolvedBiomeSampler::new(resolved, &climate, &erosion);
        sampler.sample(&mut SamplerContext::default(), quart)
    }

    /// Clear the previous-result tie state between walks.
    /// Pass13 audit: the overworld arm wraps a
    /// `BiomeSearcher`, whose exact-tie answers depend on
    /// the previous winner (the lush/dripstone overlap is
    /// one such tie on the real point list), and
    /// `BiomeSearcher::on_cache_trim` is the production
    /// reset for exactly this (bare `reset_previous` is
    /// test-only there; both clear the same tie state),
    /// this — but the wrapper exposed no way to reach it,
    /// so a hoisted/reused source carried the last walk's
    /// winner into the next walk's ties and the only cure
    /// was dropping and rebuilding the whole source. This
    /// delegates to that reset (surface and cave samples
    /// share the one searcher, so both are cleared).
    /// Fixed/checkerboard/End hold no sample history, so
    /// for them this is a truthful no-op, not a missing
    /// arm: their answers cannot depend on walk order.
    /// The match is exhaustive with no wildcard
    /// or `if let` fallthrough: adding a variant fails to
    /// compile here until its reset behaviour is decided,
    /// instead of silently inheriting the no-op.
    pub fn reset_previous(&mut self) {
        match &mut self.inner {
            BedrockBiomeSourceInner::Fixed(_) => {}
            BedrockBiomeSourceInner::Checkerboard { .. } => {}
            BedrockBiomeSourceInner::End(_) => {}
            BedrockBiomeSourceInner::Overworld { searcher } => {
                searcher.on_cache_trim();
            }
            BedrockBiomeSourceInner::Climate { searcher, .. } => {
                searcher.on_cache_trim();
            }
            // Registered holds no history; a mapper's
            // climate base is sampled per query (variant
            // doc), so there is no retained tie state to
            // clear — truthful no-op, as for fixed.
            BedrockBiomeSourceInner::Resolved { .. } => {}
        }
    }

    /// Fallible [`Self::reset_previous`]: same reset, as a
    /// typed result. Every arm's reset is infallible today
    /// (fixed/checkerboard/End hold no history; the
    /// test-only overworld searcher reset cannot fail), so
    /// this is `Ok(())` for every constructible source --
    /// stated plainly, not dressed up as a failure mode.
    /// The result surface exists so a caller handling the
    /// possible reports through their `try_*` forms can
    /// handle reset the same way, and so a future arm
    /// whose reset can fail reports it as a
    /// [`BiomeSourceLaneError`] instead of needing a new
    /// signature (or a panic) at that point.
    pub fn try_reset_previous(
        &mut self,
    ) -> Result<(), BiomeSourceLaneError> {
        self.reset_previous();
        Ok(())
    }

    /// Every Bedrock id this source can return, as a set in
    /// first-occurrence order (pass8: a checkerboard list
    /// repeating an id previously reported it once per entry;
    /// Horizon's `possible_biomes` is a `BTreeSet`, and
    /// vanilla's possible-biome reporting is likewise a set,
    /// so duplicates here would double-count downstream).
    /// The End honestly reports just `[9]`, not five ids
    /// Bedrock does not have. Overworld lists the overworld
    /// table's ids — the name table, not a promise every
    /// listed biome is reachable from the current point list
    /// (same caveat as [`Self::possible_java_names`]). The
    /// match is exhaustive with no wildcard, so a new
    /// variant
    /// cannot silently report another arm's ids.
    pub fn possible_bedrock_ids(&self) -> Vec<i32> {
        let ids: Vec<i32> = match &self.inner {
            BedrockBiomeSourceInner::Fixed(source) => vec![source.biome],
            BedrockBiomeSourceInner::Checkerboard { biomes, .. } => biomes.clone(),
            BedrockBiomeSourceInner::End(_) => vec![BIOME_THE_END],
            BedrockBiomeSourceInner::Overworld { .. } => {
                BEDROCK_BIOME_NAMES.iter().map(|(id, _)| *id).collect()
            }
            BedrockBiomeSourceInner::Climate { possible_ids, .. } => {
                possible_ids.clone()
            }
            BedrockBiomeSourceInner::Resolved { possible_ids, .. } => {
                possible_ids.clone()
            }
        };
        dedup_first_occurrence(ids)
    }

    /// Fallible [`Self::possible_bedrock_ids`]: same ids,
    /// same order, as a typed result. Infallible for every
    /// constructible source today (the ids are stored or
    /// table constants, already validated); the result
    /// surface matches [`Self::try_possible_java_names`],
    /// the one report with a real failure mode, so a
    /// caller can take both reports through one error
    /// path and a future arm can refuse instead of
    /// reporting another arm's ids.
    pub fn try_possible_bedrock_ids(
        &self,
    ) -> Result<Vec<i32>, BiomeSourceLaneError> {
        Ok(self.possible_bedrock_ids())
    }

    /// Namespaced Java names (`minecraft:...`) this source can
    /// return, uniformly prefixed for every arm: the End keeps
    /// all five; fixed/checkerboard map back through the
    /// Bedrock tables (every constructible id has a name
    /// since pass23 validation + the `commands::BIOME_NAMES`
    /// fallback in `java_name_for_id`);
    /// overworld lists the overworld table's names, also
    /// through `java_name_for_id` (never the raw table
    /// spelling), so ids 8 / 178 report canonical
    /// `minecraft:nether_wastes` /
    /// `minecraft:soul_sand_valley` on every arm, never
    /// the Bedrock aliases `hell` / `soulsand_valley`.
    /// This is the name table, not a promise every listed
    /// biome is
    /// reachable from the current point list. Set semantics
    /// as in [`Self::possible_bedrock_ids`]: duplicates from
    /// a repeating checkerboard list collapse, first
    /// occurrence wins. Fixed/checkerboard names are never
    /// silently dropped: a stored id with no Java name is
    /// [`BiomeSourceLaneError::UnknownBedrockBiomeId`]
    /// naming the first such id, all-or-nothing -- never a
    /// shorter, untruthful possible list and never a
    /// panic. Constructors validate ids against
    /// `commands::BIOME_NAMES` and the inner enum is
    /// private, so no constructible source reaches that
    /// error today; it is the typed answer if that
    /// invariant ever breaks, replacing the former
    /// panic-on-invariant-break. The match is exhaustive
    /// with no wildcard, as in
    /// [`Self::possible_bedrock_ids`].
    pub fn try_possible_java_names(
        &self,
    ) -> Result<Vec<String>, BiomeSourceLaneError> {
        let name_for = |id: i32| {
            java_name_for_id(id).ok_or(
                BiomeSourceLaneError::UnknownBedrockBiomeId(id),
            )
        };
        let names: Vec<String> = match &self.inner {
            BedrockBiomeSourceInner::Fixed(source) => {
                vec![name_for(source.biome)?]
            }
            BedrockBiomeSourceInner::Checkerboard { biomes, .. } => {
                biomes
                    .iter()
                    .map(|id| name_for(*id))
                    .collect::<Result<Vec<_>, _>>()?
            }
            BedrockBiomeSourceInner::End(_) => EndBiome::ALL
                .iter()
                .map(|b| b.java_name().to_owned())
                .collect(),
            BedrockBiomeSourceInner::Overworld { .. } => BEDROCK_BIOME_NAMES
                .iter()
                .map(|(id, _)| name_for(*id))
                .collect::<Result<Vec<_>, _>>()?,
            BedrockBiomeSourceInner::Climate { possible_names, .. } => {
                possible_names.clone()
            }
            BedrockBiomeSourceInner::Resolved { possible_names, .. } => {
                possible_names.clone()
            }
        };
        Ok(dedup_first_occurrence(names))
    }

    /// Infallible [`Self::try_possible_java_names`] for the
    /// existing production callers (`config`
    /// canonicalisation reads the report directly).
    /// Identical names for every constructible source,
    /// whose ids were validated at construction. On the
    /// typed error no constructible source can produce,
    /// this returns an empty list -- not a partial list
    /// pairing names against the wrong ids, and not a
    /// panic; callers that can handle the error must use
    /// [`Self::try_possible_java_names`], which names the
    /// offending id.
    pub fn possible_java_names(&self) -> Vec<String> {
        match self.try_possible_java_names() {
            Ok(names) => names,
            Err(_error) => Vec::new(),
        }
    }

    /// Typed End variants this source can return: all five
    /// for the End source, empty for every other arm. The
    /// typed twin of the End arm of
    /// [`Self::possible_java_names`], for callers that
    /// should not parse names back — and the report
    /// [`Self::possible_bedrock_ids`] cannot give, since
    /// all five collapse to `[9]` there. Additive; the id
    /// and name reports are unchanged.
    pub fn possible_end_variants(&self) -> Vec<EndBiome> {
        // Exhaustive, no wildcard: a new variant must state
        // its End variants here instead of inheriting empty.
        match &self.inner {
            BedrockBiomeSourceInner::Fixed(_) => Vec::new(),
            BedrockBiomeSourceInner::Checkerboard { .. } => Vec::new(),
            BedrockBiomeSourceInner::End(_) => EndBiome::ALL.to_vec(),
            BedrockBiomeSourceInner::Overworld { .. } => Vec::new(),
            BedrockBiomeSourceInner::Climate { .. } => Vec::new(),
            BedrockBiomeSourceInner::Resolved { .. } => Vec::new(),
        }
    }

    /// Fallible [`Self::possible_end_variants`]: same
    /// variants as a typed result, infallible for every
    /// constructible source today, matching the other
    /// `try_*` possible reports so all three reports and
    /// reset share one error surface.
    pub fn try_possible_end_variants(
        &self,
    ) -> Result<Vec<EndBiome>, BiomeSourceLaneError> {
        Ok(self.possible_end_variants())
    }
}

/// Set semantics for the `possible_*` reports without
/// reordering: keep each value's first occurrence, drop
/// later repeats. Lists here are tiny (checkerboard entries
/// / the overworld name table), so the quadratic scan is
/// not a hot path; sampling never calls this.
fn dedup_first_occurrence<T: PartialEq>(values: Vec<T>) -> Vec<T> {
    let mut unique: Vec<T> = Vec::with_capacity(values.len());
    for value in values {
        if !unique.contains(&value) {
            unique.push(value);
        }
    }
    unique
}

/// Whether six f32-narrowed climate lanes (depth lane
/// included) are a usable sample: every lane finite and
/// quantizing inside the searcher's ±500_000_000 fitness
/// bound (±50_000.0 unquantized). Shared by
/// `try_sample_climate` and the resolved arm's
/// `sample_resolved` so a corrupt sample is
/// `MissingClimate` on both, never a panic on one and a
/// silently saturated/zero-quantized answer on the
/// other. Shared quantization authority, not a
/// hand-rolled `(value * 10_000.0) as i64` copy: the
/// guard must judge exactly the quantized lane the
/// searcher's assert judges, so it routes through
/// `quantize_coord` (Horizon's `climate::quantize`) and
/// cannot drift apart if that formula changes.
fn climate_lanes_usable(lanes: [f32; 6]) -> bool {
    lanes.iter().all(|value| {
        value.is_finite()
            && (-500_000_000..=500_000_000)
                .contains(&crate::biome_params::quantize_coord(*value))
    })
}

#[cfg(all(test, feature = "g1-tests"))]
mod possible_reports_table_tests {
    use super::*;

    // The overworld arm's possible reports are the
    // overworld-producible table in table order, pairwise
    // id<->name — not the full Bedrock table. Length and
    // uniqueness alone (pinned elsewhere) would still pass
    // if both reports switched to `BIOME_NAMES`, claiming
    // the overworld can produce nether/End and hill/deep
    // variant ids its builder never targets.
    #[test]
    fn overworld_possible_reports_are_overworld_table_not_full_table() {
        let overworld = BedrockBiomeSource::overworld();
        let ids = overworld.possible_bedrock_ids();
        let names = overworld.possible_java_names();
        assert_eq!(
            ids,
            BEDROCK_BIOME_NAMES
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            names,
            BEDROCK_BIOME_NAMES
                .iter()
                .map(|(id, name)| match *id {
                    // Canonical Java names for 8 / 178 / 15,
                    // never the Bedrock aliases `hell` /
                    // `soulsand_valley` /
                    // `mushroom_island_shore` a raw table
                    // spelling would leak.
                    BIOME_HELL => {
                        "minecraft:nether_wastes".to_owned()
                    }
                    BIOME_SOULSAND_VALLEY => {
                        "minecraft:soul_sand_valley".to_owned()
                    }
                    15 => {
                        "minecraft:mushroom_field_shore".to_owned()
                    }
                    _ => format!("minecraft:{name}"),
                })
                .collect::<Vec<_>>()
        );
        for alias in [
            "minecraft:hell",
            "minecraft:soulsand_valley",
            "minecraft:mushroom_island_shore",
        ] {
            assert!(
                !names.iter().any(|name| name == alias),
                "alias leaked: {alias}"
            );
        }
        // Pairwise: the name at each position resolves back
        // to the id at the same position.
        for (id, name) in ids.iter().zip(&names) {
            assert_eq!(bedrock_id_for_name(name).unwrap(), *id, "{name}");
        }
        // Nether/End ids and hill/deep variants only the
        // full table carries are not overworld-possible.
        for excluded in [
            BIOME_HELL,
            BIOME_THE_END,
            17, // desert_hills
            41, // deep_warm_ocean
            BIOME_SOULSAND_VALLEY,
            179, // crimson_forest
            180, // warped_forest
            181, // basalt_deltas
        ] {
            assert!(!ids.contains(&excluded), "id {excluded}");
        }
        // Duplicate nether ids in a checkerboard collapse in
        // both reports, under their canonical Java names
        // (never the Bedrock aliases `hell` /
        // `soulsand_valley`).
        let board = BedrockBiomeSource::checkerboard(
            vec![
                BIOME_HELL,
                BIOME_HELL,
                BIOME_SOULSAND_VALLEY,
                BIOME_SOULSAND_VALLEY,
            ],
            0,
        )
        .unwrap();
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![BIOME_HELL, BIOME_SOULSAND_VALLEY]
        );
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:soul_sand_valley".to_owned(),
            ]
        );
    }

    #[test]
    fn possible_reports_keep_first_occurrence_and_end_pairing() {
        // The duplicate pin above uses adjacent repeats, so
        // a last-occurrence (or sorted) dedup would still
        // pass it while reordering an interleaved
        // checkerboard list. First occurrence must win in
        // both reports, pairwise id<->name.
        let board = BedrockBiomeSource::checkerboard(
            vec![2, 1, BIOME_HELL, 2, 1, BIOME_HELL], // desert, plains, hell, ...
            0,
        )
        .unwrap();
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![2, 1, BIOME_HELL]
        );
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
                "minecraft:nether_wastes".to_owned(),
            ]
        );
        assert!(board.possible_end_variants().is_empty());
        assert!(BedrockBiomeSource::overworld()
            .possible_end_variants()
            .is_empty());

        // The End's three reports must agree with each
        // other, not just in length: ids collapse to [9],
        // while names and typed variants list the same
        // five biomes in the same order.
        let end = BedrockBiomeSource::end();
        assert_eq!(end.possible_bedrock_ids(), vec![BIOME_THE_END]);
        assert_eq!(end.possible_end_variants(), EndBiome::ALL.to_vec());
        assert_eq!(
            end.possible_java_names(),
            end.possible_end_variants()
                .iter()
                .map(|variant| variant.java_name().to_owned())
                .collect::<Vec<_>>()
        );
    }

    // Possible-report order is tie/reset invariant: the
    // overworld arm is the only one holding previous-winner
    // tie state, so priming its lush/dripstone overlap tie
    // to the non-fresh winner, reading the reports while
    // primed, and resetting (twice) must none of them
    // reorder, dedupe differently, or re-pair the reports
    // -- and reading them must not clear the primed tie.
    // The stateless arms pin the same invariance for their
    // own orders: checkerboard first-occurrence (not
    // sorted) and the End's five-name order over id [9].
    #[test]
    fn possible_order_invariant_across_tie_prime_and_reset() {
        use crate::biome_params::{
            BIOME_DRIPSTONE_CAVES, BIOME_LUSH_CAVES,
        };

        fn assert_overworld_possible(
            source: &BedrockBiomeSource,
            stage: &str,
        ) {
            let expected_ids: Vec<i32> = BEDROCK_BIOME_NAMES
                .iter()
                .map(|(id, _)| *id)
                .collect();
            let ids = source.possible_bedrock_ids();
            let names = source.possible_java_names();
            assert_eq!(ids, expected_ids, "possible ids {stage}");
            assert_eq!(
                source.try_possible_bedrock_ids().unwrap(),
                ids,
                "try possible ids {stage}"
            );
            assert_eq!(
                source.try_possible_java_names().unwrap(),
                names,
                "try possible names {stage}"
            );
            assert_eq!(names.len(), ids.len(), "pairing {stage}");
            for (id, name) in ids.iter().zip(&names) {
                assert_eq!(
                    bedrock_id_for_name(name).unwrap(),
                    *id,
                    "possible name/id pairing {stage}: {name}"
                );
            }
            assert!(
                source.possible_end_variants().is_empty(),
                "end variants {stage}"
            );
            assert_eq!(
                source.try_possible_end_variants().unwrap(),
                source.possible_end_variants(),
                "try end variants {stage}"
            );
        }

        // Same overlap tie reset_previous_clears_overworld_
        // tie_state primes: both cave points fitness 0, the
        // previous winner decides.
        let overlap = [0.0, 0.85, 0.9, 0.2, -0.1];
        let depth = 0.55;
        let fresh =
            BedrockBiomeSource::overworld().sample_climate(overlap, depth);
        assert!(
            fresh == BIOME_LUSH_CAVES || fresh == BIOME_DRIPSTONE_CAVES,
            "fresh overlap winner {fresh} is not a tied biome"
        );
        let (prime, primed) = if fresh == BIOME_LUSH_CAVES {
            ([0.0, 0.0, 0.9, 0.2, -0.1], BIOME_DRIPSTONE_CAVES)
        } else {
            ([0.0, 0.85, 0.1, 0.2, -0.1], BIOME_LUSH_CAVES)
        };
        assert_ne!(primed, fresh, "prime must be observable");

        let mut source = BedrockBiomeSource::overworld();
        assert_overworld_possible(&source, "before sampling");
        assert_eq!(source.sample_climate(prime, depth), primed);
        assert_overworld_possible(&source, "while tie is primed");
        assert_overworld_possible(&source, "while primed, second read");
        assert_eq!(
            source.sample_climate(overlap, depth),
            primed,
            "reading possible reports must not reset the tie"
        );
        source.reset_previous();
        assert_overworld_possible(&source, "after reset");
        assert_eq!(
            source.sample_climate(overlap, depth),
            fresh,
            "reset returns the fresh tie winner"
        );
        // Second reset, now primed by the fresh winner
        // itself: order and winner both unchanged.
        source.reset_previous();
        assert_overworld_possible(&source, "after second reset");
        assert_eq!(source.sample_climate(overlap, depth), fresh);

        // Checkerboard: interleaved repeats keep
        // first-occurrence order (2, 1, 178 -- not sorted
        // 1, 2, 178, not last-occurrence) across resets.
        let mut board = BedrockBiomeSource::checkerboard(
            vec![2, 1, 2, BIOME_SOULSAND_VALLEY, 1],
            0,
        )
        .unwrap();
        let board_names = vec![
            "minecraft:desert".to_owned(),
            "minecraft:plains".to_owned(),
            "minecraft:soul_sand_valley".to_owned(),
        ];
        for stage in ["before reset", "after reset", "after second reset"] {
            assert_eq!(
                board.possible_bedrock_ids(),
                vec![2, 1, BIOME_SOULSAND_VALLEY],
                "board ids {stage}"
            );
            assert_eq!(
                board.try_possible_java_names().unwrap(),
                board_names.clone(),
                "board names {stage}"
            );
            assert_eq!(
                board.possible_java_names(),
                board_names.clone()
            );
            assert!(board.possible_end_variants().is_empty());
            board.reset_previous();
        }

        // End: five names/variants in EndBiome::ALL order
        // over the single id 9, unchanged by reset.
        let mut end = BedrockBiomeSource::end();
        for stage in ["before reset", "after reset", "after second reset"] {
            assert_eq!(
                end.possible_bedrock_ids(),
                vec![BIOME_THE_END],
                "end ids {stage}"
            );
            assert_eq!(
                end.possible_end_variants(),
                EndBiome::ALL.to_vec(),
                "end variants {stage}"
            );
            assert_eq!(
                end.possible_java_names(),
                EndBiome::ALL
                    .iter()
                    .map(|variant| variant.java_name().to_owned())
                    .collect::<Vec<_>>(),
                "end names {stage}"
            );
            end.reset_previous();
        }
    }

    // Production arms (fixed/checkerboard/End here; the
    // overworld arm is pinned separately): every
    // id raw-id validation accepts must report truthfully
    // pairwise in both possible reports — never a silently
    // dropped name shortening `possible_java_names` against
    // `possible_bedrock_ids` — and `reset_previous` must be
    // the documented no-op that changes neither the reports
    // nor the sampled answer.
    #[test]
    fn production_arms_possible_reports_pairwise_and_reset_noop() {
        // `BIOME_NAMES` carries the shipped Bedrock
        // spellings; `possible_java_names` reports the
        // canonical Java name wherever it differs, never
        // the Bedrock spelling. That is 23 ids, not only
        // 8 / 178 / 15 (`hell` / `soulsand_valley` /
        // `mushroom_island_shore`): the overworld owner
        // table is Java-named, so e.g. 3 reports
        // `windswept_hills`, not `extreme_hills`, and 131
        // `windswept_gravelly_hills`, not
        // `extreme_hills_mutated`. Every other validated
        // id (hill/mutated variants with no Java row in
        // that table, `the_end`, `legacy_frozen_ocean`,
        // the nether forests/deltas) reports its table
        // spelling unchanged.
        fn expected_java_name(id: i32, bedrock_name: &str) -> String {
            let canonical = match id {
                3 => "windswept_hills",
                6 => "swamp",
                BIOME_HELL => "nether_wastes",
                12 => "snowy_plains",
                13 => "snowy_mountains",
                14 => "mushroom_fields",
                15 => "mushroom_field_shore",
                23 => "sparse_jungle",
                25 => "stony_shore",
                26 => "snowy_beach",
                29 => "dark_forest",
                30 => "snowy_taiga",
                32 => "old_growth_pine_taiga",
                34 => "windswept_forest",
                37 => "badlands",
                38 => "wooded_badlands",
                131 => "windswept_gravelly_hills",
                140 => "ice_spikes",
                155 => "old_growth_birch_forest",
                160 => "old_growth_spruce_taiga",
                163 => "windswept_savanna",
                165 => "eroded_badlands",
                BIOME_SOULSAND_VALLEY => "soul_sand_valley",
                _ => bedrock_name,
            };
            format!("minecraft:{canonical}")
        }
        for (id, name) in BIOME_NAMES {
            let mut fixed = BedrockBiomeSource::fixed(*id).unwrap();
            assert_eq!(fixed.possible_bedrock_ids(), vec![*id]);
            let expected_name = expected_java_name(*id, name);
            assert_eq!(
                fixed.possible_java_names(),
                vec![expected_name],
                "id {id}"
            );
            assert!(fixed.possible_end_variants().is_empty());
            fixed.reset_previous();
            assert_eq!(fixed.possible_bedrock_ids(), vec![*id]);
            assert_eq!(
                fixed
                    .sample_quart([3, 16, -5], &mut SampleInputs::none())
                    .unwrap(),
                *id
            );
        }
        // Checkerboard over the whole validated table: ids
        // and names stay pairwise in table order (the table
        // has no duplicate id/name; pinned by the subset
        // test), so no member name is dropped or reordered.
        let all_ids: Vec<i32> =
            BIOME_NAMES.iter().map(|(id, _)| *id).collect();
        let mut board =
            BedrockBiomeSource::checkerboard(all_ids.clone(), 0).unwrap();
        assert_eq!(board.possible_bedrock_ids(), all_ids);
        assert_eq!(
            board.possible_java_names(),
            BIOME_NAMES
                .iter()
                .map(|(id, name)| expected_java_name(*id, name))
                .collect::<Vec<_>>()
        );
        assert!(board.possible_end_variants().is_empty());
        let before = board
            .sample_quart([4, 0, 0], &mut SampleInputs::none())
            .unwrap();
        board.reset_previous();
        assert_eq!(
            board
                .sample_quart([4, 0, 0], &mut SampleInputs::none())
                .unwrap(),
            before
        );
        assert_eq!(board.possible_bedrock_ids(), all_ids);
        // End reset likewise preserves all three reports.
        let mut end = BedrockBiomeSource::end();
        end.reset_previous();
        assert_eq!(end.possible_bedrock_ids(), vec![BIOME_THE_END]);
        assert_eq!(end.possible_java_names().len(), 5);
        assert_eq!(end.possible_end_variants(), EndBiome::ALL.to_vec());
    }

    // Canonical possible-name pin, exhaustive over the
    // validated table in both report forms: literal ids
    // 8 / 178 report `nether_wastes` / `soul_sand_valley`
    // (never the Bedrock aliases `hell` /
    // `soulsand_valley`) through
    // `try_possible_java_names` as well as the infallible
    // wrapper, every id whose shipped Bedrock identifier
    // differs from its Java name reports the Java name
    // (15 and the twenty renames below, e.g. 3
    // `extreme_hills` -> `windswept_hills`), every other
    // validated id reports its table name (the hill /
    // plateau variants modern Java has no biome for keep
    // their only name), and each reported name resolves
    // back to its own id -- so no arm can drop, alias, or
    // mis-pair a possible name.
    #[test]
    fn possible_java_names_canonical_8_178_exhaustive() {
        assert_eq!((BIOME_HELL, BIOME_SOULSAND_VALLEY), (8, 178));
        for (id, name) in BIOME_NAMES {
            let expected = match *id {
                3 => "minecraft:windswept_hills".to_owned(),
                6 => "minecraft:swamp".to_owned(),
                8 => "minecraft:nether_wastes".to_owned(),
                12 => "minecraft:snowy_plains".to_owned(),
                13 => "minecraft:snowy_mountains".to_owned(),
                14 => "minecraft:mushroom_fields".to_owned(),
                15 => {
                    "minecraft:mushroom_field_shore".to_owned()
                }
                23 => "minecraft:sparse_jungle".to_owned(),
                25 => "minecraft:stony_shore".to_owned(),
                26 => "minecraft:snowy_beach".to_owned(),
                29 => "minecraft:dark_forest".to_owned(),
                30 => "minecraft:snowy_taiga".to_owned(),
                32 => {
                    "minecraft:old_growth_pine_taiga".to_owned()
                }
                34 => "minecraft:windswept_forest".to_owned(),
                37 => "minecraft:badlands".to_owned(),
                38 => "minecraft:wooded_badlands".to_owned(),
                131 => {
                    "minecraft:windswept_gravelly_hills"
                        .to_owned()
                }
                140 => "minecraft:ice_spikes".to_owned(),
                155 => {
                    "minecraft:old_growth_birch_forest"
                        .to_owned()
                }
                160 => {
                    "minecraft:old_growth_spruce_taiga"
                        .to_owned()
                }
                163 => "minecraft:windswept_savanna".to_owned(),
                165 => "minecraft:eroded_badlands".to_owned(),
                178 => "minecraft:soul_sand_valley".to_owned(),
                _ => format!("minecraft:{name}"),
            };
            let fixed =
                BedrockBiomeSource::fixed(*id).unwrap();
            assert_eq!(
                fixed.try_possible_java_names().unwrap(),
                vec![expected.clone()],
                "try id {id}"
            );
            assert_eq!(
                fixed.possible_java_names(),
                vec![expected.clone()],
                "id {id}"
            );
            assert_eq!(
                bedrock_id_for_name(&expected).unwrap(),
                *id,
                "{expected}"
            );
            for alias in [
                "minecraft:hell",
                "minecraft:soulsand_valley",
                "minecraft:mushroom_island_shore",
            ] {
                assert_ne!(expected, alias, "id {id}");
            }
        }
        // Interleaved repeats of just the renamed ids:
        // first occurrence wins, canonical in both forms.
        let board = BedrockBiomeSource::checkerboard(
            vec![178, 8, 178, 8, 15],
            0,
        )
        .unwrap();
        let expected = vec![
            "minecraft:soul_sand_valley".to_owned(),
            "minecraft:nether_wastes".to_owned(),
            "minecraft:mushroom_field_shore".to_owned(),
        ];
        assert_eq!(board.possible_bedrock_ids(), vec![178, 8, 15]);
        assert_eq!(
            board.try_possible_java_names().unwrap(),
            expected
        );
        assert_eq!(board.possible_java_names(), expected);
        // The overworld arm never claims the nether ids or
        // their canonical names as possible.
        let overworld = BedrockBiomeSource::overworld();
        assert!(!overworld.possible_bedrock_ids().contains(&8));
        assert!(!overworld.possible_bedrock_ids().contains(&178));
        let overworld_names =
            overworld.try_possible_java_names().unwrap();
        for name in [
            "minecraft:nether_wastes",
            "minecraft:soul_sand_valley",
            "minecraft:hell",
            "minecraft:soulsand_valley",
        ] {
            assert!(
                !overworld_names.iter().any(|n| n == name),
                "{name}"
            );
        }
    }

    // Typed-error surface: the try_* reset/possible forms
    // agree with the infallible reports on every arm, and
    // a stored id with no Java name -- unconstructible
    // through the validating constructors, built here by
    // hand -- is UnknownBedrockBiomeId naming that id,
    // all-or-nothing, never a partial list or a panic.
    #[test]
    fn try_possible_and_reset_typed_error_surface() {
        let mut sources = vec![
            BedrockBiomeSource::fixed(1).unwrap(),
            BedrockBiomeSource::checkerboard(vec![2, 1, 2], 0)
                .unwrap(),
            BedrockBiomeSource::end(),
            BedrockBiomeSource::overworld(),
        ];
        for source in &mut sources {
            assert_eq!(
                source.try_possible_bedrock_ids().unwrap(),
                source.possible_bedrock_ids()
            );
            assert_eq!(
                source.try_possible_java_names().unwrap(),
                source.possible_java_names()
            );
            assert_eq!(
                source.try_possible_end_variants().unwrap(),
                source.possible_end_variants()
            );
            let ids_before = source.possible_bedrock_ids();
            assert!(source.try_reset_previous().is_ok());
            assert_eq!(source.possible_bedrock_ids(), ids_before);
        }
        // Hand-built invariant break: id 9999 is in neither
        // name table. The id report stays truthful; the
        // name report refuses, naming the id.
        let broken_fixed = BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Fixed(
                FixedBiomeSource { biome: 9999 },
            ),
        };
        assert_eq!(
            broken_fixed.try_possible_bedrock_ids().unwrap(),
            vec![9999]
        );
        assert!(matches!(
            broken_fixed.try_possible_java_names(),
            Err(BiomeSourceLaneError::UnknownBedrockBiomeId(
                9999
            ))
        ));
        assert!(broken_fixed.possible_java_names().is_empty());
        // Checkerboard: first unknown id in list order,
        // no partial plains-only list.
        let broken_board = BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Checkerboard {
                source: CheckerboardBiomeSource::new(
                    vec![1, 9999, 8888],
                    0,
                )
                .unwrap(),
                biomes: vec![1, 9999, 8888],
                scale: 0,
            },
        };
        assert!(matches!(
            broken_board.try_possible_java_names(),
            Err(BiomeSourceLaneError::UnknownBedrockBiomeId(
                9999
            ))
        ));
        assert!(broken_board.possible_java_names().is_empty());
    }

    // Source pin: the reset/possible section must stay
    // exhaustive — every match names
    // fixed/checkerboard/End plus the production
    // overworld arm, with no wildcard,
    // `if let` fallthrough, or `unreachable!` for a
    // production-reachable source to fall into.
    #[test]
    fn reset_and_possible_section_is_exhaustive_no_fallthrough() {
        const SOURCE: &str = include_str!("biome_source.rs");
        let start = SOURCE
            .find("pub fn reset_previous(&mut self)")
            .expect("reset_previous");
        let stop = SOURCE[start..]
            .find("fn dedup_first_occurrence")
            .map(|offset| start + offset)
            .expect("dedup_first_occurrence");
        let section = &SOURCE[start..stop];
        // reset_previous, possible_bedrock_ids,
        // possible_java_names, possible_end_variants.
        for variant in [
            "BedrockBiomeSourceInner::Fixed",
            "BedrockBiomeSourceInner::Checkerboard",
            "BedrockBiomeSourceInner::End",
            "BedrockBiomeSourceInner::Overworld",
        ] {
            assert_eq!(
                section.matches(variant).count(),
                4,
                "{variant} must be named once per match"
            );
        }
        // No arm is cfg-gated: the overworld arm is
        // production in every match above.
        assert_eq!(
            section.matches("\n            #[cfg(test)]\n").count(),
            0
        );
        assert!(!section.contains("_ =>"), "wildcard arm in section");
        assert!(!section.contains("if let"), "if-let fallthrough");
        assert!(
            !section.contains("unreachable!"),
            "unreachable in reset/possible section"
        );
        assert!(
            !section.contains("filter_map"),
            "silently dropped possible name"
        );
        // Typed-error surface instead of panic pins: all
        // four try_* forms live in this section, the name
        // report's failure is the typed
        // UnknownBedrockBiomeId, and no panic path remains
        // for a production-reachable source to fall into.
        for typed in [
            "pub fn try_reset_previous(",
            "pub fn try_possible_bedrock_ids(",
            "pub fn try_possible_java_names(",
            "pub fn try_possible_end_variants(",
            "UnknownBedrockBiomeId(id)",
        ] {
            assert!(section.contains(typed), "{typed} missing");
        }
        assert!(
            !section.contains("expect("),
            "expect panic in reset/possible section"
        );
        assert!(
            !section.contains("panic!"),
            "panic in reset/possible section"
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod unusable_climate_tests {
    use super::*;

    // Regression: an unusable climate/depth sample used to
    // panic through the fallible entries (the searcher's
    // fitness-bound assert) instead of returning
    // MissingClimate like an absent climate does.
    #[test]
    fn unusable_climate_is_missing_climate_not_a_panic() {
        let good = [0.1, 0.0, 0.3, 0.2, 0.0];
        let mut source = BedrockBiomeSource::overworld();
        for (climate5, depth) in [
            ([f64::NAN, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, f64::NAN),
            ([f64::INFINITY, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, f64::NEG_INFINITY),
            // Finite f64 past f32 range narrows to infinity.
            ([1e300, 0.0, 0.3, 0.2, 0.0], 0.0),
            // Finite but quantizes past the fitness bound.
            ([50_000.1, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, -50_000.1),
        ] {
            assert!(
                matches!(
                    source.try_sample_climate(climate5, depth),
                    Err(BiomeSourceLaneError::MissingClimate)
                ),
                "{climate5:?} depth {depth}"
            );
            assert!(
                matches!(
                    source.try_sample_cave_climate(climate5, depth),
                    Err(BiomeSourceLaneError::MissingClimate)
                ),
                "cave {climate5:?} depth {depth}"
            );
        }
        // The quart entry reports it the same way.
        let mut inputs = SampleInputs {
            erosion: None,
            climate5: Some([f64::NAN, 0.0, 0.3, 0.2, 0.0]),
            depth: 0.0,
        };
        assert!(matches!(
            source.sample_quart([0, 0, 0], &mut inputs),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        // Refused samples leave the source usable and its
        // tie state untouched: the next good sample answers
        // exactly as a fresh source does.
        assert_eq!(
            source.try_sample_climate(good, 0.0).unwrap(),
            BedrockBiomeSource::overworld()
                .try_sample_climate(good, 0.0)
                .unwrap()
        );
        // The bound itself is usable (the searcher accepts
        // it); only past it is refused. Both signs, and the
        // depth lane too — the check is over every target
        // lane, so pin each climate lane position as well:
        // a lane the guard skipped would reach the searcher
        // assert and panic through this Result API.
        for (climate5, depth) in [
            ([50_000.0, 0.0, 0.3, 0.2, 0.0], 0.0),
            ([-50_000.0, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, 50_000.0),
            (good, -50_000.0),
        ] {
            assert!(
                source.try_sample_climate(climate5, depth).is_ok(),
                "at bound {climate5:?} depth {depth}"
            );
        }
        for lane in 0..5 {
            for bad in [f64::NAN, f64::INFINITY, -50_000.1] {
                let mut climate5 = good;
                climate5[lane] = bad;
                assert!(
                    matches!(
                        source.try_sample_climate(climate5, 0.0),
                        Err(BiomeSourceLaneError::MissingClimate)
                    ),
                    "lane {lane} bad {bad}"
                );
            }
        }
        assert!(matches!(
            source.try_sample_climate(good, 50_000.1),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        // The report entry shares the quart path's refusal,
        // not a fabricated id with `end_variant: None`.
        let mut report_inputs = SampleInputs {
            erosion: None,
            climate5: Some(good),
            depth: f64::NAN,
        };
        assert!(matches!(
            source.sample_quart_report([0, 0, 0], &mut report_inputs),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        // Kind precedence is unchanged: a non-overworld
        // source still reports its kind, not the climate —
        // through the cave entry too, not just the plain one.
        let mut fixed = BedrockBiomeSource::fixed(1).unwrap();
        assert!(matches!(
            fixed.try_sample_climate([f64::NAN; 5], f64::NAN),
            Err(BiomeSourceLaneError::NotOverworldSource)
        ));
        assert!(matches!(
            fixed.try_sample_cave_climate([f64::NAN; 5], f64::NAN),
            Err(BiomeSourceLaneError::NotOverworldSource)
        ));
    }

    #[test]
    fn climate_bound_is_judged_after_f32_narrowing() {
        // Regression: the pins above sit exactly on the
        // bound (50_000.0) or far past it (50_000.1), so a
        // guard judging the f64 lane before vanilla's f32
        // narrowing would pass them while disagreeing with
        // the searcher at the boundary. The searcher only
        // ever sees the narrowed f32, so the guard must
        // too: an f64 lane a hair past the bound that
        // narrows back onto it is usable, and one that
        // narrows to the first f32 past it is refused —
        // never a panic, never a silent clamp.
        let good = [0.1, 0.0, 0.3, 0.2, 0.0];
        let mut source = BedrockBiomeSource::overworld();
        // f32 spacing at 50_000 is 1/256: 50_000.001 is
        // nearer 50_000.0 than the next f32 up, so it
        // narrows onto the bound; 50_000.002 is nearer
        // the next f32 up (50_000.00390625) and narrows
        // past it. Both signs, climate lane and depth.
        for (climate5, depth) in [
            ([50_000.001, 0.0, 0.3, 0.2, 0.0], 0.0),
            ([-50_000.001, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, 50_000.001),
            (good, -50_000.001),
        ] {
            assert!(
                source.try_sample_climate(climate5, depth).is_ok(),
                "narrows onto bound {climate5:?} depth {depth}"
            );
        }
        for (climate5, depth) in [
            ([50_000.002, 0.0, 0.3, 0.2, 0.0], 0.0),
            ([-50_000.002, 0.0, 0.3, 0.2, 0.0], 0.0),
            (good, 50_000.002),
            (good, -50_000.002),
        ] {
            assert!(
                matches!(
                    source.try_sample_climate(climate5, depth),
                    Err(BiomeSourceLaneError::MissingClimate)
                ),
                "narrows past bound {climate5:?} depth {depth}"
            );
        }
        // The exact neighbouring f32 values, widened back
        // to f64 lanes: one ULP inside the bound searches,
        // one ULP outside is refused.
        let bound = 50_000.0f32;
        let inside = f32::from_bits(bound.to_bits() - 1) as f64;
        let outside = f32::from_bits(bound.to_bits() + 1) as f64;
        assert!(source
            .try_sample_climate([inside, 0.0, 0.3, 0.2, 0.0], 0.0)
            .is_ok());
        assert!(matches!(
            source.try_sample_climate([outside, 0.0, 0.3, 0.2, 0.0], 0.0),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        assert!(source.try_sample_climate(good, -inside).is_ok());
        assert!(matches!(
            source.try_sample_climate(good, -outside),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
    }
}

/// Bare path of a `minecraft:` identifier, accepting the
/// spellings Horizon's identifier decoder normalises to that
/// namespace (bare `plains`, empty-namespace `:plains`,
/// namespaced `minecraft:plains`; see
/// `horizon_world::worldgen::density::identifier`, which the
/// biome-source codec also routes names through). `None` for
/// any other namespace — a foreign `velors:plains` is a
/// different biome, not a spelling of this one. Pass9 audit:
/// this lane previously accepted bare and namespaced but
/// refused empty-namespace, and `EndBiome::from_java_name`
/// accepted only namespaced, so the same identifier resolved
/// or errored depending on which entry point saw it.
/// Pass11 audit: the path must also be non-empty and carry
/// no second `:` — Horizon's identifier decoder rejects
/// both. Without that, `minecraft:minecraft:plains` slipped
/// through: the first split left `minecraft:plains` as the
/// "bare" path and `bedrock_id_for_java_name` stripped its
/// prefix a second time, while the nether/End arms (exact
/// match on the path) refused the same double-namespaced
/// spelling, so one malformed identifier resolved or
/// errored depending on which biome it named.
/// Charset audit: the path must also use only Horizon's
/// identifier path charset (lowercase/digit/`_.-`, plus
/// `/`) — that decoder rejects uppercase, whitespace,
/// `#`, and any second `:` outright rather than
/// normalising them. Without this, `Plains`, `plains `,
/// and `#plains` counted as `minecraft:` spellings here,
/// so the canonicalisation callers namespaced malformed
/// hand-built names (`minecraft:#plains`) instead of
/// leaving them untouched for the codec to refuse, as
/// their own contracts state.
fn bare_minecraft_name(name: &str) -> Option<&str> {
    // Split/validation is horizon-core `Identifier`'s alone
    // (`borrowed_parse_parts`, the borrowed `Identifier.parse`):
    // a missing/empty namespace defaults to `minecraft`, a
    // trailing/second `:` or a charset-invalid path refuses.
    // This lane keeps only its extra constraints: the namespace
    // must be `minecraft` and the path non-empty.
    let (namespace, path) =
        horizon_core::identifier::Identifier::borrowed_parse_parts(name)?;
    (namespace == horizon_core::identifier::Identifier::DEFAULT_NAMESPACE
        && !path.is_empty())
    .then_some(path)
}

#[cfg(all(test, feature = "g1-tests"))]
mod bare_minecraft_name_charset_tests {
    use super::bare_minecraft_name;

    #[test]
    fn malformed_paths_are_not_minecraft_spellings() {
        // Valid identifier paths keep resolving in every
        // spelling, including the `/`, `.`, `-`, and digit
        // characters Horizon's path charset allows.
        for name in [
            "plains",
            ":plains",
            "minecraft:plains",
            "minecraft:end/erosion",
            "minecraft:a.b-c_d0",
        ] {
            assert!(bare_minecraft_name(name).is_some(), "{name:?}");
        }
        // Spellings Horizon's identifier decoder rejects
        // are not `minecraft:` aliases: uppercase,
        // whitespace, a tag `#`, punctuation, a second
        // colon, and non-ASCII all refuse, bare or
        // namespaced alike.
        for name in [
            "Plains",
            "minecraft:Plains",
            "MINECRAFT:plains",
            " plains",
            "plains ",
            "minecraft:plains\t",
            "#plains",
            "minecraft:#plains",
            "minecraft:plains!",
            "minecraft:plains\\",
            "minecraft:minecraft:plains",
            "minecraft:pläins",
            "",
            "minecraft:",
            ":",
        ] {
            assert_eq!(bare_minecraft_name(name), None, "{name:?}");
        }
    }
}

/// Java name -> Bedrock id: overworld table first, then the
/// nether/`the_end` ids `BEDROCK_BIOME_NAMES` does not carry
/// (pass2 defect: fixed/checkerboard/definition nether and
/// `the_end` sources were refused despite real Bedrock ids).
/// The Bedrock spellings that differ from Java in the
/// decoded `data/biome_definitions.nbt.b64` — `hell` for
/// `nether_wastes`, `soulsand_valley` for
/// `soul_sand_valley`, and `mushroom_island_shore` (15)
/// for `mushroom_field_shore` — are accepted as aliases,
/// and the canonical Java names are accepted too: neither
/// table searched below carries them (`BEDROCK_BIOME_NAMES`
/// is overworld-only and omits 15, and
/// `commands::BIOME_NAMES` is the Bedrock definition
/// table, carrying only `hell` / `soulsand_valley` /
/// `mushroom_island_shore`), so without the special case
/// the canonical names were refused while the aliases
/// resolved. [`java_name_for_id`] reports the canonical
/// Java name. No other legacy Bedrock spellings are
/// aliased; in particular 10 stays
/// `legacy_frozen_ocean`, which has no canonical Java
/// name (pinned by test below). The four Java-only End names stay
/// unknown here on purpose: collapsing them to id 9 happens
/// only for resolved definitions in
/// [`ResolvedBiomeSampler::sample`],
/// never for direct fixed/checkerboard construction.
fn bedrock_id_for_name(name: &str) -> Result<i32, BiomeSourceLaneError> {
    let Some(bare) = bare_minecraft_name(name) else {
        return Err(BiomeSourceLaneError::UnknownJavaBiome(name.to_owned()));
    };
    // Alias/canonical pairs first (see doc above): both
    // spellings of each renamed biome resolve to the one
    // Bedrock id, 8 / 178 / 15.
    match bare {
        "hell" | "nether_wastes" => return Ok(BIOME_HELL),
        "soulsand_valley" | "soul_sand_valley" => {
            return Ok(BIOME_SOULSAND_VALLEY)
        }
        "mushroom_island_shore" | "mushroom_field_shore" => {
            return Ok(15)
        }
        _ => {}
    }
    if let Some(id) = bedrock_id_for_java_name(bare) {
        return Ok(id);
    }
    // Pass23: the full Bedrock table, so names for the
    // hill/deep variants raw-id validation accepts
    // (`desert_hills`, `deep_warm_ocean`, ...) resolve by
    // name too, not only by id.
    if let Some((id, _)) = BIOME_NAMES.iter().find(|(_, name)| *name == bare) {
        return Ok(*id);
    }
    Err(BiomeSourceLaneError::UnknownJavaBiome(name.to_owned()))
}

/// Reverse of [`bedrock_id_for_name`], namespaced. The
/// two nether ids and 15 report their canonical Java
/// names, not the Bedrock definition spellings `hell` /
/// `soulsand_valley` / `mushroom_island_shore` that
/// `commands::BIOME_NAMES` carries — this is what
/// `possible_java_names` reports for fixed/checkerboard
/// sources holding 8 / 178 / 15. Id 10 has no canonical
/// Java name and keeps the table spelling
/// `legacy_frozen_ocean` via the fallback below.
fn java_name_for_id(id: i32) -> Option<String> {
    match id {
        BIOME_HELL => return Some("minecraft:nether_wastes".to_owned()),
        BIOME_SOULSAND_VALLEY => {
            return Some("minecraft:soul_sand_valley".to_owned())
        }
        15 => return Some("minecraft:mushroom_field_shore".to_owned()),
        _ => {}
    }
    if let Some(name) = java_name_for_bedrock_id(id) {
        return Some(format!("minecraft:{name}"));
    }
    // Pass23 fallback: ids raw-id validation accepts via
    // `commands::BIOME_NAMES` but the overworld table omits
    // (hill/deep variants, nether, `the_end`) still report
    // their name instead of none.
    BIOME_NAMES
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, name)| format!("minecraft:{name}"))
}

#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_name_table_agreement_tests {
    use super::{
        bedrock_id_for_name, java_name_for_id, BiomeSourceLaneError,
        BEDROCK_BIOME_NAMES, BIOME_NAMES,
    };

    /// Both directions search the overworld table first and
    /// `BIOME_NAMES` second, so the tables must agree on
    /// their overlap. The overworld table carries Java
    /// names (`windswept_hills`, `swamp`, ...) while
    /// `BIOME_NAMES` is the shipped Bedrock definition
    /// table (`extreme_hills`, `swampland`, ...), so the
    /// subset relation is on ids, not on (id, name) rows:
    /// every overworld id has exactly one full-table row,
    /// both spellings of that biome resolve back to the
    /// same id (never to a different biome depending on
    /// the entry point), and id->name reports the Java
    /// spelling. No duplicate id or name in either table,
    /// so the `find` order is unobservable.
    #[test]
    fn overworld_table_is_exact_subset_of_full_table() {
        for (id, name) in BEDROCK_BIOME_NAMES {
            let full: Vec<&str> = BIOME_NAMES
                .iter()
                .filter(|(known, _)| known == id)
                .map(|(_, bedrock_name)| *bedrock_name)
                .collect();
            assert_eq!(
                full.len(),
                1,
                "overworld id {id} ({name:?}) must have exactly one BIOME_NAMES row, got {full:?}"
            );
            assert_eq!(bedrock_id_for_name(name).unwrap(), *id, "{name}");
            assert_eq!(
                bedrock_id_for_name(full[0]).unwrap(),
                *id,
                "Bedrock spelling {:?} for id {id}",
                full[0]
            );
            assert_eq!(
                java_name_for_id(*id).as_deref(),
                Some(format!("minecraft:{name}").as_str()),
                "id {id}"
            );
        }
        for table in [BEDROCK_BIOME_NAMES, BIOME_NAMES] {
            for (i, (id, name)) in table.iter().enumerate() {
                assert!(
                    table[..i].iter().all(|(known, _)| known != id),
                    "duplicate id {id}"
                );
                assert!(
                    table[..i].iter().all(|(_, known)| known != name),
                    "duplicate name {name:?}"
                );
            }
        }
    }

    /// Ids in neither table (the gaps between the overworld
    /// and variant ranges, negatives, extremes) report no
    /// name instead of a substituted one, and a refused
    /// name echoes the spelling as written — not the bare
    /// path — so the error names what the document said.
    /// Ids 10 / 15 are not gaps: the overworld subset omits
    /// them, but `BIOME_NAMES` carries the legacy shipped
    /// definitions `legacy_frozen_ocean` /
    /// `mushroom_island_shore`. Id 10 has no canonical Java
    /// name, so the fallback in `java_name_for_id` reports
    /// that table spelling (pinned); 15 is special-cased
    /// like `hell` / `soulsand_valley` and reports the
    /// canonical `mushroom_field_shore`, with both
    /// spellings resolving back to 15.
    #[test]
    fn unknown_ids_have_no_name_and_errors_echo_input() {
        assert_eq!(
            java_name_for_id(10).as_deref(),
            Some("minecraft:legacy_frozen_ocean")
        );
        assert_eq!(
            java_name_for_id(15).as_deref(),
            Some("minecraft:mushroom_field_shore")
        );
        for spelling in [
            "mushroom_island_shore",
            ":mushroom_island_shore",
            "mushroom_field_shore",
            ":mushroom_field_shore",
            "minecraft:mushroom_island_shore",
            "minecraft:mushroom_field_shore",
        ] {
            assert_eq!(
                bedrock_id_for_name(spelling).unwrap(),
                15,
                "{spelling}"
            );
        }
        for id in [50, 128, 194, -1, i32::MIN, i32::MAX] {
            assert_eq!(java_name_for_id(id), None, "id {id}");
        }
        for name in [
            "velors:plains",
            "minecraft:not_a_biome",
            ":not_a_biome",
            "Plains",
        ] {
            assert!(
                matches!(
                    bedrock_id_for_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(got))
                        if got == name
                ),
                "{name:?}"
            );
        }
    }

    /// The alias/canonical nether pairs: `BIOME_NAMES`
    /// carries only the Bedrock spellings (`hell` 8,
    /// `soulsand_valley` 178) and the overworld table
    /// neither, so both spellings are special-cased —
    /// both accepted by name, and the Java name reported
    /// (hence `possible_java_names`) is canonical, never
    /// the alias.
    #[test]
    fn nether_alias_and_canonical_names_both_resolve_canonical_report() {
        use super::{BedrockBiomeSource, BIOME_HELL, BIOME_SOULSAND_VALLEY};
        assert_eq!((BIOME_HELL, BIOME_SOULSAND_VALLEY), (8, 178));
        for (alias, canonical, id) in [
            ("hell", "nether_wastes", BIOME_HELL),
            ("soulsand_valley", "soul_sand_valley", BIOME_SOULSAND_VALLEY),
            ("mushroom_island_shore", "mushroom_field_shore", 15),
        ] {
            for spelling in [
                alias.to_owned(),
                canonical.to_owned(),
                format!(":{alias}"),
                format!(":{canonical}"),
                format!("minecraft:{alias}"),
                format!("minecraft:{canonical}"),
            ] {
                assert_eq!(
                    bedrock_id_for_name(&spelling).unwrap(),
                    id,
                    "{spelling}"
                );
            }
            let reported = format!("minecraft:{canonical}");
            assert_eq!(java_name_for_id(id).as_deref(), Some(reported.as_str()));
            assert_eq!(
                BedrockBiomeSource::fixed(id)
                    .unwrap()
                    .possible_java_names(),
                vec![reported]
            );
        }
        let board = BedrockBiomeSource::checkerboard(
            vec![BIOME_HELL, BIOME_SOULSAND_VALLEY, 15, 15],
            0,
        )
        .unwrap();
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:soul_sand_valley".to_owned(),
                "minecraft:mushroom_field_shore".to_owned(),
            ]
        );
        assert_eq!(
            board.checkerboard_canonical_members().unwrap(),
            Some(vec![
                "minecraft:nether_wastes".to_owned(),
                "minecraft:soul_sand_valley".to_owned(),
                "minecraft:mushroom_field_shore".to_owned(),
                "minecraft:mushroom_field_shore".to_owned(),
            ])
        );
    }
}

/// Router field the End biome source reads its erosion from.
pub const END_EROSION_ROUTER_FIELD: &str = "erosion";

/// The density function [`end_erosion_sampler`] implements:
/// Horizon's graph decodes this name to `GraphNode::EndIslands`
/// and compiles it to `EndIslandSampler::new(seed)` — the same
/// construction, so direct and graph-compiled forms are one
/// field (pinned bitwise by test, both legacy modes).
pub const END_EROSION_FUNCTION: &str = "minecraft:end_outer_islands";

/// The one wrapper that may sit between the router slot and
/// [`END_EROSION_FUNCTION`] without changing any value:
/// Horizon's graph decodes it to `GraphNode::Cache`, compiled
/// to `CachingDensitySampler`, which returns its input's value
/// (memoised per position/context, never rescaled). Nesting
/// it, or interleaving it with holder references, stays
/// value-preserving for the same reason. The compiler's own
/// Y-slice optimisation is likewise value-preserving here
/// because the field is Y-independent. Bare `cache` decodes
/// to the same node (Horizon's decoder defaults the
/// namespace to `minecraft`).
pub const END_EROSION_CACHE_WRAPPER: &str = "minecraft:cache";

/// Whether `name`, as written in a density document, denotes
/// [`END_EROSION_FUNCTION`] after Horizon's identifier
/// normalisation: bare and empty-namespace spellings gain
/// the `minecraft:` namespace, any other namespace is a
/// different function however similar the path.
fn is_end_erosion_function(name: &str) -> bool {
    matches!(
        name,
        END_EROSION_FUNCTION | "end_outer_islands" | ":end_outer_islands"
    )
}

/// Whether a pinned vanilla `noise_settings/end` document in
/// this tree proves the router `erosion` slot is
/// [`END_EROSION_FUNCTION`] (bare or cache-wrapped). It does
/// not: no such document exists in-repo, so this stays
/// `false` and no caller may claim vanilla End biome
/// placement from [`end_erosion_sampler`] alone. Flipping it
/// requires that document (or an equivalent pinned source)
/// plus the integrator recording which [`EndErosionForm`]
/// vanilla actually declares.
pub const VANILLA_END_EROSION_IDENTITY_PROVEN: bool = false;

/// Exact value range of the end-island field: island height
/// clamps to -100..=80 and the sampler returns
/// `(height - 8) / 128`, i.e. -0.84375..=0.5625 (Horizon's
/// graph range for `EndIslands` agrees). All three biome
/// thresholds lie strictly inside it, so every outer biome
/// is reachable; a candidate field escaping this range is
/// not this function.
pub const END_EROSION_VALUE_RANGE: (f32, f32) = (-0.84375, 0.5625);

/// Declared form of a candidate End erosion slot, for the
/// integrator to record once a pinned vanilla document is
/// available, transcribed as written (bare names stay bare;
/// normalisation is the contract's job, not the
/// transcriber's). Recursive because a real document nests:
/// the router slot is typically a string reference to a
/// registered holder whose definition is itself
/// cache-wrapped. A borrowed tree cannot cycle, matching
/// Horizon's registry, which rejects cyclic references.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndErosionForm<'a> {
    /// Slot is the named function itself.
    Direct(&'a str),
    /// Slot is [`END_EROSION_CACHE_WRAPPER`] around the inner
    /// form (value-preserving; see that const).
    CacheWrapped(&'a EndErosionForm<'a>),
    /// Slot is a string reference to the registered holder
    /// `holder`, whose definition is `resolved`. The holder
    /// name is recorded for provenance and proves nothing:
    /// only `resolved` decides the contract.
    Reference {
        holder: &'a str,
        resolved: &'a EndErosionForm<'a>,
    },
    /// Anything else: final density, an overworld erosion
    /// noise, a scaled/shifted/clamped field, a constant,
    /// an interpolated/blended form. Payload is its type
    /// name as written.
    Other(&'a str),
}

impl EndErosionForm<'_> {
    /// Value contract: this form returns exactly
    /// [`end_erosion_sampler`]'s values at every position.
    /// True only for `end_outer_islands` (any spelling
    /// Horizon's decoder normalises to it) reached through
    /// cache wrappers and holder references alone — a cache
    /// or reference around anything else, and any `Other`
    /// form, fails, however plausible its name looks.
    /// Walked iteratively, not recursively: the form is a
    /// caller-transcribed tree whose nesting depth is not
    /// bounded by this lane, so a deeply cache/reference-
    /// wrapped slot must still answer `true`/`false`
    /// instead of overflowing the stack and aborting the
    /// process on a value-contract check.
    pub fn satisfies_value_contract(self) -> bool {
        let mut form = self;
        loop {
            match form {
                EndErosionForm::Direct(name) => {
                    return is_end_erosion_function(name);
                }
                EndErosionForm::CacheWrapped(inner) => form = *inner,
                EndErosionForm::Reference { resolved, .. } => {
                    form = *resolved;
                }
                EndErosionForm::Other(_) => return false,
            }
        }
    }

    /// Vanilla-identity contract: satisfying the value
    /// contract is necessary but not sufficient — until
    /// [`VANILLA_END_EROSION_IDENTITY_PROVEN`] flips on pinned
    /// evidence, no form may be claimed as vanilla's slot.
    pub fn vanilla_identity_proven(self) -> bool {
        VANILLA_END_EROSION_IDENTITY_PROVEN && self.satisfies_value_contract()
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod end_erosion_form_depth_tests {
    use super::EndErosionForm;

    /// A cache/reference chain far deeper than any call
    /// stack answers the contract instead of overflowing
    /// it (the walk is iterative). Leaked so building the
    /// borrowed chain needs no self-referential owner and
    /// dropping it cannot recurse either.
    #[test]
    fn deep_cache_reference_chain_answers_without_recursion() {
        let mut form: &'static EndErosionForm<'static> = Box::leak(Box::new(
            EndErosionForm::Direct("minecraft:end_outer_islands"),
        ));
        for _ in 0..100_000 {
            form = Box::leak(Box::new(EndErosionForm::CacheWrapped(form)));
            form = Box::leak(Box::new(EndErosionForm::Reference {
                holder: "minecraft:erosion",
                resolved: form,
            }));
        }
        assert!(form.satisfies_value_contract());
        assert!(!form.vanilla_identity_proven());

        let mut other: &'static EndErosionForm<'static> =
            Box::leak(Box::new(EndErosionForm::Other("minecraft:mul")));
        for _ in 0..100_000 {
            other = Box::leak(Box::new(EndErosionForm::CacheWrapped(other)));
        }
        assert!(!other.satisfies_value_contract());
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod end_biome_erosion_ulp_tests {
    use super::{
        end_biome_for_erosion, BedrockBiomeSource, BiomeSourceLaneError,
        EndBiome, SampleInputs, SamplerContext, END_EROSION_VALUE_RANGE,
    };

    // One ULP either side of each threshold: the mirror pin
    // against Horizon probes 0.250_001 / -0.062_501 /
    // -0.218_751, which would still pass if a threshold had
    // drifted by a few ULPs (or a `>`/`>=` had flipped in a
    // way only the exact value exposes). Pin the exact
    // boundary ownership Horizon declares: highlands is
    // strict (`> 0.25`), midlands inclusive
    // (`>= -0.0625`), islands strict (`< -0.21875`), so
    // each threshold value itself belongs to the arm below
    // highlands / above barrens / above islands resp.
    #[test]
    fn erosion_thresholds_own_their_exact_boundary_value() {
        fn up(v: f32) -> f32 {
            // Toward +inf: magnitude bits grow for positive
            // values, shrink for negative ones.
            if v >= 0.0 {
                f32::from_bits(v.to_bits() + 1)
            } else {
                f32::from_bits(v.to_bits() - 1)
            }
        }
        fn down(v: f32) -> f32 {
            if v > 0.0 {
                f32::from_bits(v.to_bits() - 1)
            } else {
                f32::from_bits(v.to_bits() + 1)
            }
        }
        // Highlands boundary: 0.25 itself is midlands.
        assert_eq!(end_biome_for_erosion(up(0.25)), EndBiome::Highlands);
        assert_eq!(end_biome_for_erosion(0.25), EndBiome::Midlands);
        assert_eq!(end_biome_for_erosion(down(0.25)), EndBiome::Midlands);
        // Midlands boundary: -0.0625 itself is midlands, one
        // ULP below drops to barrens (not islands).
        assert_eq!(end_biome_for_erosion(up(-0.0625)), EndBiome::Midlands);
        assert_eq!(end_biome_for_erosion(-0.0625), EndBiome::Midlands);
        assert_eq!(end_biome_for_erosion(down(-0.0625)), EndBiome::Barrens);
        // Islands boundary: -0.21875 itself is barrens, one
        // ULP below is islands.
        assert_eq!(end_biome_for_erosion(up(-0.21875)), EndBiome::Barrens);
        assert_eq!(end_biome_for_erosion(-0.21875), EndBiome::Barrens);
        assert_eq!(end_biome_for_erosion(down(-0.21875)), EndBiome::Islands);
        // Signed zero is midlands either way, and the exact
        // field-range endpoints take the outer arms.
        assert_eq!(end_biome_for_erosion(0.0), EndBiome::Midlands);
        assert_eq!(end_biome_for_erosion(-0.0), EndBiome::Midlands);
        assert_eq!(
            end_biome_for_erosion(END_EROSION_VALUE_RANGE.1),
            EndBiome::Highlands
        );
        assert_eq!(
            end_biome_for_erosion(END_EROSION_VALUE_RANGE.0),
            EndBiome::Islands
        );
    }

    // Exhaustive End-variant thresholds, through the real
    // production source (Horizon's `EndBiomeSource` via
    // `end_biome_quart`), not only the mirror above: the
    // coarse Horizon probes elsewhere (0.250_001 etc.)
    // would pass a threshold drifted by a few ULPs, and
    // the centre pins sample only named boundary chunks.
    // Two exhaustive axes:
    // (1) Erosion: the real end-island field only ever
    //     returns `(height - 8) / 128` for integer height
    //     -100..=80 (see `END_EROSION_VALUE_RANGE`), i.e.
    //     exactly 181 values. Pin every one through both
    //     the production source and the mirror, with the
    //     hard variant census Highlands 40 / Midlands 41 /
    //     Barrens 20 / Islands 80 (threshold heights
    //     41 / 0 / -20 / -21 respectively), so no arm can
    //     gain or lose a reachable value silently. Then
    //     the values the field cannot produce but a broken
    //     sampler could: ULP neighbours of all three
    //     thresholds and both range endpoints, signed
    //     zero, subnormals, MAX/MIN, both infinities and
    //     NaN payloads of both signs, each with its exact
    //     expected variant (NaN -> Barrens fall-through,
    //     +inf -> Highlands, -inf -> Islands), never
    //     Center: erosion alone cannot yield Center.
    // (2) Centre: every chunk (cx, cz) in -65..=65 on
    //     both axes (the full bounding square of the
    //     64-chunk circle plus one ring outside), at its
    //     first and last quart, with no erosion supplied:
    //     Center exactly when cx*cx + cz*cz <= 4096
    //     (12_853 chunks), MissingErosion otherwise --
    //     never a fabricated outer variant. Any circle
    //     approximation, axis mix-up, sign asymmetry, or
    //     quart->chunk flooring drift flips a cell here.
    #[test]
    fn end_variant_thresholds_exhaustive_production() {
        fn production(erosion: f32) -> EndBiome {
            let sampler =
                horizon_core::density::ConstantSampler(erosion);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            BedrockBiomeSource::end()
                .end_biome_quart([300, 16, 0], &mut inputs)
                .unwrap()
        }
        // (1a) Every reachable field value.
        let mut census = [0usize; 4]; // H, M, B, I
        for height in -100..=80i32 {
            let erosion = (height - 8) as f32 / 128.0;
            let expected = if height >= 41 {
                EndBiome::Highlands
            } else if height >= 0 {
                EndBiome::Midlands
            } else if height >= -20 {
                EndBiome::Barrens
            } else {
                EndBiome::Islands
            };
            assert_eq!(
                production(erosion),
                expected,
                "production height {height} erosion {erosion}"
            );
            assert_eq!(
                end_biome_for_erosion(erosion),
                expected,
                "mirror height {height} erosion {erosion}"
            );
            census[match expected {
                EndBiome::Highlands => 0,
                EndBiome::Midlands => 1,
                EndBiome::Barrens => 2,
                EndBiome::Islands => 3,
                EndBiome::Center => unreachable!(),
            }] += 1;
        }
        assert_eq!(census, [40, 41, 20, 80]);
        // (1b) Unreachable-but-possible sampler values,
        // exact variant each, production and mirror alike.
        fn up(v: f32) -> f32 {
            if v >= 0.0 {
                f32::from_bits(v.to_bits() + 1)
            } else {
                f32::from_bits(v.to_bits() - 1)
            }
        }
        fn down(v: f32) -> f32 {
            if v > 0.0 {
                f32::from_bits(v.to_bits() - 1)
            } else {
                f32::from_bits(v.to_bits() + 1)
            }
        }
        for (erosion, expected) in [
            (up(0.25), EndBiome::Highlands),
            (0.25, EndBiome::Midlands),
            (down(0.25), EndBiome::Midlands),
            (up(-0.0625), EndBiome::Midlands),
            (-0.0625, EndBiome::Midlands),
            (down(-0.0625), EndBiome::Barrens),
            (up(-0.21875), EndBiome::Barrens),
            (-0.21875, EndBiome::Barrens),
            (down(-0.21875), EndBiome::Islands),
            (up(END_EROSION_VALUE_RANGE.1), EndBiome::Highlands),
            (END_EROSION_VALUE_RANGE.1, EndBiome::Highlands),
            (down(END_EROSION_VALUE_RANGE.0), EndBiome::Islands),
            (END_EROSION_VALUE_RANGE.0, EndBiome::Islands),
            (0.0, EndBiome::Midlands),
            (-0.0, EndBiome::Midlands),
            (f32::from_bits(1), EndBiome::Midlands),
            (f32::from_bits(0x8000_0001), EndBiome::Midlands),
            (f32::MIN_POSITIVE, EndBiome::Midlands),
            (-f32::MIN_POSITIVE, EndBiome::Midlands),
            (f32::MAX, EndBiome::Highlands),
            (f32::MIN, EndBiome::Islands),
            (f32::INFINITY, EndBiome::Highlands),
            (f32::NEG_INFINITY, EndBiome::Islands),
            (f32::NAN, EndBiome::Barrens),
            (f32::from_bits(0x7fc0_0001), EndBiome::Barrens),
            (f32::from_bits(0xffc0_0001), EndBiome::Barrens),
        ] {
            assert_eq!(
                production(erosion),
                expected,
                "production erosion {erosion} bits {:#x}",
                erosion.to_bits()
            );
            assert_eq!(
                end_biome_for_erosion(erosion),
                expected,
                "mirror erosion {erosion} bits {:#x}",
                erosion.to_bits()
            );
            assert_ne!(expected, EndBiome::Center);
        }
        // (2) Exhaustive centre circle, first+last quart
        // of every chunk in the bounding square + 1 ring.
        let mut end = BedrockBiomeSource::end();
        let mut centre_chunks = 0usize;
        for cx in -65..=65i32 {
            for cz in -65..=65i32 {
                let inside = cx * cx + cz * cz <= 4096;
                centre_chunks += usize::from(inside);
                for quart in [
                    [cx * 4, 16, cz * 4],
                    [cx * 4 + 3, 16, cz * 4 + 3],
                ] {
                    let result = end.end_biome_quart(
                        quart,
                        &mut SampleInputs::none(),
                    );
                    if inside {
                        assert_eq!(
                            result.unwrap(),
                            EndBiome::Center,
                            "chunk {cx},{cz} quart {quart:?}"
                        );
                    } else {
                        assert!(
                            matches!(
                                result,
                                Err(BiomeSourceLaneError::MissingErosion)
                            ),
                            "chunk {cx},{cz} quart {quart:?}: {result:?}"
                        );
                    }
                }
            }
        }
        assert_eq!(centre_chunks, 12_853);
    }
}

/// The one position Horizon samples erosion at for quart cell
/// `quart` outside the central circle: the containing chunk's
/// centre block, at the input block Y (`quart[1] << 2`,
/// wrapping as Horizon wraps). Mirror of Horizon's
/// `EndBiomeSource::noise_biome`, pinned against it by a
/// recording-sampler test; the integrator hoists one sample
/// per chunk at this position instead of resampling per
/// column. Y is carried through even though the end-island
/// field ignores it, because a future proven slot form is
/// only known Y-independent once it is known to be this
/// function.
pub fn end_erosion_sample_position(quart: [i32; 3]) -> [i32; 3] {
    // Single owner: Horizon's `end_erosion_sample_position`; the former
    // local mirror body is deleted.
    horizon_end_erosion_sample_position(quart)
}

/// Outer-End biome for an erosion value, mirroring Horizon's
/// thresholds exactly (highlands `> 0.25`, midlands
/// `>= -0.0625`, islands `< -0.21875`, else barrens; NaN
/// fails every comparison and lands in barrens, as in
/// Horizon — the real field never produces NaN, see
/// [`END_EROSION_VALUE_RANGE`]). Diagnostics/classification
/// helper only: sampling still goes through Horizon's
/// `EndBiomeSource`, and a test pins this mirror against it
/// so the two cannot drift silently. Never returns
/// [`EndBiome::Center`] — the centre bypass is positional,
/// not a value threshold.
pub fn end_biome_for_erosion(value: f32) -> EndBiome {
    // Single owner: Horizon's `classify_end_erosion`; the former local
    // threshold mirror is deleted, this only maps to Bedrock's enum.
    match classify_end_erosion(value) {
        EndErosionBiome::Highlands => EndBiome::Highlands,
        EndErosionBiome::Midlands => EndBiome::Midlands,
        EndErosionBiome::Islands => EndBiome::Islands,
        EndErosionBiome::Barrens => EndBiome::Barrens,
    }
}

/// Minimum horizontal distance from the End origin at
/// which a chorus attempt may pass [`end_chorus_gate`]:
/// the outer-islands ring starts ~1000 blocks out, past
/// the ~1000-block void gap around the central island.
/// This is a fail-closed guard, not a vanilla placed-
/// feature rule (vanilla gates chorus on the
/// `end_highlands` biome alone): while the erosion
/// field's vanilla-slot identity is unproven
/// ([`VANILLA_END_EROSION_IDENTITY_PROVEN`] is `false`),
/// the radius keeps chorus off the central island even
/// if a variant is misclassified as highlands there.
pub(crate) const END_CHORUS_MIN_RADIUS: i64 = 1000;

/// Minimum column-top Y at which a chorus attempt may
/// pass [`end_chorus_gate`] (the plant itself sits at
/// `column_top + 1`). The production caller,
/// `dimensions::end_decorate`, passes its column top
/// (`top`) straight through, so this constant is the
/// live height boundary (`top >= 62`).
pub(crate) const END_CHORUS_MIN_COLUMN_TOP: i32 = 62;

/// Chorus placement gate for one End column, live via
/// [`end_chorus_gate_diagnostic`]: production
/// `dimensions::end_decorate` calls that diagnostic
/// form, `end_chorus_gate_diagnostic(&diagnostic, x, z,
/// top)`, for every chorus attempt, with the whole
/// per-column [`EndBiomeDiagnostic`] (via
/// `end_biome_diagnostic_for_seed`, never inferred
/// from Bedrock id 9, which cannot distinguish the
/// five variants); a diagnostic error skips the
/// attempt before the gate is reached, and no inline
/// radius/height proxy remains at the call site. The
/// diagnostic form delegates the variant / radius /
/// column-top conjuncts here. The
/// `chorus_gate_dimensions_call_site_pinned` test
/// below pins that wiring.
///
/// The variant must come from the real classification,
/// whose highlands arm is strict: vendored Horizon's
/// `EndBiomeSource::noise_biome`
/// (`crates/horizon-world/src/worldgen/biome_source.rs`)
/// and its mirror [`end_biome_for_erosion`] classify
/// highlands only for erosion `> 0.25`; erosion exactly
/// `0.25` is midlands and fails this gate. Do not
/// re-derive highlands here with `>= 0.25`, and do not
/// pass a variant inferred from Bedrock id 9.
///
/// Fail-closed on every input: `true` only for
/// `Some(EndBiome::Highlands)` — vanilla's chorus
/// biome — at horizontal radius `>=`
/// [`END_CHORUS_MIN_RADIUS`] (exactly 1000 passes) with
/// `column_top >=` [`END_CHORUS_MIN_COLUMN_TOP`].
/// `None` (variant unknown, e.g. only the collapsed
/// Bedrock id is at hand), every non-highlands variant,
/// radius `< 1000`, and a low column top all answer
/// `false`; nothing defaults to highlands and no
/// boundary is clamped or rounded in the caller's
/// favour. A hard-coded `None` would therefore place
/// no chorus at all, by design — the production
/// caller passes the whole real diagnostic to
/// [`end_chorus_gate_diagnostic`], which delegates
/// `Some(diagnostic.biome)` here.
///
/// Radius is compared in squared `i128`, so the
/// boundary is exact (no `hypot` rounding at
/// `r = 1000`) and extreme coordinates
/// (`i32::MIN` on both axes, whose squared sum
/// overflows `i64`) cannot wrap inside the gate.
pub(crate) fn end_chorus_gate(
    biome: Option<EndBiome>,
    x: i32,
    z: i32,
    column_top: i32,
) -> bool {
    if biome != Some(EndBiome::Highlands) {
        return false;
    }
    if column_top < END_CHORUS_MIN_COLUMN_TOP {
        return false;
    }
    let (x, z) = (i128::from(x), i128::from(z));
    let min_radius = i128::from(END_CHORUS_MIN_RADIUS);
    x * x + z * z >= min_radius * min_radius
}


/// Exclusive erosion threshold for chorus: the deciding
/// erosion sample must be finite and strictly greater
/// than this value. Exactly `0.25` is midlands in
/// Horizon's classification (see [`end_biome_for_erosion`]),
/// never highlands.
pub(crate) const END_CHORUS_MIN_EROSION_EXCLUSIVE: f32 = 0.25;

/// Chorus gate over the whole [`EndBiomeDiagnostic`]:
/// the erosion conjunct [`end_chorus_gate`] cannot see.
///
/// `end_chorus_gate` takes only the classified variant,
/// so a caller that discards `diagnostic.erosion` and
/// passes only `Some(variant)` would enforce highlands /
/// radius / top but not the erosion value that supposedly
/// produced the variant. That would leave the
/// conjunction fail-open for an inconsistent diagnostic: `Highlands` paired
/// with erosion `None`, exactly `0.25`, `NaN`, or
/// `+inf` (which Horizon's raw `> 0.25` arm classifies
/// as highlands; the real field is bounded by
/// [`END_EROSION_VALUE_RANGE`], so a non-finite sample
/// means a broken sampler, not a highlands column)
/// would pass at radius `>= 1000`, top `>= 62`.
///
/// This form is fail-closed on all three thresholds
/// conjunctively: `true` only for
/// `biome == Highlands` AND erosion `Some(e)` with
/// `e.is_finite() && e >`
/// [`END_CHORUS_MIN_EROSION_EXCLUSIVE`] AND horizontal
/// radius `>=` [`END_CHORUS_MIN_RADIUS`] AND
/// `column_top >=` [`END_CHORUS_MIN_COLUMN_TOP`]
/// (radius/top/variant delegated to [`end_chorus_gate`],
/// so the boundaries cannot drift apart). No conjunct
/// rescues another: a far, high column does not rescue
/// bad erosion, and good erosion does not rescue a
/// non-highlands variant, a radius inside 1000, or a
/// top below 62.
///
/// Production-wired: `dimensions::end_decorate` (via
/// `end_decorate_with_sampler`) calls
/// `end_chorus_gate_diagnostic(&diagnostic, x, z, top)`
/// for every chorus attempt, so this erosion conjunct
/// is live, not pinned here only; a diagnostic error
/// skips the attempt before this gate is reached. The
/// `chorus_gate_dimensions_call_site_pinned` test below
/// pins that call site.
pub(crate) fn end_chorus_gate_diagnostic(
    diagnostic: &EndBiomeDiagnostic,
    x: i32,
    z: i32,
    column_top: i32,
) -> bool {
    // Positive conjunct, fail-closed by construction:
    // only `Some(e)` with `e` finite and strictly
    // greater than the threshold passes. `None`, NaN
    // (any sign/payload), and both infinities match no
    // passing arm -- there is no negated comparison
    // for NaN to slip through.
    let erosion_passes = matches!(
        diagnostic.erosion,
        Some(erosion) if erosion.is_finite()
            && erosion
                > END_CHORUS_MIN_EROSION_EXCLUSIVE
    );
    if !erosion_passes {
        return false;
    }
    end_chorus_gate(Some(diagnostic.biome), x, z, column_top)
}

#[cfg(all(test, feature = "g1-tests"))]
mod end_chorus_gate_tests {
    use super::*;

    #[test]
    fn chorus_gate_dimensions_call_site_pinned() {
        // Source pin (no cargo needed to read it): the
        // diagnostic gate is production-called from
        // `dimensions::end_decorate`, exactly once, in
        // diagnostic -> fail-closed -> gate -> stamp
        // order, taking the whole real diagnostic.
        // Deleting, bypassing, hard-coding the variant,
        // discarding `diagnostic.erosion`, or reverting
        // to the variant-only gate at the call site
        // fails here even if this module's
        // own gate tests still pass. Needles are
        // `concat!`-built so neither this test nor the
        // mirror pin in dimensions.rs can satisfy them
        // from outside the bounded body.
        const DIMENSIONS: &str =
            include_str!("../dimensions.rs");
        let start = DIMENSIONS
            .find(concat!("fn end_", "decorate("))
            .expect("end_decorate definition");
        let rest = &DIMENSIONS[start..];
        let end = rest
            .find(concat!("// Dimension ", "structures"))
            .expect("section after end_decorate");
        let body = &rest[..end];
        let diagnostic = body
            .find(concat!(
                "end_biome_diagnostic_", "for_seed("))
            .expect("diagnostic call in end_decorate");
        let fail_closed = body
            .find(concat!("Err(_) => ", "continue"))
            .expect("diagnostic error fails closed");
        let gate_needle = concat!(
            "live48::biome_source::end_chorus_",
            "gate_diagnostic(");
        let gate = body
            .find(gate_needle)
            .expect("live48 chorus diagnostic gate call");
        assert_eq!(body.matches(gate_needle).count(), 1,
                   "exactly one diagnostic gate call");
        assert!(!body.contains(concat!(
            "live48::biome_source::end_chorus_",
            "gate(")),
            "no variant-only chorus gate call");
        assert!(body[gate..].starts_with(concat!(
            "live48::biome_source::end_chorus_",
            "gate_diagnostic(\n",
            "            &diagnostic, x, z, top)")),
            "gate takes &diagnostic, x, z, top");
        let stamp_needle = concat!("chorus_", "tree(overlay");
        let stamp = body
            .find(stamp_needle)
            .expect("chorus stamp in end_decorate");
        assert_eq!(body.matches(stamp_needle).count(), 1,
                   "exactly one chorus stamp call");
        assert!(diagnostic < fail_closed
                && fail_closed < gate && gate < stamp,
                "diagnostic -> fail-closed -> gate \
                 -> stamp order");
    }

    #[test]
    fn chorus_gate_constants_are_the_proxy_boundaries() {
        // The gate owns the live dimensions boundaries:
        // pin the numbers so a silent edit to either
        // constant is a test failure, not a silent
        // generation change.
        assert_eq!(END_CHORUS_MIN_RADIUS, 1000);
        assert_eq!(END_CHORUS_MIN_COLUMN_TOP, 62);
    }

    #[test]
    fn chorus_gate_passes_only_highlands_at_or_past_1000() {
        let highlands = Some(EndBiome::Highlands);
        // Exactly r = 1000 passes on every axis/diagonal:
        // the boundary is inclusive, matching the inline
        // proxy's `hypot(x, z) < 1000.0` rejection.
        for (x, z) in [
            (1000, 0),
            (-1000, 0),
            (0, 1000),
            (0, -1000),
            (600, 800),
            (-600, -800),
        ] {
            assert!(
                end_chorus_gate(highlands, x, z, 62),
                "r=1000 at ({x}, {z}) must pass"
            );
        }
        // Just inside fails, including the diagonal whose
        // radius (~999.85) a rounded/approximate gate
        // could wave through; just outside passes.
        for (x, z) in [(999, 0), (0, -999), (707, 707), (0, 0)] {
            assert!(
                !end_chorus_gate(highlands, x, z, 100),
                "r<1000 at ({x}, {z}) must fail closed"
            );
        }
        assert!(end_chorus_gate(highlands, 708, 708, 62));
        assert!(end_chorus_gate(highlands, 5000, -5000, 62));

        // Every other variant fails at any radius/height:
        // chorus is a highlands feature, and a far, high
        // midlands/barrens/islands/centre column is not a
        // substitute (the inline proxy's known overreach).
        for biome in EndBiome::ALL {
            if biome == EndBiome::Highlands {
                continue;
            }
            assert!(
                !end_chorus_gate(Some(biome), 5000, 0, 100),
                "{biome:?} must not pass the chorus gate"
            );
        }
        // Unknown variant (only collapsed Bedrock id 9 at
        // hand) fails closed, never defaults to highlands.
        assert!(!end_chorus_gate(None, 5000, 0, 100));
    }

    #[test]
    fn chorus_gate_negative_quadrant_radius_pinned() {
        // Radius is sign-symmetric: the negative quadrant
        // (x < 0, z < 0) obeys the same inclusive r = 1000
        // boundary as every other quadrant. A gate that
        // dropped a sign, compared a signed sum, or cast
        // to unsigned before squaring would wave the
        // just-inside points through or refuse the exact
        // boundary here while still passing the
        // positive-quadrant pins above.
        let highlands = Some(EndBiome::Highlands);
        // Exactly r = 1000 passes in the negative quadrant.
        for (x, z) in [(-600, -800), (-800, -600)] {
            assert!(
                end_chorus_gate(highlands, x, z, 62),
                "r=1000 at ({x}, {z}) must pass"
            );
        }
        // Just inside fails: (-707, -707) is r ~= 999.85,
        // (-600, -799) and (-799, -600) are r ~= 999.20.
        for (x, z) in
            [(-707, -707), (-600, -799), (-799, -600), (-1, -1)]
        {
            assert!(
                !end_chorus_gate(highlands, x, z, 100),
                "r<1000 at ({x}, {z}) must fail closed"
            );
        }
        // Just outside passes, as does the far field; the
        // height boundary still applies in this quadrant.
        assert!(end_chorus_gate(highlands, -708, -708, 62));
        assert!(end_chorus_gate(highlands, -601, -800, 62));
        assert!(end_chorus_gate(highlands, -5000, -5000, 62));
        assert!(!end_chorus_gate(highlands, -1000, -1000, 61));
        // Unknown variant fails closed here too.
        assert!(!end_chorus_gate(None, -5000, -5000, 100));
    }

    #[test]
    fn chorus_gate_height_boundary_and_extreme_coordinates() {
        let highlands = Some(EndBiome::Highlands);
        // Height boundary is inclusive at 62, closed
        // below it, however far out the column is.
        assert!(end_chorus_gate(highlands, 2000, 0, 62));
        assert!(!end_chorus_gate(highlands, 2000, 0, 61));
        assert!(!end_chorus_gate(highlands, 2000, 0, i32::MIN));
        // Extreme coordinates must not overflow/wrap the
        // squared radius back inside the gate (i32::MIN
        // on both axes overflows an i64 squared sum).
        assert!(end_chorus_gate(highlands, i32::MIN, i32::MIN, 62));
        assert!(end_chorus_gate(highlands, i32::MAX, 0, 62));
        assert!(!end_chorus_gate(None, i32::MIN, i32::MIN, 62));
    }

    #[test]
    fn chorus_gate_follows_strict_variant_thresholds() {
        // In-repo authority: vendored Horizon
        // `EndBiomeSource::noise_biome` (mirrored by
        // `end_biome_for_erosion`) is highlands iff
        // erosion > 0.25, midlands iff >= -0.0625,
        // islands iff < -0.21875, else barrens. Feed the
        // classified variant (never Bedrock id 9) to the
        // gate at the inclusive radius/height boundary:
        // only the strict-highlands side may pass, so a
        // `>= 0.25` re-derivation fails here.
        let just_above_highlands = f32::from_bits(0.25f32.to_bits() + 1);
        let cases = [
            (0.5625, EndBiome::Highlands, true),
            (just_above_highlands, EndBiome::Highlands, true),
            (0.25, EndBiome::Midlands, false),
            (-0.0625, EndBiome::Midlands, false),
            (
                f32::from_bits((-0.0625f32).to_bits() + 1),
                EndBiome::Barrens,
                false,
            ),
            (-0.21875, EndBiome::Barrens, false),
            (
                f32::from_bits((-0.21875f32).to_bits() + 1),
                EndBiome::Islands,
                false,
            ),
            (-0.84375, EndBiome::Islands, false),
            (f32::NAN, EndBiome::Barrens, false),
        ];
        for (erosion, variant, passes) in cases {
            assert_eq!(
                end_biome_for_erosion(erosion),
                variant,
                "erosion {erosion}"
            );
            assert_eq!(
                end_chorus_gate(Some(variant), 1000, 0, 62),
                passes,
                "erosion {erosion} variant {variant:?}"
            );
        }
    }

    #[test]
    fn five_end_variants_collapse_to_id_9_diagnostic_preserved() {
        // Bedrock has only `the_end` (9): every Java
        // variant collapses to that wire id, while the
        // diagnostic/report keep the variant (and the
        // deciding erosion sample) the gate needs.
        // Centre is positional (no erosion sample); the
        // outer representatives sit in their threshold
        // arms, with midlands on the strict boundary.
        let cases = [
            (EndBiome::Center, None),
            (EndBiome::Highlands, Some(0.3)),
            (EndBiome::Midlands, Some(0.25)),
            (EndBiome::Islands, Some(-0.3)),
            (EndBiome::Barrens, Some(-0.1)),
        ];
        assert_eq!(cases.len(), 5);
        assert_eq!(cases.len(), EndBiome::ALL.len());
        let mut diagnostics = Vec::new();
        let mut reports = Vec::new();
        for (variant, erosion) in cases {
            assert!(EndBiome::ALL.contains(&variant));
            if let Some(value) = erosion {
                assert_eq!(end_biome_for_erosion(value), variant);
            }
            assert_eq!(variant.bedrock_id(), 9);
            assert_eq!(variant.bedrock_id(), BIOME_THE_END);

            let diagnostic = EndBiomeDiagnostic {
                biome: variant,
                quart: [250, 16, 0],
                erosion,
                erosion_position: erosion.map(|_| [1000, 64, 8]),
                erosion_samples: usize::from(erosion.is_some()),
            };
            assert_eq!(diagnostic.biome, variant);
            assert_eq!(
                diagnostic.erosion.map(f32::to_bits),
                erosion.map(f32::to_bits)
            );
            assert_eq!(diagnostic.bedrock_id(), 9);

            let report = BiomeSampleReport {
                bedrock_id: diagnostic.bedrock_id(),
                end_variant: Some(diagnostic.biome),
            };
            assert_eq!(report.bedrock_id, 9);
            assert_eq!(report.end_variant, Some(variant));

            // Same collapsed id, different gate answer:
            // only the preserved highlands variant passes.
            assert_eq!(
                end_chorus_gate(report.end_variant, 1000, 0, 62),
                variant == EndBiome::Highlands,
                "{variant:?}"
            );
            diagnostics.push(diagnostic);
            reports.push(report);
        }
        // The collapse is wire-only: all five diagnostics
        // and reports answer bedrock id 9, yet stay pairwise
        // distinct (variant and Java name included), so no
        // two End variants are interchangeable before the
        // explicit bedrock_id() reduction.
        assert_eq!(diagnostics.len(), 5);
        assert_eq!(reports.len(), 5);
        assert!(diagnostics.iter().all(|d| d.bedrock_id() == 9));
        assert!(reports.iter().all(|r| r.bedrock_id == 9));
        for (i, a) in diagnostics.iter().enumerate() {
            for b in &diagnostics[i + 1..] {
                assert_ne!(a, b);
                assert_ne!(a.biome, b.biome);
                assert_ne!(a.biome.java_name(), b.biome.java_name());
            }
        }
        for (i, a) in reports.iter().enumerate() {
            for b in &reports[i + 1..] {
                assert_ne!(a, b);
                assert_ne!(a.end_variant, b.end_variant);
            }
        }
        let distinct_diagnostics: std::collections::HashSet<_> =
            diagnostics.iter().copied().collect();
        assert_eq!(distinct_diagnostics.len(), 5);
        let distinct_variants: std::collections::HashSet<_> =
            diagnostics.iter().map(|d| d.biome).collect();
        assert_eq!(distinct_variants.len(), 5);
        // This gate proves neither vanilla identity nor
        // transcribed offsets; those flags stay down.
        // The overworld arm is live in Gen.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(BedrockBiomeSource::OVERWORLD_ARM_IS_LIVE);
        assert!(BedrockBiomeSource::overworld_arm_is_live());
    }

    #[test]
    fn diagnostic_errors_and_strict_threshold_fail_gate_closed() {
        // The whole chain, not its pieces: a diagnostic
        // error yields no variant, so the gate must fail
        // closed however far out / high the column is --
        // and the variant feeding the gate comes from the
        // real diagnostic, whose highlands arm is strict
        // (erosion > 0.25; exactly 0.25 is midlands).
        // Quart 300 is outside the centre circle (chunk
        // 75), so erosion decides; the gate coordinates
        // below are the inclusive radius/top boundaries
        // (1000 / 62) themselves.
        let quart = [300, 16, 0];
        let gate_of = |result: Result<
            EndBiomeDiagnostic,
            BiomeSourceLaneError,
        >,
                       x: i32,
                       top: i32| {
            end_chorus_gate(
                result.ok().map(|diagnostic| diagnostic.biome),
                x,
                0,
                top,
            )
        };

        // Missing erosion outside the centre: typed
        // refusal, never a fabricated highlands variant.
        let missing = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart(quart, &mut SampleInputs::none());
        assert!(matches!(
            missing,
            Err(BiomeSourceLaneError::MissingErosion)
        ));
        assert!(!gate_of(missing, 1000, 62));
        assert!(!gate_of(
            BedrockBiomeSource::end().end_biome_diagnostic_quart(
                quart,
                &mut SampleInputs::none(),
            ),
            5000,
            100,
        ));

        // Non-End source: typed refusal, same closed gate.
        let not_end = BedrockBiomeSource::fixed(BIOME_THE_END)
            .unwrap()
            .end_biome_diagnostic_quart(quart, &mut SampleInputs::none());
        assert!(matches!(
            not_end,
            Err(BiomeSourceLaneError::NotEndSource)
        ));
        assert!(!gate_of(not_end, 1000, 62));

        // Failing sampler: `Sample(..)`, not relabelled
        // `MissingErosion`, and still no variant to pass.
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&failing, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let failed = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart(quart, &mut inputs);
        assert!(matches!(
            failed,
            Err(BiomeSourceLaneError::Sample(
                SampleError::SurfaceSearchOverflow
            ))
        ));
        assert!(!gate_of(failed, 1000, 62));

        // Strict threshold through the real diagnostic:
        // exactly 0.25 is midlands and fails at the
        // inclusive radius/height boundary; one ULP above
        // is highlands and passes there, but still fails
        // one block inside the radius or one below top.
        for (erosion, variant, passes) in [
            (0.25, EndBiome::Midlands, false),
            (
                f32::from_bits(0.25f32.to_bits() + 1),
                EndBiome::Highlands,
                true,
            ),
        ] {
            let sampler =
                horizon_core::density::ConstantSampler(erosion);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            let diagnostic = BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(quart, &mut inputs)
                .unwrap();
            assert_eq!(diagnostic.biome, variant, "erosion {erosion}");
            assert_eq!(
                diagnostic.erosion.map(f32::to_bits),
                Some(erosion.to_bits())
            );
            assert_eq!(
                end_chorus_gate(Some(diagnostic.biome), 1000, 0, 62),
                passes,
                "erosion {erosion}"
            );
            assert!(!end_chorus_gate(
                Some(diagnostic.biome),
                999,
                0,
                62
            ));
            assert!(!end_chorus_gate(
                Some(diagnostic.biome),
                1000,
                0,
                61
            ));
        }

        // None of this proves the vanilla erosion slot.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn chorus_gate_triple_boundary_is_conjunctive() {
        // All three thresholds at once, not pairwise: the
        // strict erosion arm (one ULP above 0.25 is
        // highlands; exactly 0.25 is midlands) AND radius
        // >= 1000 AND column top >= 62. Dropping any one
        // conjunct -- or softening erosion to >= 0.25 --
        // flips a cell below. Extreme top must not wrap
        // the gate open or shut either.
        let highlands = Some(end_biome_for_erosion(
            f32::from_bits(0.25f32.to_bits() + 1),
        ));
        assert_eq!(highlands, Some(EndBiome::Highlands));
        for (x, z, top, passes) in [
            (1000, 0, 62, true),
            (600, 800, 62, true),
            (1000, 0, i32::MAX, true),
            (999, 0, 62, false),
            (600, 799, 62, false),
            (1000, 0, 61, false),
            (600, 800, 61, false),
            (999, 0, 61, false),
            (0, 0, i32::MAX, false),
        ] {
            assert_eq!(
                end_chorus_gate(highlands, x, z, top),
                passes,
                "({x}, {z}, top {top})"
            );
        }
        // Exactly 0.25 and unknown variant fail closed at
        // every radius/top, however extreme.
        let midlands = Some(end_biome_for_erosion(0.25));
        assert_eq!(midlands, Some(EndBiome::Midlands));
        for biome in [midlands, None] {
            assert!(!end_chorus_gate(biome, 5000, 0, i32::MAX));
            assert!(!end_chorus_gate(
                biome,
                i32::MIN,
                i32::MIN,
                i32::MAX
            ));
        }
        // The conjunction proves no vanilla identity.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn chorus_gate_diagnostic_erosion_conjunct_fail_closed() {
        // The erosion conjunct itself, not only the
        // variant it usually produces: erosion > 0.25
        // (finite, strict) AND radius >= 1000 AND
        // column_top >= 62 AND highlands, conjunctively.
        // An inconsistent diagnostic -- Highlands paired
        // with None / exactly 0.25 / NaN / +inf erosion,
        // which the variant-only gate cannot distinguish
        // from a real highlands column -- must fail
        // closed however far out and high it sits, and
        // good erosion must not rescue a wrong variant,
        // an inside radius, or a low top.
        assert_eq!(END_CHORUS_MIN_EROSION_EXCLUSIVE, 0.25);
        let diagnostic = |biome, erosion| EndBiomeDiagnostic {
            biome,
            quart: [250, 16, 0],
            erosion,
            erosion_position: erosion.map(|_| [1000, 64, 8]),
            erosion_samples: usize::from(erosion.is_some()),
        };
        let just_above =
            f32::from_bits(0.25f32.to_bits() + 1);
        let just_below =
            f32::from_bits(0.25f32.to_bits() - 1);
        let erosions = [
            (None, false),
            (Some(0.25), false),
            (Some(just_below), false),
            (Some(just_above), true),
            (Some(0.5625), true),
            (Some(f32::NAN), false),
            // Negative NaN with a payload: still NaN,
            // still closed (no sign/payload rescue).
            (Some(f32::from_bits(0xffc0_0001)), false),
            (Some(f32::INFINITY), false),
            (Some(f32::NEG_INFINITY), false),
            (Some(0.0), false),
            (Some(-0.0), false),
        ];
        let positions = [
            ((1000, 0, 62), true),
            ((600, 800, 62), true),
            ((999, 0, 62), false),
            ((600, 799, 62), false),
            ((1000, 0, 61), false),
            ((0, 0, i32::MAX), false),
        ];
        for biome in EndBiome::ALL {
            for (erosion, erosion_passes) in erosions {
                for ((x, z, top), position_passes)
                    in positions
                {
                    assert_eq!(
                        end_chorus_gate_diagnostic(
                            &diagnostic(biome, erosion),
                            x,
                            z,
                            top,
                        ),
                        biome == EndBiome::Highlands
                            && erosion_passes
                            && position_passes,
                        "{biome:?} erosion {erosion:?} \
                         at ({x}, {z}, top {top})"
                    );
                }
                // Far/high rescues nothing: bad erosion
                // and wrong variants stay closed at
                // extreme radius and top.
                assert_eq!(
                    end_chorus_gate_diagnostic(
                        &diagnostic(biome, erosion),
                        5000,
                        -5000,
                        i32::MAX,
                    ),
                    biome == EndBiome::Highlands
                        && erosion_passes,
                    "{biome:?} erosion {erosion:?} far/high"
                );
            }
        }
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn chorus_gate_diagnostic_triple_boundary_is_conjunctive() {
        // The three numeric thresholds simultaneously at
        // their exact boundaries, on the diagnostic gate
        // (the only form that sees erosion): erosion one
        // ULP above the exclusive 0.25 AND radius exactly
        // 1000 AND column top exactly 62 passes; flipping
        // any single conjunct to just-failing while the
        // other two stay on the boundary fails, and
        // extreme values on the other two never rescue a
        // failing one (no compensation across conjuncts).
        assert_eq!(END_CHORUS_MIN_EROSION_EXCLUSIVE, 0.25);
        assert_eq!(END_CHORUS_MIN_RADIUS, 1000);
        assert_eq!(END_CHORUS_MIN_COLUMN_TOP, 62);
        let just_above = f32::from_bits(
            END_CHORUS_MIN_EROSION_EXCLUSIVE.to_bits() + 1);
        let just_below = f32::from_bits(
            END_CHORUS_MIN_EROSION_EXCLUSIVE.to_bits() - 1);
        let diagnostic = |erosion| EndBiomeDiagnostic {
            biome: EndBiome::Highlands,
            quart: [250, 16, 0],
            erosion,
            erosion_position: erosion.map(|_| [1000, 64, 8]),
            erosion_samples: usize::from(erosion.is_some()),
        };
        // Exact triple boundary passes, axis and diagonal.
        assert!(end_chorus_gate_diagnostic(
            &diagnostic(Some(just_above)), 1000, 0, 62));
        assert!(end_chorus_gate_diagnostic(
            &diagnostic(Some(just_above)), 600, 800, 62));
        // Erosion just-failing (or absent/non-finite) at
        // exact radius/top: closed.
        for erosion in [
            None,
            Some(END_CHORUS_MIN_EROSION_EXCLUSIVE),
            Some(just_below),
            Some(f32::NAN),
            Some(f32::INFINITY),
        ] {
            assert!(
                !end_chorus_gate_diagnostic(
                    &diagnostic(erosion), 600, 800, 62),
                "erosion {erosion:?} at r=1000, top=62"
            );
        }
        // Radius just inside at exact erosion/top: closed
        // (600^2+799^2 and 707^2+707^2 are both < 1000^2).
        for (x, z) in [(999, 0), (600, 799), (707, 707)] {
            assert!(
                !end_chorus_gate_diagnostic(
                    &diagnostic(Some(just_above)), x, z, 62),
                "({x}, {z}) inside r=1000"
            );
        }
        // Top just below at exact erosion/radius: closed.
        assert!(!end_chorus_gate_diagnostic(
            &diagnostic(Some(just_above)), 600, 800, 61));
        // No compensation: extremes on two conjuncts do
        // not rescue the third, and the variant conjunct
        // is not rescued by the triple boundary either.
        assert!(!end_chorus_gate_diagnostic(
            &diagnostic(Some(0.25)),
            i32::MAX, i32::MAX, i32::MAX));
        assert!(!end_chorus_gate_diagnostic(
            &diagnostic(Some(f32::MAX)), 999, 0, i32::MAX));
        assert!(!end_chorus_gate_diagnostic(
            &diagnostic(Some(f32::MAX)), i32::MAX, 0, 61));
        let midlands = EndBiomeDiagnostic {
            biome: EndBiome::Midlands,
            ..diagnostic(Some(just_above))
        };
        assert!(!end_chorus_gate_diagnostic(
            &midlands, 600, 800, 62));
        // All-extreme passing sanity: no overflow wrap.
        assert!(end_chorus_gate_diagnostic(
            &diagnostic(Some(f32::MAX)),
            i32::MAX, 0, i32::MAX));
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn chorus_gate_exact_lattice_boundary_and_symmetry() {
        // Exact Euclidean lattice boundary, not a
        // Chebyshev/Manhattan/`hypot`-rounded proxy:
        // 280^2+960^2 == 1000^2 passes, one step inside
        // on either axis fails, and (999, 45) passes
        // (999^2+45^2 == 1_000_026) while (999, 44)
        // fails (999_937) -- a per-axis `>= 1000` or
        // rounded-radius gate flips those cells. Every
        // cell is invariant under axis swap and sign
        // flips, so a quadrant-asymmetric gate fails.
        // The single production caller is also pinned
        // file-wide, not only inside `end_decorate`:
        // a second gate call elsewhere in dimensions.rs
        // (a bypass stamp path) fails here; the needle
        // is `concat!`-built so test sources, which
        // split it, cannot satisfy the count.
        const DIMENSIONS: &str =
            include_str!("../dimensions.rs");
        assert_eq!(
            DIMENSIONS
                .matches(concat!(
                    "live48::biome_source::end_chorus_",
                    "gate_diagnostic("))
                .count(),
            1,
            "exactly one chorus gate call in dimensions.rs"
        );
        let highlands = Some(EndBiome::Highlands);
        for (x, z, passes) in [
            (280, 960, true),
            (280, 959, false),
            (279, 960, false),
            (281, 960, true),
            (999, 44, false),
            (999, 45, true),
            (707, 708, true),
            (1000, 1, true),
        ] {
            for (x, z) in
                [(x, z), (z, x), (-x, z), (x, -z), (-x, -z)]
            {
                assert_eq!(
                    end_chorus_gate(highlands, x, z, 62),
                    passes,
                    "({x}, {z})"
                );
                // Symmetry never rescues a wrong or
                // unknown variant, even outside radius.
                assert!(!end_chorus_gate(
                    Some(EndBiome::Midlands), x, z, 62));
                assert!(!end_chorus_gate(None, x, z, 62));
            }
        }
        // Height conjunct at the exact lattice boundary:
        // 61 closed, 62 and above open, no wrap at MAX.
        assert!(!end_chorus_gate(highlands, 280, 960, 61));
        assert!(end_chorus_gate(highlands, 280, 960, 62));
        assert!(end_chorus_gate(
            highlands, 280, 960, i32::MAX));
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn highlands_strict_threshold_agrees_across_classifier_and_gates_all_variants() {
        // One invariant tying the three surfaces together,
        // swept rather than spot-checked: the classifier's
        // highlands arm is strict (`> 0.25`, so exactly
        // 0.25 and every NaN are not highlands, while the
        // raw mirror still calls +inf highlands), the
        // diagnostic gate additionally fails closed on
        // non-finite/absent erosion, and no non-highlands
        // variant (or unknown variant) passes either gate
        // at the inclusive radius/top boundary whatever
        // erosion is paired with it. Softening any surface
        // to `>= 0.25`, dropping `is_finite`, or defaulting
        // an unknown/wrong variant to highlands flips a
        // cell in the sweep.
        assert_eq!(END_CHORUS_MIN_EROSION_EXCLUSIVE, 0.25);
        assert_eq!(END_CHORUS_MIN_RADIUS, 1000);
        assert_eq!(END_CHORUS_MIN_COLUMN_TOP, 62);
        assert_eq!(
            END_EROSION_VALUE_RANGE,
            (-0.84375, 0.5625)
        );
        // The swept variant set itself, in order: a
        // dropped/renamed variant cannot shrink the sweep.
        assert_eq!(
            EndBiome::ALL,
            [
                EndBiome::Center,
                EndBiome::Highlands,
                EndBiome::Midlands,
                EndBiome::Islands,
                EndBiome::Barrens,
            ]
        );
        let mut erosions: Vec<f32> = (-256..=256)
            .map(|i| i as f32 / 256.0)
            .collect();
        // The sweep already hits all three thresholds
        // exactly (64/256, -16/256, -56/256); add their
        // ULP neighbours and the non-finite/subnormal
        // fail-closed cases.
        for threshold in [0.25f32, -0.0625, -0.21875] {
            erosions.push(f32::from_bits(threshold.to_bits() + 1));
            erosions.push(f32::from_bits(threshold.to_bits() - 1));
        }
        erosions.extend([
            END_EROSION_VALUE_RANGE.0,
            END_EROSION_VALUE_RANGE.1,
            f32::MIN_POSITIVE,
            -f32::MIN_POSITIVE,
            f32::from_bits(1),
            f32::from_bits(0x8000_0001),
            f32::MAX,
            f32::MIN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            f32::from_bits(0xffc0_0001),
        ]);
        let diagnostic = |biome, erosion| EndBiomeDiagnostic {
            biome,
            quart: [250, 16, 0],
            erosion,
            erosion_position: erosion.map(|_| [1000, 64, 8]),
            erosion_samples: usize::from(erosion.is_some()),
        };
        for erosion in erosions {
            let classified = end_biome_for_erosion(erosion);
            assert_eq!(
                classified == EndBiome::Highlands,
                erosion > END_CHORUS_MIN_EROSION_EXCLUSIVE,
                "classifier strictness at erosion {erosion}"
            );
            // Full variant across the sweep, not only the
            // highlands bit: midlands inclusive at
            // -0.0625, islands strict below -0.21875,
            // barrens otherwise (every NaN included);
            // erosion alone never yields Center, which
            // is positional. A threshold drift in any
            // arm flips a swept cell.
            let expected = if erosion > 0.25 {
                EndBiome::Highlands
            } else if erosion >= -0.0625 {
                EndBiome::Midlands
            } else if erosion < -0.21875 {
                EndBiome::Islands
            } else {
                EndBiome::Barrens
            };
            assert_eq!(
                classified, expected,
                "variant at erosion {erosion}"
            );
            assert_ne!(classified, EndBiome::Center);
            let erosion_passes = erosion.is_finite()
                && erosion > END_CHORUS_MIN_EROSION_EXCLUSIVE;
            // The honestly classified diagnostic passes
            // exactly on finite strict-highlands erosion:
            // +inf classifies highlands yet fails closed.
            assert_eq!(
                end_chorus_gate_diagnostic(
                    &diagnostic(classified, Some(erosion)),
                    1000,
                    0,
                    62,
                ),
                erosion_passes,
                "classified diagnostic at erosion {erosion}"
            );
            for variant in EndBiome::ALL {
                assert_eq!(
                    end_chorus_gate_diagnostic(
                        &diagnostic(variant, Some(erosion)),
                        1000,
                        0,
                        62,
                    ),
                    variant == EndBiome::Highlands
                        && erosion_passes,
                    "{variant:?} at erosion {erosion}"
                );
                // Absent erosion rescues no variant, and
                // the variant-only gate admits highlands
                // alone (never an unknown variant).
                assert!(!end_chorus_gate_diagnostic(
                    &diagnostic(variant, None),
                    1000,
                    0,
                    62,
                ));
                assert_eq!(
                    end_chorus_gate(Some(variant), 1000, 0, 62),
                    variant == EndBiome::Highlands,
                    "variant gate {variant:?}"
                );
                // No conjunct rescues another anywhere in
                // the sweep: passing erosion + highlands
                // still fail one block inside the radius
                // and one below the column top, on both
                // gate forms, for every variant.
                for (x, top) in [(999, 62), (1000, 61)] {
                    assert!(
                        !end_chorus_gate_diagnostic(
                            &diagnostic(
                                variant,
                                Some(erosion),
                            ),
                            x,
                            0,
                            top,
                        ),
                        "diagnostic gate {variant:?} \
                         erosion {erosion} x {x} top {top}"
                    );
                    assert!(
                        !end_chorus_gate(
                            Some(variant),
                            x,
                            0,
                            top,
                        ),
                        "variant gate {variant:?} \
                         x {x} top {top}"
                    );
                }
            }
            assert!(!end_chorus_gate(None, 1000, 0, 62));
        }
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn chorus_thresholds_strict_over_full_ulp_windows() {
        // Exhaustive bit windows, not +-1 ULP spot checks
        // or a 1/256 sweep: every f32 bit pattern within
        // 8192 ULPs either side of each threshold. An
        // epsilon-tolerant, rounded (e.g. to 2-3 decimal
        // places), or `>=`-softened comparison flips
        // thousands of cells / the exact counts below,
        // even though it would pass a +-1 ULP pin if its
        // epsilon were smaller than the sampled step.
        // Sign-magnitude note: above a positive threshold
        // bits+offset is the greater value; above a
        // negative threshold bits+offset is the more
        // negative value, so the inclusive/strict sides
        // swap in offset terms -- pinned as counts.
        assert_eq!(
            END_CHORUS_MIN_EROSION_EXCLUSIVE.to_bits(),
            0.25f32.to_bits()
        );
        assert_eq!(END_CHORUS_MIN_RADIUS, 1000);
        assert_eq!(END_CHORUS_MIN_COLUMN_TOP, 62);
        const WINDOW: i32 = 8192;
        // (threshold, variant at/below in value terms,
        // variant above, count of the first over window)
        // 0.25: Midlands up to and including it (8193),
        // Highlands strictly above (8192).
        // -0.0625: Midlands at and above it; in bits
        // that is offset <= 0 (8193), Barrens below.
        // -0.21875: Barrens at and above it (offset
        // <= 0, 8193), Islands strictly below (8192).
        for (threshold, at_or_below, above, first_count) in [
            (0.25f32, EndBiome::Midlands, EndBiome::Highlands, 8193usize),
            (-0.0625, EndBiome::Barrens, EndBiome::Midlands, 8192),
            (-0.21875, EndBiome::Islands, EndBiome::Barrens, 8192),
        ] {
            let mut counts = [0usize; 2];
            for offset in -WINDOW..=WINDOW {
                let erosion = f32::from_bits(
                    threshold.to_bits().wrapping_add(offset as u32),
                );
                assert!(erosion.is_finite(), "{erosion}");
                let expected = if erosion > threshold {
                    above
                } else if erosion < threshold {
                    at_or_below
                } else if threshold == 0.25 {
                    EndBiome::Midlands
                } else if threshold == -0.0625 {
                    EndBiome::Midlands
                } else {
                    EndBiome::Barrens
                };
                assert_eq!(
                    end_biome_for_erosion(erosion),
                    expected,
                    "threshold {threshold} offset {offset} \
                     erosion {erosion}"
                );
                counts[usize::from(expected == above)] += 1;
            }
            assert_eq!(counts[0], first_count, "{threshold}");
            assert_eq!(
                counts[1],
                (2 * WINDOW + 1) as usize - first_count,
                "{threshold}"
            );
        }
        // Chorus gate over the whole 0.25 window: at the
        // exact radius/top boundary (both quadrants)
        // only Highlands with offset > 0 passes -- exactly
        // 8192 of 16385 erosions -- and just-inside
        // radius or just-below top closes every cell,
        // passing erosion included.
        let mut passes = 0usize;
        for offset in -WINDOW..=WINDOW {
            let erosion = f32::from_bits(
                END_CHORUS_MIN_EROSION_EXCLUSIVE
                    .to_bits()
                    .wrapping_add(offset as u32),
            );
            for variant in EndBiome::ALL {
                let diagnostic = EndBiomeDiagnostic {
                    biome: variant,
                    quart: [250, 16, 0],
                    erosion: Some(erosion),
                    erosion_position: Some([1000, 64, 8]),
                    erosion_samples: 1,
                };
                let expected = variant == EndBiome::Highlands
                    && offset > 0;
                for (x, z, top, want) in [
                    (600, 800, 62, expected),
                    (-600, -800, 62, expected),
                    (600, 799, 62, false),
                    (600, 800, 61, false),
                ] {
                    assert_eq!(
                        end_chorus_gate_diagnostic(
                            &diagnostic, x, z, top
                        ),
                        want,
                        "{variant:?} offset {offset} \
                         erosion {erosion} ({x}, {z}, {top})"
                    );
                }
                passes += usize::from(expected);
            }
        }
        assert_eq!(passes, 8192);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }
}

/// Horizon's end-island field (`minecraft:end_outer_islands`)
/// for one world seed — the erosion sampler the End source
/// needs outside the central circle. Same construction the
/// vendored density graph uses (`EndIslandSampler::new(seed)`,
/// legacy random path; `dimensions.rs` compiles the same
/// function into end final density). Construct once per
/// seed/chunk batch, not per sample: construction consumes
/// 17,292 legacy random values. Identity status is the
/// contract above: values are pinned, vanilla-slot identity
/// is not ([`VANILLA_END_EROSION_IDENTITY_PROVEN`]) — this
/// unblocks the dimensions wiring as diagnostics, it does
/// not by itself prove vanilla End biome placement.
pub fn end_erosion_sampler(seed: i64) -> horizon_core::density::EndIslandSampler {
    horizon_core::density::EndIslandSampler::new(seed)
}

thread_local! {
    /// One-entry per-thread cache for
    /// [`end_biome_diagnostic_for_seed`] (pass18, below).
    static END_EROSION_SAMPLER_CACHE: std::cell::RefCell<
        Option<(i64, horizon_core::density::EndIslandSampler)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Seeded End diagnostic: Horizon's `EndBiomeSource` over
/// [`end_erosion_sampler`], preserving variant + exact
/// erosion sample (see [`EndBiomeDiagnostic`]) instead of
/// collapsing to `(variant, 9)` for the caller to discard.
/// Centre quart cells never construct the sampler (its
/// construction consumes 17,292 legacy random values and
/// Horizon would not sample it there anyway). Identity
/// status is unchanged: candidate field, vanilla slot
/// unproven ([`VANILLA_END_EROSION_IDENTITY_PROVEN`]).
///
/// Pass18 audit: outside the centre this constructed a
/// fresh sampler on every call, although
/// [`end_erosion_sampler`]'s own contract says construct
/// once per seed/chunk batch, not per sample — and the
/// production caller (`dimensions`, see the module header)
/// calls this once per End chunk, so every outer chunk
/// paid the 17,292-step legacy-random construction for a
/// sampler whose values depend only on the seed. The
/// sampler is now kept in a one-entry per-thread cache
/// keyed by seed: repeated same-seed calls (the chunk
/// walk) reuse it, an alternating-seed call reconstructs
/// and replaces it, and centre calls neither construct
/// nor evict it. Values are identical either way (the
/// sampler is a pure function of the seed; pinned by test
/// across interleaved seeds), so this changes no output
/// bytes, variant, or identity status — only the repeated
/// construction cost on the live diagnostic path. The
/// cache borrow is held only across Horizon's single
/// sample, which cannot re-enter this function.
pub fn end_biome_diagnostic_for_seed(
    seed: i64,
    quart: [i32; 3],
) -> Result<EndBiomeDiagnostic, BiomeSourceLaneError> {
    let mut source = BedrockBiomeSource::end();
    if end_is_centre_quart(quart) {
        return source.end_biome_diagnostic_quart(quart, &mut SampleInputs::none());
    }
    END_EROSION_SAMPLER_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().map(|(cached_seed, _)| *cached_seed) != Some(seed) {
            *cache = Some((seed, end_erosion_sampler(seed)));
        }
        let sampler = &cache.as_ref().expect("cache filled above").1;
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((sampler, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        source.end_biome_diagnostic_quart(quart, &mut inputs)
    })
}

/// Preset tables keyed so every identifier spelling of a
/// `minecraft:` preset finds the same table. Pass14 audit:
/// Horizon's runtime looks the preset name up in this map by
/// exact string, and this lane passed the caller's map
/// through untouched — so a definition naming `overworld`
/// (or `:overworld`) missed a table keyed
/// `minecraft:overworld`, and a canonical definition missed
/// a table keyed bare, although pass9 made those three
/// spellings one identifier at every other entry point here
/// (fixed/checkerboard/End names, the erosion function) and
/// Horizon's codec/catalog normalise preset names and keys
/// to the canonical spelling. The definition side cannot be
/// rewritten instead: a preset nested under a mapped source
/// is unreachable from this lane (`MappedBiomeSource`'s
/// fields are `pub(super)`), so the map is expanded to all
/// three spellings, which also covers the nested lookup.
/// Only valid-identifier `minecraft:` paths alias (Horizon's
/// identifier charset: lowercase/digit/`_.-`, plus `/` in
/// the path); a foreign namespace is a different preset and
/// keeps exact lookup only, and a malformed key
/// (`minecraft:minecraft:overworld`, uppercase, empty path)
/// gains no aliases, so it can never satisfy a well-formed
/// definition. If the caller supplies conflicting tables
/// under different spellings of one preset, the canonical
/// `minecraft:` spelling wins, then bare, then
/// empty-namespace — the same winner Horizon's
/// normalisation would have picked.
fn preset_tables_by_spelling(
    presets: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    // No local path re-validation: `bare_minecraft_name`
    // already returns `Some` only for a non-empty path in
    // Horizon's identifier charset, so a second copy of
    // that check here could only drift from it.
    // Canonical spelling first, so it wins a spelling
    // conflict; foreign/malformed keys last, exact only.
    fn rank(key: &str) -> u8 {
        match bare_minecraft_name(key) {
            Some(_) if key.starts_with("minecraft:") => 0,
            Some(_) if !key.contains(':') => 1,
            Some(_) => 2,
            None => 3,
        }
    }
    let mut entries: Vec<(&String, &String)> = presets.iter().collect();
    entries.sort_by_key(|(key, _)| rank(key));
    let mut expanded = BTreeMap::new();
    for (key, table) in entries {
        match bare_minecraft_name(key) {
            Some(path) => {
                for spelling in [
                    path.to_owned(),
                    format!(":{path}"),
                    format!("minecraft:{path}"),
                ] {
                    expanded.entry(spelling).or_insert_with(|| table.clone());
                }
            }
            _ => {
                expanded
                    .entry(key.clone())
                    .or_insert_with(|| table.clone());
            }
        }
    }
    expanded
}

#[cfg(all(test, feature = "g1-tests"))]
mod preset_spelling_expansion_tests {
    use super::preset_tables_by_spelling;
    use std::collections::BTreeMap;

    fn expanded(
        entries: &[(&str, &str)],
    ) -> BTreeMap<String, String> {
        preset_tables_by_spelling(
            &entries
                .iter()
                .map(|(key, table)| {
                    (key.to_string(), table.to_string())
                })
                .collect(),
        )
    }

    #[test]
    fn expansion_precedence_and_exact_only_keys() {
        // All three spellings supplied with different
        // tables: canonical wins every expanded spelling,
        // not just its own key (the resolve-level test
        // only pairs canonical against bare).
        let all = expanded(&[
            (":overworld", "empty"),
            ("overworld", "bare"),
            ("minecraft:overworld", "canonical"),
        ]);
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld"]
        {
            assert_eq!(all[spelling], "canonical", "{spelling}");
        }
        assert_eq!(all.len(), 3);

        // A path carrying Horizon's full identifier
        // charset (`_.-` plus `/`) still aliases across
        // the three spellings.
        let slashed = expanded(&[("minecraft:my-preset/v2.1_x", "t")]);
        for spelling in [
            "my-preset/v2.1_x",
            ":my-preset/v2.1_x",
            "minecraft:my-preset/v2.1_x",
        ] {
            assert_eq!(slashed[spelling], "t", "{spelling}");
        }
        assert_eq!(slashed.len(), 3);

        // Foreign, uppercase, and double-namespaced keys
        // stay exact-only: they gain no aliases and never
        // satisfy a well-formed spelling of the same
        // path.
        let exact = expanded(&[
            ("velors:overworld", "foreign"),
            ("minecraft:Overworld", "upper"),
            ("minecraft:minecraft:overworld", "double"),
        ]);
        assert_eq!(exact.len(), 3);
        assert_eq!(exact["velors:overworld"], "foreign");
        assert_eq!(exact["minecraft:Overworld"], "upper");
        assert_eq!(exact["minecraft:minecraft:overworld"], "double");
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld"]
        {
            assert!(!exact.contains_key(spelling), "{spelling}");
        }

        // Without the canonical spelling, bare still beats
        // empty-namespace for every expanded spelling (the
        // documented rank order); swapping ranks 1 and 2
        // would pass the all-three case above, where
        // canonical masks both.
        let bare_vs_empty = expanded(&[
            (":overworld", "empty"),
            ("overworld", "bare"),
        ]);
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld"]
        {
            assert_eq!(bare_vs_empty[spelling], "bare", "{spelling}");
        }
        assert_eq!(bare_vs_empty.len(), 3);

        // Exact-only keys neither shadow nor are shadowed
        // by a valid aliasing key for the same path: the
        // foreign/uppercase tables stay reachable only
        // under their literal keys while the bare table
        // owns all three well-formed spellings. Empty and
        // colon-only keys are exact-only too and satisfy
        // no spelling.
        let mixed = expanded(&[
            ("velors:overworld", "foreign"),
            ("minecraft:Overworld", "upper"),
            ("", "empty-key"),
            (":", "colon-key"),
            ("overworld", "bare"),
        ]);
        assert_eq!(mixed.len(), 7);
        assert_eq!(mixed["velors:overworld"], "foreign");
        assert_eq!(mixed["minecraft:Overworld"], "upper");
        assert_eq!(mixed[""], "empty-key");
        assert_eq!(mixed[":"], "colon-key");
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld"]
        {
            assert_eq!(mixed[spelling], "bare", "{spelling}");
        }
    }

    #[test]
    fn spelling_precedence_is_independent_per_preset() {
        // Precedence is per preset, not global: one
        // preset's canonical table must not shadow a
        // different preset supplied only bare/empty, and
        // vice versa. The single-preset cases above would
        // pass even if expansion kept only the first
        // table overall.
        let both = expanded(&[
            (":overworld", "ow-empty"),
            ("minecraft:overworld", "ow-canonical"),
            (":nether", "nether-empty"),
            ("nether", "nether-bare"),
            ("minecraft:end/outer", "end-canonical"),
        ]);
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld"]
        {
            assert_eq!(both[spelling], "ow-canonical", "{spelling}");
        }
        for spelling in ["nether", ":nether", "minecraft:nether"] {
            assert_eq!(both[spelling], "nether-bare", "{spelling}");
        }
        for spelling in
            ["end/outer", ":end/outer", "minecraft:end/outer"]
        {
            assert_eq!(both[spelling], "end-canonical", "{spelling}");
        }
        assert_eq!(both.len(), 9);
    }

    #[test]
    fn empty_and_whitespace_paths_stay_exact_only() {
        // Expansion relies on `bare_minecraft_name` alone
        // for path validation (no local re-check), so pin
        // the malformed canonical spellings that reliance
        // must keep exact-only: an empty path and paths
        // carrying whitespace/`+` (outside Horizon's
        // identifier charset) gain no aliases and never
        // satisfy a well-formed spelling.
        let exact = expanded(&[
            ("minecraft:", "empty-path"),
            ("minecraft:overworld ", "trailing-space"),
            (": overworld", "leading-space"),
            ("overworld+", "plus"),
        ]);
        assert_eq!(exact.len(), 4);
        assert_eq!(exact["minecraft:"], "empty-path");
        assert_eq!(exact["minecraft:overworld "], "trailing-space");
        assert_eq!(exact[": overworld"], "leading-space");
        assert_eq!(exact["overworld+"], "plus");
        for spelling in
            ["overworld", ":overworld", "minecraft:overworld", ""]
        {
            assert!(!exact.contains_key(spelling), "{spelling:?}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod preset_holder_inline_round_trip_tests {
    use super::*;

    /// Preset holder shape pin: for both registered
    /// presets (`minecraft:overworld`,
    /// `minecraft:nether`), `inline: false` is the
    /// string holder (`"preset":"minecraft:..."`) and
    /// `inline: true` is the inline-object holder
    /// (`"preset":{"preset":"minecraft:..."}`), and
    /// neither shape collapses into the other. The
    /// catalog test elsewhere only re-decodes whatever
    /// `encode` emitted, so a codec that wrote the
    /// string shape for both flags (or decoded the
    /// object shape as `inline: false`) would pass it
    /// as long as it was self-consistent; pinning the
    /// exact document in both directions -- literal
    /// JSON decodes to the flag it names, the lane
    /// encoder emits that exact document, and
    /// decode/encode round-trips stably -- is what
    /// keeps the holder distinction on the wire.
    #[test]
    fn overworld_and_nether_preset_holders_round_trip_inline_true_and_false(
    ) {
        let cases = [
            (
                "minecraft:overworld",
                false,
                r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
            ),
            (
                "minecraft:overworld",
                true,
                r#"{"type":"minecraft:multi_noise","preset":{"preset":"minecraft:overworld"}}"#,
            ),
            (
                "minecraft:nether",
                false,
                r#"{"type":"minecraft:multi_noise","preset":"minecraft:nether"}"#,
            ),
            (
                "minecraft:nether",
                true,
                r#"{"type":"minecraft:multi_noise","preset":{"preset":"minecraft:nether"}}"#,
            ),
        ];
        let mut encoded_cases: Vec<String> = Vec::new();
        for (name, inline, expected) in cases {
            let definition = BiomeSourceDefinition::Preset {
                name: name.to_owned(),
                inline,
            };
            // Literal document decodes to exactly the
            // holder flag it names, never the opposite.
            assert_eq!(
                decode_definition(expected).unwrap(),
                definition,
                "{name} inline={inline} document {expected}"
            );
            assert_ne!(
                decode_definition(expected).unwrap(),
                BiomeSourceDefinition::Preset {
                    name: name.to_owned(),
                    inline: !inline,
                },
                "{name} inline={inline} document {expected}"
            );
            // Lane encode emits that exact document.
            let encoded = encode_definition(&definition).unwrap();
            assert_eq!(encoded, expected, "{name} inline={inline}");
            // Full round-trips, both directions, stable.
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                definition,
                "{name} inline={inline} encoded {encoded}"
            );
            assert_eq!(
                encode_definition(&decode_definition(expected).unwrap())
                    .unwrap(),
                expected,
                "{name} inline={inline}"
            );
            encoded_cases.push(encoded);
        }
        // The two holder shapes are distinct documents
        // per preset, and the presets stay distinct
        // within each shape.
        assert_ne!(encoded_cases[0], encoded_cases[1]);
        assert_ne!(encoded_cases[2], encoded_cases[3]);
        assert_ne!(encoded_cases[0], encoded_cases[2]);
        assert_ne!(encoded_cases[1], encoded_cases[3]);
    }
}

/// Empty-checkerboard refusal shared by every definition
/// entry point (decode / resolve / encode), mirroring
/// [`BedrockBiomeSource::checkerboard`]: Horizon accepts an
/// empty biome set at decode and resolve and only errors
/// per sample, so without this a hand-built or decoded
/// `{"biomes":[]}` (or a holder-set object resolving to no
/// members, or an empty tag) reached the caller as a
/// source that can never answer. A mapped source recurses
/// into its nested base through `map_base`, so an empty
/// checkerboard under a mapper refuses exactly like a
/// top-level one.
fn reject_empty_checkerboard(
    definition: &BiomeSourceDefinition,
) -> Result<(), BiomeSourceLaneError> {
    match definition {
        BiomeSourceDefinition::Checkerboard { biomes, .. }
            if biomes.members().is_empty() =>
        {
            Err(CheckerboardError::EmptyBiomes.into())
        }
        BiomeSourceDefinition::Mapped(source) => {
            let mut verdict = Ok(());
            // Clone + map_base is the only structural reach
            // into the private base; the transform records
            // the verdict and returns the base untouched.
            let _ = (**source).clone().map_base(|base| {
                verdict = reject_empty_checkerboard(&base);
                base
            });
            verdict
        }
        _ => Ok(()),
    }
}

/// Out-of-range checkerboard-scale refusal shared by every
/// definition entry point (decode / resolve / encode),
/// mirroring [`BedrockBiomeSource::checkerboard`]: the
/// JSON codec enforces `0..=62` (default `2` when absent),
/// but a hand-built [`BiomeSourceDefinition::Checkerboard`]
/// bypasses the codec entirely, and Horizon's runtime
/// scale is unrestricted — resolving scale `63`/`-1`/
/// `i32::MAX` would sample with a modulo-32-masked shift,
/// silently aliasing another cell size. Refuse naming the
/// scale (warn, never clamp to `0`/`62`, never default to
/// `2`). A mapped source recurses into its nested base
/// through `map_base`, so an out-of-range checkerboard
/// under a mapper refuses exactly like a top-level one.
/// Checked before [`reject_empty_checkerboard`] at every
/// entry point, matching the direct constructor's order
/// (scale first, so a definition with both defects
/// reports the scale).
fn reject_invalid_checkerboard_scale(
    definition: &BiomeSourceDefinition,
) -> Result<(), BiomeSourceLaneError> {
    match definition {
        BiomeSourceDefinition::Checkerboard { scale, .. } => {
            validate_checkerboard_scale(*scale).map(|_| ())
        }
        BiomeSourceDefinition::Mapped(source) => {
            let mut verdict = Ok(());
            // Clone + map_base is the only structural reach
            // into the private base; the transform records
            // the verdict and returns the base untouched.
            let _ = (**source).clone().map_base(|base| {
                verdict = reject_invalid_checkerboard_scale(&base);
                base
            });
            verdict
        }
        _ => Ok(()),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod mapped_checkerboard_scale_refusal_tests {
    use super::*;

    /// Mapped checkerboard scale refusal: a checkerboard
    /// nested under a mapper must refuse an out-of-range
    /// scale exactly like a top-level one, through
    /// `reject_invalid_checkerboard_scale` recursing into
    /// the nested base via `map_base`. A `Mapped` cannot
    /// be constructed in this lane to pin that directly:
    /// `MappedBiomeSource`'s fields are `pub(super)` in
    /// Horizon's codec, no mapper type is installed in
    /// this tree, and installing the process-wide mapper
    /// registry (`OnceLock`) to decode one would pollute
    /// every other test irreversibly. So, as with
    /// `encode_alias_round_trip_for_every_mapped_base_arm`,
    /// this pins the composition: the exact verdict the
    /// recursion records for every base arm it can meet
    /// (behavioural, below), plus the structural reach
    /// that applies it to the nested base (source pin).
    /// A direct `Mapped` pin needs a codec-side test
    /// constructor in `horizon-world` -- outside this
    /// file -- not a mapper installed from here.
    #[test]
    fn mapped_checkerboard_scale_refusal_recurses_into_base() {
        // The verdict the mapped arm records: it is this
        // function applied to the nested base, so a
        // checkerboard base refuses naming its scale...
        let board = |scale: i32, members: Vec<String>| {
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(members),
                scale,
            }
        };
        let plains = || vec!["minecraft:plains".to_owned()];
        // Full neighbouring bands + extremes, matching the
        // top-level sweeps: no out-of-range scale slips
        // through the mapped recursion at any value.
        for scale in (-64..=-1)
            .chain(63..=128)
            .chain([i32::MIN, i32::MAX])
        {
            assert!(
                matches!(
                    reject_invalid_checkerboard_scale(
                        &board(scale, plains())
                    ),
                    Err(
                        BiomeSourceLaneError::InvalidCheckerboardScale(
                            got
                        )
                    ) if got == scale
                ),
                "nested-base scale {scale}"
            );
        }
        // ...accepts the codec range as itself (never
        // clamped to a boundary, never defaulted to 2)...
        for scale in 0..=62 {
            assert!(
                reject_invalid_checkerboard_scale(
                    &board(scale, plains())
                )
                .is_ok(),
                "nested-base scale {scale}"
            );
        }
        // ...reports the scale before emptiness, matching
        // the entry-point order (scale check first), so a
        // mapped empty checkerboard at scale 63 names the
        // scale, not EmptyBiomes...
        assert!(matches!(
            reject_invalid_checkerboard_scale(&board(63, vec![])),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
        assert!(matches!(
            reject_empty_checkerboard(&board(63, vec![])),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        // ...and leaves non-checkerboard bases alone: the
        // wildcard arm is Ok, so a mapper over fixed/End
        // is not refused for a scale it does not carry.
        for base in [
            BiomeSourceDefinition::Fixed(
                "minecraft:plains".to_owned(),
            ),
            BiomeSourceDefinition::End,
        ] {
            assert!(
                reject_invalid_checkerboard_scale(&base).is_ok(),
                "base {base:?}"
            );
        }
        // No mapper is installed, so a mapped document
        // refuses at decode whatever its nested scale --
        // never resolving against an invented mapper, and
        // never clamping scale 63 into an accepted board.
        for scale in [2, 63] {
            let json = r#"{"type":"modid:mapper","base":{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":SCALE},"config":{}}"#
                .replace("SCALE", &scale.to_string());
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "mapped scale {scale} json {json}"
            );
        }
        // Structural reach: the mapped arm clones through
        // `map_base`, records this function's verdict on
        // the nested base, returns the base untouched, and
        // returns that verdict -- exactly once each, with
        // the checkerboard arm validating the scale itself
        // and no clamp/default anywhere in the body.
        // Needles concat!-split so this test cannot
        // self-match the slice it searches.
        const SOURCE: &str = include_str!("biome_source.rs");
        let start = SOURCE
            .find(concat!(
                "fn reject_invalid_checkerboard_",
                "scale("
            ))
            .expect("reject_invalid_checkerboard_scale");
        let stop = SOURCE[start..]
            .find(concat!(
                "mod mapped_checkerboard_scale_",
                "refusal_tests"
            ))
            .map(|offset| start + offset)
            .expect("mapped scale refusal tests");
        let body = &SOURCE[start..stop];
        for needle in [
            concat!(
                "BiomeSourceDefinition::Checkerboard ",
                "{ scale, .. }"
            ),
            "validate_checkerboard_scale(*scale)",
            "BiomeSourceDefinition::Mapped(source)",
            "let mut verdict = Ok(());",
            "(**source).clone().map_base(|base| {",
            concat!(
                "verdict = reject_invalid_checkerboard_",
                "scale(&base);"
            ),
            "\n                base\n",
            "\n            verdict\n",
            "_ => Ok(()),",
        ] {
            assert_eq!(
                body.matches(needle).count(),
                1,
                "{needle} must occur exactly once in \
                 reject_invalid_checkerboard_scale"
            );
        }
        // Arm order: checkerboard, then mapped recursion,
        // then the wildcard -- a mapped base can never
        // fall into the wildcard Ok.
        let checkerboard_arm = body
            .find(concat!(
                "BiomeSourceDefinition::Checkerboard ",
                "{ scale, .. }"
            ))
            .expect("checkerboard arm");
        let mapped_arm = body
            .find("BiomeSourceDefinition::Mapped(source)")
            .expect("mapped arm");
        let wildcard_arm =
            body.find("_ => Ok(()),").expect("wildcard arm");
        assert!(
            checkerboard_arm < mapped_arm
                && mapped_arm < wildcard_arm,
            "arm order checkerboard < mapped < wildcard"
        );
        for forbidden in [".clamp(", "unwrap_or", "saturating"] {
            assert!(
                !body.contains(forbidden),
                "{forbidden} in scale refusal body"
            );
        }
        // Every definition entry point runs this shared
        // refusal, so the mapped recursion pinned above is
        // what resolve/decode/encode each apply to a
        // nested checkerboard -- no route bypasses it to
        // Horizon's unrestricted runtime scale. Resolve
        // and decode pass `&definition`, encode passes
        // `definition`; needles concat!-split so this test
        // cannot self-match the source it searches.
        assert_eq!(
            SOURCE
                .matches(concat!(
                    "reject_invalid_checkerboard_",
                    "scale(&definition)?;"
                ))
                .count(),
            2,
            "resolve+decode scale refusal calls"
        );
        assert_eq!(
            SOURCE
                .matches(concat!(
                    "reject_invalid_checkerboard_",
                    "scale(definition)?;"
                ))
                .count(),
            1,
            "encode scale refusal call"
        );
    }
}

/// Resolve a decoded Horizon definition (fixed / checkerboard /
/// the_end / multi-noise / preset / registered / mapped) with
/// Horizon's own runtime. `presets` maps preset name -> the
/// external quantized table JSON Horizon expects. The
/// `minecraft:overworld` preset resolves from the bundled
/// table generated from the single-owner
/// `biome_params::overworld_points` (this tree's own
/// points, offsets unverified --
/// [`VANILLA_OFFSETS_TRANSCRIBED`] stays `false`) unless
/// the caller supplies its own table for that name, which
/// wins. `minecraft:nether` has no bundled table here, so
/// without a caller-supplied table it errors
/// [`BiomeSourceLaneError::MissingPresetTable`] naming the
/// preset, as does every other preset with no supplied
/// table — not papered over.
/// Preset names/keys follow the lane's identifier grammar
/// (bare / `:name` / `minecraft:name` are one preset; see
/// `preset_tables_by_spelling`). A checkerboard scale
/// outside the codec range `0..=62` (top-level or under a
/// mapper; a hand-built definition bypasses the codec) is
/// [`BiomeSourceLaneError::InvalidCheckerboardScale`]
/// naming it — never clamped or defaulted — and an empty
/// checkerboard is [`CheckerboardError::EmptyBiomes`]
/// here, not a resolved source that errors on every
/// sample.
///
/// Pass25 audit: this was the one definition entry point
/// that did not canonicalise — decode and encode both run
/// [`canonicalise_definition`], but a hand-built definition
/// reached Horizon's runtime exactly as written. The preset
/// arm was papered over by `preset_tables_by_spelling`, and
/// biome names are re-mapped at sample/possible time, but a
/// hand-built `Registered("chaos")` (or `":chaos"`) looked
/// up that bare string in Horizon's registered-source table
/// and errored `unknown biome source chaos`, although the
/// same document decoded (`{"type":"chaos"}`) normalises to
/// `minecraft:chaos` in Horizon's codec and resolves. The
/// definition is now canonicalised (clone) before the
/// empty-checkerboard refusal and resolve, so hand-built and
/// decoded twins resolve identically; foreign namespaces
/// and malformed spellings pass through untouched for the
/// runtime/sample boundary to refuse as before.
pub fn resolve_definition(
    definition: &BiomeSourceDefinition,
    presets: &BTreeMap<String, String>,
    seed: i64,
) -> Result<ResolvedBiomeSource, BiomeSourceLaneError> {
    let definition = canonicalise_definition(definition.clone());
    reject_invalid_checkerboard_scale(&definition)?;
    reject_empty_checkerboard(&definition)?;
    let mut tables = preset_tables_by_spelling(presets);
    tables
        .entry("minecraft:overworld".to_owned())
        .or_insert_with(bundled_overworld_preset_table);
    // No bundled minecraft:nether table exists in this
    // tree: without a caller-supplied table the preset
    // errors MissingPresetTable naming it (below), rather
    // than resolving from an invented table.
    definition
        .resolve(&tables, seed)
        .map_err(|error| match error {
            // Horizon's MissingPreset is nameless; the
            // definition (canonicalised above, recursing
            // through a mapper's base) knows which preset's
            // table is missing, so name it instead of
            // wrapping the nameless error in `Resolved`.
            BiomeSourceError::MissingPreset => match preset_name(&definition) {
                Some(name) => BiomeSourceLaneError::MissingPresetTable(name),
                None => BiomeSourceLaneError::Resolved(error),
            },
            other => BiomeSourceLaneError::from(other),
        })
}

/// Preset name a definition resolves through, if any: the
/// preset arm itself, or a mapped source's nested base
/// (reached structurally through `map_base`, as in
/// [`reject_empty_checkerboard`]). Only for naming a
/// `MissingPreset` failure; a definition with no preset
/// arm cannot produce one.
fn preset_name(definition: &BiomeSourceDefinition) -> Option<String> {
    match definition {
        BiomeSourceDefinition::Preset { name, .. } => Some(name.clone()),
        BiomeSourceDefinition::Mapped(source) => {
            let mut name = None;
            let _ = (**source).clone().map_base(|base| {
                name = preset_name(&base);
                base
            });
            name
        }
        _ => None,
    }
}

/// Horizon's biome-source codec catalog bound to exactly the
/// names this lane can map to a Bedrock id (pass20 audit:
/// the definition-driven path had resolve/sample/possible
/// entry points but no way in from JSON — [`resolve_definition`]
/// takes a `BiomeSourceDefinition` no production code could
/// construct from a document without first assembling
/// Horizon's `BiomeSourceCatalog` itself, which needs the
/// biome/tag/preset registry sets only this lane knows:
/// the overworld name table, the five nether names, the
/// two Bedrock spellings (`hell`, `soulsand_valley`) and
/// their canonical Java names (`nether_wastes`,
/// `soul_sand_valley`), and all five Java End names,
/// without which Horizon's
/// codec refuses `minecraft:the_end` outright as
/// "missing End biome"). Presets `minecraft:overworld` /
/// `minecraft:nether` are registered as known holders so a
/// preset document decodes; resolving one still errors
/// `MissingPreset` until an external quantized table is
/// supplied — registering the holder invents no table and
/// flips neither honesty flag. No tags are registered, so
/// a `#tag` checkerboard set errors in the codec rather
/// than resolving against an invented tag membership.
/// No production caller today (grep-verified 2026-12-16:
/// nothing outside this file references the definition
/// path); this is the missing JSON entry that lets an
/// integrator wire a configurable fixed/checkerboard/End
/// source in one call, not a live claim.
pub fn bedrock_biome_catalog() -> BiomeSourceCatalog {
    let mut biomes: BTreeSet<String> = BEDROCK_BIOME_NAMES
        .iter()
        .map(|(_, name)| format!("minecraft:{name}"))
        .collect();
    // Pass23: every name raw-id validation accepts
    // (`commands::BIOME_NAMES`: hill/deep variants, nether,
    // `the_end`) decodes too, not only by raw id.
    biomes.extend(
        BIOME_NAMES
            .iter()
            .map(|(_, name)| format!("minecraft:{name}")),
    );
    // Both spellings of the renamed biomes, explicitly:
    // `BIOME_NAMES` above carries only the Bedrock
    // spellings (`hell`, `soulsand_valley`,
    // `mushroom_island_shore` for id 15), so the canonical
    // Java names (`nether_wastes`, `soul_sand_valley`,
    // `mushroom_field_shore`) do NOT arrive via either
    // table.
    // Registering only the aliases left the codec
    // refusing canonical documents outright and broke
    // encode's re-decode of its own canonical output;
    // registering only the canonical names would refuse
    // Bedrock-spelled documents before canonicalisation
    // could flush them. All six, alongside each other.
    for name in [
        "hell",
        "nether_wastes",
        "soulsand_valley",
        "soul_sand_valley",
        "mushroom_island_shore",
        "mushroom_field_shore",
    ] {
        biomes.insert(format!("minecraft:{name}"));
    }
    for biome in EndBiome::ALL {
        biomes.insert(biome.java_name().to_owned());
    }
    let presets: BTreeSet<String> = ["minecraft:overworld", "minecraft:nether"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    BiomeSourceCatalog::new(&biomes, &BTreeMap::new(), &presets)
        .expect("lane biome/preset names are valid identifiers")
}

#[cfg(all(test, feature = "g1-tests"))]
mod catalog_canonical_nether_pin_tests {
    use super::*;

    /// Catalog pin: both spellings of each renamed nether
    /// biome are registered in [`bedrock_biome_catalog`]
    /// itself -- canonical `nether_wastes` /
    /// `soul_sand_valley` alongside Bedrock aliases
    /// `hell` / `soulsand_valley`. Raw catalog decode
    /// (before canonicalisation) accepts all four
    /// spellings as written; the lane decode flushes
    /// each pair to the one canonical definition, every
    /// spelling resolves to the one Bedrock id (8 for
    /// `hell` / `nether_wastes`, 178 for
    /// `soulsand_valley` / `soul_sand_valley`), and a
    /// checkerboard naming all four flushes each entry
    /// to canonical in list order (a plain list keeps
    /// its order and duplicates; checkerboard reads
    /// it). Dropping either spelling from
    /// the catalog fails here even if every table above
    /// still carries the other.
    #[test]
    fn catalog_registers_canonical_nether_names_alongside_bedrock_aliases(
    ) {
        let catalog = bedrock_biome_catalog();
        assert_eq!((BIOME_HELL, BIOME_SOULSAND_VALLEY), (8, 178));
        for (spelling, canonical, id) in [
            ("minecraft:hell", "minecraft:nether_wastes", 8),
            (
                "minecraft:nether_wastes",
                "minecraft:nether_wastes",
                8,
            ),
            (
                "minecraft:soulsand_valley",
                "minecraft:soul_sand_valley",
                178,
            ),
            (
                "minecraft:soul_sand_valley",
                "minecraft:soul_sand_valley",
                178,
            ),
            (
                "minecraft:mushroom_island_shore",
                "minecraft:mushroom_field_shore",
                15,
            ),
            (
                "minecraft:mushroom_field_shore",
                "minecraft:mushroom_field_shore",
                15,
            ),
        ] {
            let json = format!(
                r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
            );
            assert_eq!(
                catalog.decode(&json).unwrap(),
                BiomeSourceDefinition::Fixed(spelling.to_owned()),
                "catalog must register {spelling} as written"
            );
            assert_eq!(
                decode_definition(&json).unwrap(),
                BiomeSourceDefinition::Fixed(canonical.to_owned()),
                "lane decode {spelling} -> {canonical}"
            );
            // Registration alone is not resolution: the
            // catalog-registered spelling and its canonical
            // twin both map to the one Bedrock id, and the
            // decoded definition resolves to a source whose
            // only possible id is that id.
            assert_eq!(
                bedrock_id_for_name(spelling).unwrap(),
                id,
                "resolve {spelling}"
            );
            assert_eq!(
                bedrock_id_for_name(canonical).unwrap(),
                id,
                "resolve {canonical}"
            );
            let resolved = resolve_definition(
                &decode_definition(&json).unwrap(),
                &BTreeMap::new(),
                0,
            )
            .unwrap();
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                vec![id],
                "resolved possible ids {spelling}"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                vec![canonical.to_owned()],
                "resolved possible names {spelling}"
            );
        }
        assert_eq!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:hell","minecraft:nether_wastes","minecraft:soulsand_valley","minecraft:soul_sand_valley","minecraft:mushroom_island_shore","minecraft:mushroom_field_shore"],"scale":0}"#
            )
            .unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:mushroom_field_shore".to_owned(),
                    "minecraft:mushroom_field_shore".to_owned(),
                ]),
                scale: 0,
            }
        );
    }

    /// Raw catalog encode pin for the four renamed-nether
    /// spellings as written (`hell` / `nether_wastes`,
    /// `soulsand_valley` / `soul_sand_valley`): the pins
    /// around this one encode only the canonical form
    /// through the catalog and the alias form through
    /// lane `encode_definition` (which canonicalises
    /// first), so raw catalog encode of an alias
    /// definition itself was unpinned. Horizon's
    /// `encode` writes the name as carried and
    /// re-decodes its own output for validation, so
    /// each spelling must encode to the exact fixed
    /// document naming it as written, raw re-decode
    /// must return that same as-written definition
    /// (not silently flush to canonical), and lane
    /// re-decode of the same document must flush to
    /// the one canonical name. All four in one
    /// checkerboard encode and raw re-decode in list
    /// order with duplicates kept; lane re-decode
    /// flushes each entry to canonical.
    #[test]
    fn catalog_encode_redecodes_four_nether_spellings_as_written(
    ) {
        let catalog = bedrock_biome_catalog();
        for (spelling, canonical) in [
            ("minecraft:hell", "minecraft:nether_wastes"),
            (
                "minecraft:nether_wastes",
                "minecraft:nether_wastes",
            ),
            (
                "minecraft:soulsand_valley",
                "minecraft:soul_sand_valley",
            ),
            (
                "minecraft:soul_sand_valley",
                "minecraft:soul_sand_valley",
            ),
        ] {
            let definition =
                BiomeSourceDefinition::Fixed(spelling.to_owned());
            let encoded =
                catalog.encode(&definition).unwrap_or_else(
                    |error| {
                        panic!(
                            "catalog encode refuses {spelling} \
                             as written: {error:?}"
                        )
                    },
                );
            assert_eq!(
                encoded,
                format!(
                    r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
                ),
                "raw catalog encode {spelling}"
            );
            assert_eq!(
                catalog.decode(&encoded).unwrap(),
                definition,
                "raw catalog re-decode {spelling} \
                 encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                BiomeSourceDefinition::Fixed(
                    canonical.to_owned()
                ),
                "lane re-decode {spelling} encoded {encoded}"
            );
        }
        let board = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:hell".to_owned(),
                "minecraft:nether_wastes".to_owned(),
                "minecraft:soulsand_valley".to_owned(),
                "minecraft:soul_sand_valley".to_owned(),
            ]),
            scale: 0,
        };
        let encoded = catalog.encode(&board).unwrap();
        assert_eq!(
            encoded,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:hell","minecraft:nether_wastes","minecraft:soulsand_valley","minecraft:soul_sand_valley"],"scale":0}"#
        );
        assert_eq!(
            catalog.decode(&encoded).unwrap(),
            board,
            "raw catalog checkerboard re-decode {encoded}"
        );
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                ]),
                scale: 0,
            },
            "lane checkerboard re-decode {encoded}"
        );
    }

    /// Mushroom shore (id 15) on every route at once:
    /// the raw catalog encode pin above covers only the
    /// four nether spellings, so the third renamed pair
    /// (`mushroom_island_shore` alias /
    /// `mushroom_field_shore` canonical) could drift on
    /// any single route while the nether pins stayed
    /// green. Both spellings, bare / `:name` /
    /// `minecraft:name`, resolve to 15 and report back
    /// canonical only; raw catalog decode/encode keep
    /// each spelling as written (fixed and checkerboard,
    /// duplicates kept), while lane decode, lane encode,
    /// hand-built canonicalisation, resolve, and the
    /// one-call JSON resolve all flush to the one
    /// canonical name with possible id/name exactly
    /// `[15]` / `[minecraft:mushroom_field_shore]`, and
    /// the Bedrock fixed/checkerboard sources agree.
    #[test]
    fn mushroom_shore_all_routes_canonical_15() {
        let catalog = bedrock_biome_catalog();
        let canonical = "minecraft:mushroom_field_shore";
        for spelling in [
            "mushroom_island_shore",
            "mushroom_field_shore",
            ":mushroom_island_shore",
            ":mushroom_field_shore",
            "minecraft:mushroom_island_shore",
            canonical,
        ] {
            assert_eq!(
                bedrock_id_for_name(spelling).unwrap(),
                15,
                "name route {spelling}"
            );
            assert_eq!(
                canonicalise_definition(
                    BiomeSourceDefinition::Fixed(
                        spelling.to_owned()
                    )
                ),
                BiomeSourceDefinition::Fixed(
                    canonical.to_owned()
                ),
                "hand-built canonicalise {spelling}"
            );
        }
        assert_eq!(
            java_name_for_id(15).as_deref(),
            Some(canonical)
        );
        for spelling in [
            "minecraft:mushroom_island_shore",
            canonical,
        ] {
            let json = format!(
                r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
            );
            let as_written =
                BiomeSourceDefinition::Fixed(spelling.to_owned());
            let canonical_def =
                BiomeSourceDefinition::Fixed(canonical.to_owned());
            // Raw catalog: as written, both directions.
            assert_eq!(
                catalog.decode(&json).unwrap(),
                as_written,
                "raw catalog decode {spelling}"
            );
            assert_eq!(
                catalog.encode(&as_written).unwrap(),
                json,
                "raw catalog encode {spelling}"
            );
            // Lane decode/encode: canonical only, and
            // lane encode of the alias definition itself
            // (not just of its decoded twin) agrees.
            assert_eq!(
                decode_definition(&json).unwrap(),
                canonical_def,
                "lane decode {spelling}"
            );
            let canonical_json = format!(
                r#"{{"type":"minecraft:fixed","biome":"{canonical}"}}"#
            );
            assert_eq!(
                encode_definition(&as_written).unwrap(),
                canonical_json,
                "lane encode {spelling}"
            );
            // Resolve routes: hand-built alias, decoded
            // twin, and one-call JSON all land on id 15
            // under the canonical name alone.
            for resolved in [
                resolve_definition(
                    &as_written,
                    &BTreeMap::new(),
                    0,
                )
                .unwrap(),
                resolve_definition(
                    &decode_definition(&json).unwrap(),
                    &BTreeMap::new(),
                    0,
                )
                .unwrap(),
                resolve_definition_json(
                    &json,
                    &BTreeMap::new(),
                    0,
                )
                .unwrap(),
            ] {
                assert_eq!(
                    possible_bedrock_ids_resolved(&resolved)
                        .unwrap(),
                    vec![15],
                    "resolved ids {spelling}"
                );
                assert_eq!(
                    possible_java_names_resolved(&resolved)
                        .unwrap(),
                    vec![canonical.to_owned()],
                    "resolved names {spelling}"
                );
            }
        }
        // Checkerboard route: raw catalog keeps alias +
        // canonical as written with duplicates; lane
        // decode/encode flush every entry to canonical.
        let board = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:mushroom_island_shore".to_owned(),
                canonical.to_owned(),
                "minecraft:mushroom_island_shore".to_owned(),
            ]),
            scale: 0,
        };
        let raw_json = r#"{"type":"minecraft:checkerboard","biomes":["minecraft:mushroom_island_shore","minecraft:mushroom_field_shore","minecraft:mushroom_island_shore"],"scale":0}"#;
        assert_eq!(catalog.encode(&board).unwrap(), raw_json);
        assert_eq!(catalog.decode(raw_json).unwrap(), board);
        let canonical_board =
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    canonical.to_owned(),
                    canonical.to_owned(),
                    canonical.to_owned(),
                ]),
                scale: 0,
            };
        assert_eq!(
            decode_definition(raw_json).unwrap(),
            canonical_board
        );
        assert_eq!(
            encode_definition(&board).unwrap(),
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:mushroom_field_shore","minecraft:mushroom_field_shore","minecraft:mushroom_field_shore"],"scale":0}"#
        );
        // Bedrock source route: fixed and checkerboard
        // report canonical only, members keep repeats.
        let fixed = BedrockBiomeSource::fixed(15).unwrap();
        assert_eq!(fixed.possible_bedrock_ids(), vec![15]);
        assert_eq!(
            fixed.possible_java_names(),
            vec![canonical.to_owned()]
        );
        let board_source =
            BedrockBiomeSource::checkerboard(vec![15, 15], 0)
                .unwrap();
        assert_eq!(
            board_source.possible_java_names(),
            vec![canonical.to_owned()]
        );
        assert_eq!(
            board_source.checkerboard_canonical_members().unwrap(),
            Some(vec![
                canonical.to_owned(),
                canonical.to_owned(),
            ])
        );
    }

    /// Catalog encode pin: the canonical form of every
    /// spelling [`bedrock_biome_catalog`] registers --
    /// both name tables, both spellings of each renamed
    /// nether biome, and all five Java End names --
    /// encodes through the catalog itself and the
    /// encoded document re-decodes (raw catalog and
    /// lane decode alike) to exactly that canonical
    /// definition. Horizon's `encode` re-decodes its
    /// own output for validation, so a canonical name
    /// missing from the catalog (the pre-pass23
    /// `nether_wastes` / `soul_sand_valley` gap) refuses
    /// here even though the alias spelling decoded
    /// fine; an alias leaking into the encoded document
    /// instead of its canonical name fails here too.
    /// The registered presets (both holder shapes) and
    /// the End definition round-trip the same way, and
    /// one checkerboard naming every canonical biome
    /// at once encodes and re-decodes unchanged. The
    /// encoded documents are pinned byte-exact (not
    /// merely as mentioning the canonical name), lane
    /// `encode_definition` agrees with raw catalog
    /// encode byte-for-byte from the canonical
    /// definition and from each registered spelling
    /// as written, and re-encoding a re-decoded
    /// document reproduces it byte-for-byte, so
    /// canonical encode is a fixed point. Exactly
    /// three registered spellings collapse onto a
    /// canonical twin; no other pair merges.
    #[test]
    fn catalog_canonical_encode_redecodes_every_registered_name(
    ) {
        let catalog = bedrock_biome_catalog();
        let mut spellings: BTreeSet<String> = BEDROCK_BIOME_NAMES
            .iter()
            .map(|(_, name)| format!("minecraft:{name}"))
            .collect();
        spellings.extend(
            BIOME_NAMES
                .iter()
                .map(|(_, name)| format!("minecraft:{name}")),
        );
        for name in [
            "hell",
            "nether_wastes",
            "soulsand_valley",
            "soul_sand_valley",
            "mushroom_island_shore",
            "mushroom_field_shore",
        ] {
            spellings.insert(format!("minecraft:{name}"));
        }
        spellings.extend(
            EndBiome::ALL
                .iter()
                .map(|biome| biome.java_name().to_owned()),
        );
        assert!(!spellings.is_empty());
        let mut canonical_names: BTreeSet<String> = BTreeSet::new();
        for spelling in &spellings {
            let canonical = canonicalise_definition(
                BiomeSourceDefinition::Fixed(spelling.clone()),
            );
            let BiomeSourceDefinition::Fixed(canonical_name) =
                &canonical
            else {
                panic!("fixed stays fixed: {canonical:?}");
            };
            canonical_names.insert(canonical_name.clone());
            let encoded = catalog.encode(&canonical).unwrap_or_else(
                |error| {
                    panic!(
                        "catalog encode refuses canonical \
                         {canonical_name} (from {spelling}): \
                         {error:?}"
                    )
                },
            );
            // Exact canonical document, not merely a
            // document mentioning the canonical name:
            // an extra field, a different source type,
            // or the alias spelling surviving anywhere
            // in it fails here.
            assert_eq!(
                encoded,
                format!(
                    r#"{{"type":"minecraft:fixed","biome":"{canonical_name}"}}"#
                ),
                "canonical encode {spelling}"
            );
            // Lane encode agrees byte-for-byte, from
            // the canonical definition and from the
            // spelling as registered (alias included):
            // canonical encode does not depend on
            // which spelling the caller carried.
            assert_eq!(
                encode_definition(&canonical).unwrap(),
                encoded,
                "lane canonical encode {spelling}"
            );
            assert_eq!(
                encode_definition(&BiomeSourceDefinition::Fixed(
                    spelling.clone(),
                ))
                .unwrap(),
                encoded,
                "lane encode from registered {spelling}"
            );
            assert_eq!(
                catalog.decode(&encoded).unwrap(),
                canonical,
                "catalog re-decode {spelling} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                canonical,
                "lane re-decode {spelling} encoded {encoded}"
            );
            // Re-encoding the re-decoded definition
            // reproduces the document byte-for-byte
            // on both routes.
            assert_eq!(
                catalog
                    .encode(&catalog.decode(&encoded).unwrap())
                    .unwrap(),
                encoded,
                "catalog re-encode {spelling}"
            );
            assert_eq!(
                encode_definition(
                    &decode_definition(&encoded).unwrap(),
                )
                .unwrap(),
                encoded,
                "lane re-encode {spelling}"
            );
        }
        // Exactly three registered spellings collapse
        // onto a canonical twin (`hell`,
        // `soulsand_valley`, `mushroom_island_shore`);
        // no other pair of registered spellings
        // canonicalises to one name, so
        // canonicalisation cannot silently merge two
        // distinct biomes.
        assert_eq!(
            canonical_names.len() + 3,
            spellings.len(),
            "canonical collapse count"
        );
        // Every canonical biome in one checkerboard list:
        // encode writes the whole list, re-decode reads
        // it back in order, no member refused or dropped.
        let checkerboard = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(
                canonical_names.iter().cloned().collect(),
            ),
            scale: 0,
        };
        let encoded = catalog.encode(&checkerboard).unwrap();
        // Exact document: every canonical member
        // once, in list order, scale written -- a
        // dropped, duplicated, reordered, or
        // alias-spelled member fails here even if
        // re-decode would still resolve the set.
        let members = canonical_names
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            encoded,
            format!(
                r#"{{"type":"minecraft:checkerboard","biomes":[{members}],"scale":0}}"#
            ),
            "all-canonical checkerboard encode"
        );
        assert_eq!(
            encode_definition(&checkerboard).unwrap(),
            encoded,
            "lane all-canonical checkerboard encode"
        );
        assert_eq!(
            catalog.decode(&encoded).unwrap(),
            checkerboard,
            "checkerboard encoded {encoded}"
        );
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            checkerboard,
            "lane checkerboard re-decode {encoded}"
        );
        assert_eq!(
            catalog
                .encode(&catalog.decode(&encoded).unwrap())
                .unwrap(),
            encoded,
            "checkerboard re-encode"
        );
        // Registered presets in both holder shapes and
        // the End definition encode and re-decode to
        // themselves through this catalog.
        for definition in [
            BiomeSourceDefinition::End,
            BiomeSourceDefinition::Preset {
                name: "minecraft:overworld".to_owned(),
                inline: false,
            },
            BiomeSourceDefinition::Preset {
                name: "minecraft:overworld".to_owned(),
                inline: true,
            },
            BiomeSourceDefinition::Preset {
                name: "minecraft:nether".to_owned(),
                inline: false,
            },
            BiomeSourceDefinition::Preset {
                name: "minecraft:nether".to_owned(),
                inline: true,
            },
        ] {
            let encoded = catalog.encode(&definition).unwrap();
            assert_eq!(
                encode_definition(&definition).unwrap(),
                encoded,
                "lane encode {definition:?}"
            );
            assert_eq!(
                catalog.decode(&encoded).unwrap(),
                definition,
                "encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                definition,
                "lane re-decode {encoded}"
            );
            assert_eq!(
                catalog
                    .encode(&catalog.decode(&encoded).unwrap())
                    .unwrap(),
                encoded,
                "re-encode {definition:?}"
            );
        }
    }

    /// All-routes canonical pin for the two renamed
    /// nether biomes (literal Bedrock ids 8 / 178, not
    /// only the constants): every identifier spelling
    /// (bare / `:name` / `minecraft:name`) of both the
    /// Bedrock alias (`hell` / `soulsand_valley`) and
    /// the canonical Java name (`nether_wastes` /
    /// `soul_sand_valley`) must land on the one
    /// canonical name and id on every route that can
    /// carry a biome name -- raw catalog decode, lane
    /// fixed decode, plain-list and single-string and
    /// holder-set checkerboard decode, inline
    /// multi-noise decode, config (`flat_from_config`,
    /// name and numeric forms), and name/id lookup --
    /// and every decoded definition must encode
    /// (lane `encode_definition`) to a document
    /// naming only the canonical names, which
    /// re-decodes to exactly the decoded definition
    /// and resolves to ids [8, 178] / canonical names.
    /// A foreign namespace (`velors:hell` and twins)
    /// is a different biome on every route: refused,
    /// never collapsed to 8 / 178. The pins above
    /// cover namespaced fixed/checkerboard and raw
    /// catalog encode; the bare spellings, the
    /// single-string/holder-set/multi-noise JSON
    /// shapes, the config route, and the foreign
    /// twins were not pinned together here.
    #[test]
    fn catalog_nether_names_canonical_on_every_route_encode_redecode(
    ) {
        let catalog = bedrock_biome_catalog();
        assert_eq!((BIOME_HELL, BIOME_SOULSAND_VALLEY), (8, 178));
        // (alias path, canonical path, literal id)
        let pairs = [
            ("hell", "nether_wastes", 8),
            ("soulsand_valley", "soul_sand_valley", 178),
        ];
        for (alias, canonical_path, id) in pairs {
            let canonical = format!("minecraft:{canonical_path}");
            for path in [alias, canonical_path] {
                for spelling in [
                    path.to_owned(),
                    format!(":{path}"),
                    format!("minecraft:{path}"),
                ] {
                    // Raw catalog: registered as written,
                    // identifier-normalised only.
                    let json = format!(
                        r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
                    );
                    assert_eq!(
                        catalog.decode(&json).unwrap(),
                        BiomeSourceDefinition::Fixed(format!(
                            "minecraft:{path}"
                        )),
                        "raw catalog {spelling}"
                    );
                    // Lane decode flushes to canonical;
                    // encode names only canonical and
                    // re-decodes to the same definition.
                    let decoded = decode_definition(&json).unwrap();
                    assert_eq!(
                        decoded,
                        BiomeSourceDefinition::Fixed(canonical.clone()),
                        "lane decode {spelling}"
                    );
                    let encoded = encode_definition(&decoded).unwrap();
                    assert!(
                        encoded.contains(canonical.as_str())
                            && !encoded.contains("hell")
                            && !encoded.contains("soulsand_valley"),
                        "{spelling} encoded {encoded}"
                    );
                    assert_eq!(
                        decode_definition(&encoded).unwrap(),
                        decoded,
                        "{spelling} re-decode {encoded}"
                    );
                    // Resolve + lookup + config routes.
                    let resolved = resolve_definition_json(
                        &json,
                        &BTreeMap::new(),
                        0,
                    )
                    .unwrap();
                    assert_eq!(
                        possible_bedrock_ids_resolved(&resolved)
                            .unwrap(),
                        vec![id],
                        "resolved ids {spelling}"
                    );
                    assert_eq!(
                        possible_java_names_resolved(&resolved)
                            .unwrap(),
                        vec![canonical.clone()],
                        "resolved names {spelling}"
                    );
                    assert_eq!(
                        bedrock_id_for_name(&spelling).unwrap(),
                        id,
                        "lookup {spelling}"
                    );
                    assert_eq!(
                        java_name_for_id(id).as_deref(),
                        Some(canonical.as_str()),
                        "reverse lookup {id}"
                    );
                    let config =
                        BedrockBiomeSource::flat_from_config(&spelling)
                            .unwrap();
                    assert_eq!(
                        config.possible_bedrock_ids(),
                        vec![id],
                        "config ids {spelling}"
                    );
                    assert_eq!(
                        config.possible_java_names(),
                        vec![canonical.clone()],
                        "config names {spelling}"
                    );
                }
            }
            // Numeric config form reports canonical too.
            let config =
                BedrockBiomeSource::flat_from_config(&id.to_string())
                    .unwrap();
            assert_eq!(config.possible_bedrock_ids(), vec![id]);
            assert_eq!(
                config.possible_java_names(),
                vec![canonical],
                "numeric config {id}"
            );
            // Foreign namespace twins refuse everywhere.
            for path in [alias, canonical_path] {
                let foreign = format!("velors:{path}");
                let json = format!(
                    r#"{{"type":"minecraft:fixed","biome":"{foreign}"}}"#
                );
                assert!(
                    catalog.decode(&json).is_err(),
                    "raw catalog {foreign}"
                );
                assert!(
                    decode_definition(&json).is_err(),
                    "lane decode {foreign}"
                );
                assert!(
                    encode_definition(&BiomeSourceDefinition::Fixed(
                        foreign.clone(),
                    ))
                    .is_err(),
                    "encode {foreign}"
                );
                assert!(
                    BedrockBiomeSource::flat_from_config(&foreign)
                        .is_err(),
                    "config {foreign}"
                );
                assert!(matches!(
                    bedrock_id_for_name(&foreign),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == &foreign
                ));
            }
        }
        // Multi-member JSON shapes carrying both biomes:
        // plain checkerboard list (all 12 spellings,
        // order/duplicates kept, each flushed), holder
        // set, and inline multi-noise. Each decodes,
        // encodes alias-free, re-decodes to itself, and
        // resolves to exactly [8, 178] canonical names.
        let spellings: Vec<String> = pairs
            .iter()
            .flat_map(|(alias, canonical_path, _)| {
                [alias, canonical_path].into_iter().flat_map(|path| {
                    [
                        (*path).to_owned(),
                        format!(":{path}"),
                        format!("minecraft:{path}"),
                    ]
                })
            })
            .collect();
        let list = spellings
            .iter()
            .map(|spelling| format!("\"{spelling}\""))
            .collect::<Vec<_>>()
            .join(",");
        let board_json = format!(
            r#"{{"type":"minecraft:checkerboard","biomes":[{list}],"scale":0}}"#
        );
        let board = decode_definition(&board_json).unwrap();
        let expected_members: Vec<String> = pairs
            .iter()
            .flat_map(|(_, canonical_path, _)| {
                std::iter::repeat_n(
                    format!("minecraft:{canonical_path}"),
                    6,
                )
            })
            .collect();
        assert_eq!(
            board,
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(expected_members),
                scale: 0,
            }
        );
        let parameters = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        let multi_noise_alias = format!(
            r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:hell"}},{{"parameters":{parameters},"biome":"soulsand_valley"}}]}}"#
        );
        let multi_noise_canonical = format!(
            r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:nether_wastes"}},{{"parameters":{parameters},"biome":"minecraft:soul_sand_valley"}}]}}"#
        );
        // Alias and canonical multi-noise documents are
        // the same definition and encode byte-identical.
        assert_eq!(
            decode_definition(&multi_noise_alias).unwrap(),
            decode_definition(&multi_noise_canonical).unwrap()
        );
        assert_eq!(
            encode_definition(
                &decode_definition(&multi_noise_alias).unwrap()
            )
            .unwrap(),
            encode_definition(
                &decode_definition(&multi_noise_canonical).unwrap()
            )
            .unwrap()
        );
        for (label, json) in [
            ("checkerboard list", board_json.as_str()),
            (
                "checkerboard holder set",
                r#"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":["minecraft:hell","minecraft:nether_wastes","minecraft:soulsand_valley","minecraft:soul_sand_valley"]},"scale":0}"#,
            ),
            ("multi-noise inline", multi_noise_alias.as_str()),
        ] {
            let decoded = decode_definition(json).unwrap();
            let encoded = encode_definition(&decoded).unwrap();
            assert!(
                encoded.contains("minecraft:nether_wastes")
                    && encoded.contains("minecraft:soul_sand_valley")
                    && !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley"),
                "{label} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                decoded,
                "{label} re-decode {encoded}"
            );
            let resolved =
                resolve_definition_json(json, &BTreeMap::new(), 0)
                    .unwrap();
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                vec![8, 178],
                "{label} resolved ids"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                ],
                "{label} resolved names"
            );
        }
        // Single-string checkerboard set, alias spelling.
        let single = decode_definition(
            r#"{"type":"minecraft:checkerboard","biomes":"hell","scale":0}"#,
        )
        .unwrap();
        assert_eq!(
            single,
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                ]),
                scale: 0,
            }
        );
        let encoded = encode_definition(&single).unwrap();
        assert!(
            encoded.contains("minecraft:nether_wastes")
                && !encoded.contains("hell"),
            "single-string encoded {encoded}"
        );
        assert_eq!(decode_definition(&encoded).unwrap(), single);
    }

    /// All-routes canonical pin for the renamed
    /// mushroom shore (literal Bedrock id 15): the
    /// pins above register both spellings and carry
    /// id 15 through the every-registered-name
    /// encode sweep, but the all-routes and raw
    /// as-written encode pins cover only the two
    /// nether pairs (8 / 178). Every identifier
    /// spelling (bare / `:name` / `minecraft:name`)
    /// of both the Bedrock alias
    /// (`mushroom_island_shore`) and the canonical
    /// Java name (`mushroom_field_shore`) must land
    /// on the one canonical name and id 15 on every
    /// route that can carry a biome name -- raw
    /// catalog decode/encode, lane fixed decode,
    /// hand-built definition encode/resolve,
    /// plain-list, single-string and holder-set
    /// checkerboard decode, inline multi-noise
    /// decode, config (`flat_from_config`, name and
    /// numeric forms), direct fixed/checkerboard
    /// construction, and name/id lookup -- and
    /// every decoded definition must encode to a
    /// document naming only
    /// `minecraft:mushroom_field_shore`, which
    /// re-decodes to exactly the decoded definition
    /// and resolves to ids [15] / that one name. A
    /// foreign namespace (`velors:mushroom_*`) is a
    /// different biome on every route: refused,
    /// never collapsed to 15.
    #[test]
    fn catalog_mushroom_field_shore_canonical_on_every_route(
    ) {
        let catalog = bedrock_biome_catalog();
        let canonical = "minecraft:mushroom_field_shore";
        let canonical_doc = r#"{"type":"minecraft:fixed","biome":"minecraft:mushroom_field_shore"}"#;
        for path in [
            "mushroom_island_shore",
            "mushroom_field_shore",
        ] {
            for spelling in [
                path.to_owned(),
                format!(":{path}"),
                format!("minecraft:{path}"),
            ] {
                // Raw catalog: registered as written,
                // identifier-normalised only.
                let json = format!(
                    r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
                );
                assert_eq!(
                    catalog.decode(&json).unwrap(),
                    BiomeSourceDefinition::Fixed(format!(
                        "minecraft:{path}"
                    )),
                    "raw catalog {spelling}"
                );
                // Lane decode flushes to canonical;
                // encode is the exact canonical
                // document and re-decodes to the
                // same definition.
                let decoded = decode_definition(&json).unwrap();
                assert_eq!(
                    decoded,
                    BiomeSourceDefinition::Fixed(
                        canonical.to_owned()
                    ),
                    "lane decode {spelling}"
                );
                let encoded = encode_definition(&decoded).unwrap();
                assert_eq!(
                    encoded, canonical_doc,
                    "{spelling} encoded"
                );
                assert_eq!(
                    decode_definition(&encoded).unwrap(),
                    decoded,
                    "{spelling} re-decode {encoded}"
                );
                // Hand-built twin: encode and resolve
                // canonicalise identically, never
                // leaking the alias spelling.
                let hand_built = BiomeSourceDefinition::Fixed(
                    spelling.clone(),
                );
                assert_eq!(
                    encode_definition(&hand_built).unwrap(),
                    canonical_doc,
                    "hand-built encode {spelling}"
                );
                for resolved in [
                    resolve_definition_json(
                        &json,
                        &BTreeMap::new(),
                        0,
                    )
                    .unwrap(),
                    resolve_definition(
                        &hand_built,
                        &BTreeMap::new(),
                        0,
                    )
                    .unwrap(),
                ] {
                    assert_eq!(
                        possible_bedrock_ids_resolved(&resolved)
                            .unwrap(),
                        vec![15],
                        "resolved ids {spelling}"
                    );
                    assert_eq!(
                        possible_java_names_resolved(&resolved)
                            .unwrap(),
                        vec![canonical.to_owned()],
                        "resolved names {spelling}"
                    );
                }
                // Lookup + config routes.
                assert_eq!(
                    bedrock_id_for_name(&spelling).unwrap(),
                    15,
                    "lookup {spelling}"
                );
                assert_eq!(
                    java_name_for_id(15).as_deref(),
                    Some(canonical),
                    "reverse lookup 15"
                );
                let config =
                    BedrockBiomeSource::flat_from_config(&spelling)
                        .unwrap();
                assert_eq!(
                    config.possible_bedrock_ids(),
                    vec![15],
                    "config ids {spelling}"
                );
                assert_eq!(
                    config.possible_java_names(),
                    vec![canonical.to_owned()],
                    "config names {spelling}"
                );
            }
        }
        // Numeric config and direct construction
        // report canonical too; a repeated board
        // slot keeps both slots canonically while
        // the possible report dedupes to one.
        let config =
            BedrockBiomeSource::flat_from_config("15").unwrap();
        assert_eq!(config.possible_bedrock_ids(), vec![15]);
        assert_eq!(
            config.possible_java_names(),
            vec![canonical.to_owned()],
            "numeric config 15"
        );
        assert_eq!(
            BedrockBiomeSource::fixed(15)
                .unwrap()
                .possible_java_names(),
            vec![canonical.to_owned()]
        );
        let board =
            BedrockBiomeSource::checkerboard(vec![15, 15], 0)
                .unwrap();
        assert_eq!(board.possible_bedrock_ids(), vec![15]);
        assert_eq!(
            board.possible_java_names(),
            vec![canonical.to_owned()]
        );
        assert_eq!(
            board.checkerboard_canonical_members().unwrap(),
            Some(vec![
                canonical.to_owned(),
                canonical.to_owned(),
            ])
        );
        // Raw catalog encode as written: each
        // namespaced spelling encodes to the exact
        // document naming it, raw re-decode returns
        // it as written (not flushed), and lane
        // re-decode flushes to canonical. Both in
        // one checkerboard, order/duplicates kept.
        for spelling in [
            "minecraft:mushroom_island_shore",
            "minecraft:mushroom_field_shore",
        ] {
            let definition =
                BiomeSourceDefinition::Fixed(spelling.to_owned());
            let encoded = catalog.encode(&definition).unwrap();
            assert_eq!(
                encoded,
                format!(
                    r#"{{"type":"minecraft:fixed","biome":"{spelling}"}}"#
                ),
                "raw catalog encode {spelling}"
            );
            assert_eq!(
                catalog.decode(&encoded).unwrap(),
                definition,
                "raw catalog re-decode {spelling}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                BiomeSourceDefinition::Fixed(
                    canonical.to_owned()
                ),
                "lane re-decode {spelling}"
            );
        }
        let raw_board = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:mushroom_island_shore".to_owned(),
                "minecraft:mushroom_field_shore".to_owned(),
            ]),
            scale: 0,
        };
        let encoded = catalog.encode(&raw_board).unwrap();
        assert_eq!(
            encoded,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:mushroom_island_shore","minecraft:mushroom_field_shore"],"scale":0}"#
        );
        assert_eq!(
            catalog.decode(&encoded).unwrap(),
            raw_board,
            "raw catalog checkerboard re-decode {encoded}"
        );
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    canonical.to_owned(),
                    canonical.to_owned(),
                ]),
                scale: 0,
            },
            "lane checkerboard re-decode {encoded}"
        );
        // Multi-member JSON shapes: plain list (all
        // six spellings, order/duplicates kept, each
        // flushed), holder set, single-string set,
        // and inline multi-noise (alias and
        // canonical documents are one definition and
        // encode byte-identical). Each encodes
        // alias-free, re-decodes to itself, and
        // resolves to exactly [15] / canonical.
        let spellings: Vec<String> = [
            "mushroom_island_shore",
            "mushroom_field_shore",
        ]
        .into_iter()
        .flat_map(|path| {
            [
                path.to_owned(),
                format!(":{path}"),
                format!("minecraft:{path}"),
            ]
        })
        .collect();
        let list = spellings
            .iter()
            .map(|spelling| format!("\"{spelling}\""))
            .collect::<Vec<_>>()
            .join(",");
        let board_json = format!(
            r#"{{"type":"minecraft:checkerboard","biomes":[{list}],"scale":0}}"#
        );
        assert_eq!(
            decode_definition(&board_json).unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(
                    std::iter::repeat_n(canonical.to_owned(), 6)
                        .collect(),
                ),
                scale: 0,
            }
        );
        let parameters = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        let multi_noise_alias = format!(
            r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:mushroom_island_shore"}}]}}"#
        );
        let multi_noise_canonical = format!(
            r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:mushroom_field_shore"}}]}}"#
        );
        assert_eq!(
            decode_definition(&multi_noise_alias).unwrap(),
            decode_definition(&multi_noise_canonical).unwrap()
        );
        assert_eq!(
            encode_definition(
                &decode_definition(&multi_noise_alias).unwrap()
            )
            .unwrap(),
            encode_definition(
                &decode_definition(&multi_noise_canonical).unwrap()
            )
            .unwrap()
        );
        for (label, json) in [
            ("checkerboard list", board_json.as_str()),
            (
                "checkerboard holder set",
                r#"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":["minecraft:mushroom_island_shore","minecraft:mushroom_field_shore"]},"scale":0}"#,
            ),
            (
                "checkerboard single string",
                r#"{"type":"minecraft:checkerboard","biomes":"mushroom_island_shore","scale":0}"#,
            ),
            ("multi-noise inline", multi_noise_alias.as_str()),
        ] {
            let decoded = decode_definition(json).unwrap();
            let encoded = encode_definition(&decoded).unwrap();
            assert!(
                encoded.contains(canonical)
                    && !encoded.contains("mushroom_island_shore"),
                "{label} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                decoded,
                "{label} re-decode {encoded}"
            );
            let resolved =
                resolve_definition_json(json, &BTreeMap::new(), 0)
                    .unwrap();
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                vec![15],
                "{label} resolved ids"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                vec![canonical.to_owned()],
                "{label} resolved names"
            );
        }
        // Foreign namespace twins refuse everywhere.
        for path in [
            "mushroom_island_shore",
            "mushroom_field_shore",
        ] {
            let foreign = format!("velors:{path}");
            let json = format!(
                r#"{{"type":"minecraft:fixed","biome":"{foreign}"}}"#
            );
            assert!(
                catalog.decode(&json).is_err(),
                "raw catalog {foreign}"
            );
            assert!(
                decode_definition(&json).is_err(),
                "lane decode {foreign}"
            );
            assert!(
                encode_definition(&BiomeSourceDefinition::Fixed(
                    foreign.clone(),
                ))
                .is_err(),
                "encode {foreign}"
            );
            assert!(
                BedrockBiomeSource::flat_from_config(&foreign)
                    .is_err(),
                "config {foreign}"
            );
            assert!(matches!(
                bedrock_id_for_name(&foreign),
                Err(BiomeSourceLaneError::UnknownJavaBiome(
                    ref got
                )) if got == &foreign
            ));
        }
    }

    /// Mushroom shore (id 15) sampling/tag/mapped-base
    /// routes: the all-routes pins above prove name,
    /// decode, encode, resolve, config, and possible
    /// reports, but never sample the biome, never carry
    /// it as a checkerboard tag member, and never run
    /// it through the transform `MappedBiomeSource::
    /// map_base` applies to a nested base. A route that
    /// reported canonical yet sampled a substitute id
    /// (or leaked the alias under a mapper/tag) would
    /// pass those pins. Every sampling surface answers
    /// literal 15 at every quart: direct fixed (name
    /// and numeric config twins), direct checkerboard
    /// (members/canonical members keep both slots),
    /// `fixed_biomes_at_quarts`, `sample_quart_report`
    /// (no End variant fabricated), and the resolved
    /// sampler scalar + prepared-volume paths for
    /// fixed, checkerboard, and inline multi-noise
    /// definitions written with the alias. Tag members
    /// and every mapped-base arm (fixed, checkerboard
    /// list, multi-noise, tag) canonicalise alias and
    /// canonical twins equal; tag encode still refuses
    /// as unregistered, naming the canonical tag.
    #[test]
    fn mushroom_shore_sampling_tag_and_mapped_base_routes_15() {
        use std::sync::Arc;

        use horizon_world::worldgen::climate::{
            Parameter, ParameterPoint,
        };

        let canonical = "minecraft:mushroom_field_shore";
        let quarts = [[0, 0, 0], [4, 16, -4], [-8, 64, 12]];
        // Direct sampling: alias/canonical/numeric
        // config twins and raw-id fixed all sample 15.
        for spelling in [
            "mushroom_island_shore",
            "mushroom_field_shore",
            ":mushroom_island_shore",
            "minecraft:mushroom_field_shore",
            "15",
        ] {
            let mut source =
                BedrockBiomeSource::flat_from_config(spelling)
                    .unwrap();
            for quart in quarts {
                assert_eq!(
                    source
                        .sample_quart(
                            quart,
                            &mut SampleInputs::none(),
                        )
                        .unwrap(),
                    15,
                    "config sample {spelling} {quart:?}"
                );
                let report = source
                    .sample_quart_report(
                        quart,
                        &mut SampleInputs::none(),
                    )
                    .unwrap();
                assert_eq!(report.bedrock_id, 15);
                assert_eq!(report.end_variant, None);
            }
        }
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(
                15, &quarts,
            )
            .unwrap(),
            vec![15, 15, 15]
        );
        // Direct checkerboard: board slots and samples
        // stay 15, canonical members keep both slots.
        let mut board =
            BedrockBiomeSource::checkerboard(vec![15, 15], 0)
                .unwrap();
        assert_eq!(board.checkerboard_members(), Some(&[15, 15][..]));
        assert_eq!(
            board.checkerboard_canonical_members().unwrap(),
            Some(vec![
                canonical.to_owned(),
                canonical.to_owned(),
            ])
        );
        for quart in quarts {
            assert_eq!(
                board
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                15,
                "board sample {quart:?}"
            );
        }
        // Resolved sampling: alias-written fixed,
        // checkerboard, and multi-noise definitions
        // sample 15 scalar and prepared (stateless arms
        // prepare no volume; multi-noise prepares one).
        let climate = ClimateSampler::new(
            [(); 6].map(|_| {
                Arc::new(horizon_core::density::ConstantSampler(
                    0.0,
                )) as Arc<dyn DensitySampler>
            }),
        );
        let erosion = horizon_core::density::ConstantSampler(0.0);
        let point = ParameterPoint {
            coordinates: [Parameter::new(-10_000, 10_000); 6],
            offset: 0,
        };
        for definition in [
            BiomeSourceDefinition::Fixed(
                "minecraft:mushroom_island_shore".to_owned(),
            ),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:mushroom_island_shore".to_owned(),
                    canonical.to_owned(),
                ]),
                scale: 0,
            },
            BiomeSourceDefinition::MultiNoise(vec![(
                point,
                "minecraft:mushroom_island_shore".to_owned(),
            )]),
        ] {
            let resolved = resolve_definition(
                &definition,
                &BTreeMap::new(),
                0,
            )
            .unwrap();
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                vec![15],
                "resolved ids {definition:?}"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                vec![canonical.to_owned()],
                "resolved names {definition:?}"
            );
            let mut sampler = ResolvedBiomeSampler::new(
                &resolved, &climate, &erosion,
            );
            let mut context = SamplerContext::default();
            for quart in quarts {
                assert_eq!(
                    sampler.sample(&mut context, quart).unwrap(),
                    15,
                    "resolved sample {definition:?} {quart:?}"
                );
            }
            let volume = sampler
                .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
                .unwrap();
            assert_eq!(
                sampler
                    .sample_prepared(
                        &mut context,
                        volume.as_ref(),
                        [0, 0, 0],
                    )
                    .unwrap(),
                15,
                "prepared sample {definition:?}"
            );
        }
        // Tag members + mapped-base transform: alias
        // and canonical twins canonicalise equal on
        // every biome-name-bearing arm a nested base
        // can hold, tag included.
        let tag = |members: Vec<String>| {
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "is_overworld".to_owned(),
                    members,
                },
                scale: 0,
            }
        };
        for (alias, twin) in [
            (
                BiomeSourceDefinition::Fixed(
                    "mushroom_island_shore".to_owned(),
                ),
                BiomeSourceDefinition::Fixed(canonical.to_owned()),
            ),
            (
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:mushroom_island_shore"
                            .to_owned(),
                    ]),
                    scale: 0,
                },
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        canonical.to_owned(),
                    ]),
                    scale: 0,
                },
            ),
            (
                BiomeSourceDefinition::MultiNoise(vec![(
                    point,
                    ":mushroom_island_shore".to_owned(),
                )]),
                BiomeSourceDefinition::MultiNoise(vec![(
                    point,
                    canonical.to_owned(),
                )]),
            ),
            (
                tag(vec![
                    "mushroom_island_shore".to_owned(),
                    canonical.to_owned(),
                ]),
                tag(vec![
                    canonical.to_owned(),
                    canonical.to_owned(),
                ]),
            ),
        ] {
            assert_eq!(
                canonicalise_definition(alias.clone()),
                canonicalise_definition(twin),
                "mapped-base transform {alias:?}"
            );
        }
        // Tag route refuses encode as unregistered
        // (no tag membership invented), naming the
        // canonical tag, alias member notwithstanding.
        assert!(matches!(
            encode_definition(&tag(vec![
                "mushroom_island_shore".to_owned(),
            ])),
            Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                ref name
            )) if name == "#minecraft:is_overworld"
        ));
    }
}

/// Canonical spelling of a biome name in a decoded
/// definition (pass23): Bedrock aliases canonicalise
/// (`hell` -> `minecraft:nether_wastes`, `soulsand_valley`
/// -> `minecraft:soul_sand_valley`, `mushroom_island_shore`
/// -> `minecraft:mushroom_field_shore`, matching
/// [`java_name_for_id`] for id 15) and every
/// `minecraft:`-namespace spelling (bare / `:name` /
/// `minecraft:name`) becomes namespaced, so two documents
/// naming one biome decode to equal definitions instead
/// of differing by spelling. A foreign namespace is left
/// untouched (the codec refuses it before this runs).
fn canonical_biome_name(name: &str) -> String {
    match bare_minecraft_name(name) {
        Some("hell") => "minecraft:nether_wastes".to_owned(),
        Some("soulsand_valley") => "minecraft:soul_sand_valley".to_owned(),
        Some("mushroom_island_shore") => {
            "minecraft:mushroom_field_shore".to_owned()
        }
        Some(bare) => format!("minecraft:{bare}"),
        None => name.to_owned(),
    }
}

/// Canonical spelling of a non-biome identifier a
/// definition carries (preset name, registered source id,
/// checkerboard tag name): bare / `:name` become
/// `minecraft:name`, matching Horizon's codec
/// `identifier` normalisation on decode and this lane's
/// preset-table spelling expansion on resolve, so a
/// hand-built definition encodes the same document its
/// decoded twin does instead of leaking the alias
/// spelling into the JSON. No Bedrock biome alias mapping
/// (`hell` is not a preset/source/tag name), and a
/// foreign namespace or malformed spelling is left
/// untouched for the codec to refuse.
fn canonical_identifier_name(name: &str) -> String {
    match bare_minecraft_name(name) {
        Some(bare) => format!("minecraft:{bare}"),
        None => name.to_owned(),
    }
}

/// [`canonical_biome_name`] over every biome name a
/// definition carries, and [`canonical_identifier_name`]
/// over its preset / registered / tag names (pass24:
/// those arms previously fell through `other => other`,
/// so a hand-built `Preset { name: "overworld", .. }`
/// encoded the bare spelling although decode and
/// resolve both treat it as `minecraft:overworld` — the
/// encode path leaked the alias the sample path
/// canonicalises). A mapped source recurses into its
/// nested base through Horizon's structural
/// `MappedBiomeSource::map_base` (its fields stay
/// private; id/config/known-biomes pass through
/// untouched), so Bedrock aliases nested under a mapper
/// (`minecraft:hell`, `minecraft:soulsand_valley`)
/// flush to their canonical names at decode and encode
/// alike — no JSON string rewriting, and no reliance on
/// an encode/decode round-trip, which could never flush
/// them while this arm left the base untouched. Arms
/// are exhaustive on purpose: a new Horizon variant
/// must choose its canonicalisation here instead of
/// silently leaking.
fn canonicalise_definition(
    definition: BiomeSourceDefinition,
) -> BiomeSourceDefinition {
    match definition {
        BiomeSourceDefinition::Fixed(name) => {
            BiomeSourceDefinition::Fixed(canonical_biome_name(&name))
        }
        BiomeSourceDefinition::Checkerboard { biomes, scale } => {
            let biomes = match biomes {
                BiomeSet::Direct(names) => BiomeSet::Direct(
                    names.iter().map(|n| canonical_biome_name(n)).collect(),
                ),
                BiomeSet::Tag { name, members } => BiomeSet::Tag {
                    // Horizon's codec stores the tag name
                    // without its `#` marker (encode writes
                    // `#{name}`), so a hand-built `#is_overworld`
                    // / `#minecraft:is_overworld` is the same tag
                    // as the bare spelling: strip that one
                    // leading marker before canonicalising, or
                    // `bare_minecraft_name` refuses the `#` and
                    // the alias spelling leaks through untouched
                    // (and the encode refusal then names
                    // `#is_overworld`, not the canonical tag).
                    name: canonical_identifier_name(
                        name.strip_prefix('#').unwrap_or(&name),
                    ),
                    members: members
                        .iter()
                        .map(|n| canonical_biome_name(n))
                        .collect(),
                },
            };
            BiomeSourceDefinition::Checkerboard { biomes, scale }
        }
        BiomeSourceDefinition::MultiNoise(points) => {
            BiomeSourceDefinition::MultiNoise(
                points
                    .into_iter()
                    .map(|(point, name)| (point, canonical_biome_name(&name)))
                    .collect(),
            )
        }
        BiomeSourceDefinition::Preset { name, inline } => {
            BiomeSourceDefinition::Preset {
                name: canonical_identifier_name(&name),
                inline,
            }
        }
        BiomeSourceDefinition::Registered(id) => {
            BiomeSourceDefinition::Registered(canonical_identifier_name(&id))
        }
        // End carries no names and is already canonical.
        BiomeSourceDefinition::End => BiomeSourceDefinition::End,
        // Recurse structurally into the nested base (see
        // the doc above): aliases under a mapper flush
        // exactly like top-level ones.
        BiomeSourceDefinition::Mapped(source) => BiomeSourceDefinition::Mapped(
            Box::new(source.map_base(canonicalise_definition)),
        ),
    }
}

/// JSON validation Horizon's codec does not do, run on the
/// decoded document in [`decode_definition`] so its three
/// silent substitutions become loud
/// [`BiomeSourceLaneError::Decode`] errors at this lane's
/// boundary instead:
/// - `null` treated as absent: Horizon's `optional` filters
///   `null` out, so `"scale":null` silently defaulted to 2
///   and `"biomes":null` beside a preset silently selected
///   the preset. No field of a biome-source document is
///   nullable, so any `null` value anywhere in the document
///   refuses — except inside a mapper's opaque `config`
///   subtree, whose grammar is the mapper's own (a `null`
///   `config` itself still refuses). That exemption is
///   only the root `config` of a document that actually
///   decoded as a mapper (`mapper_root`): a `config` key
///   on a fixed/checkerboard/multi-noise document, inside
///   an inline entry, or in a mapper's nested `base` is
///   not mapper grammar, and its inner nulls refuse like
///   any other — previously every `config` key at any
///   depth was exempt, so a fixed document carrying
///   `"config":{"x":null}` decoded silently.
/// - Invalid inline multi-noise falling back to preset:
///   Horizon's codec tries the inline `biomes` list and, on
///   ANY failure (empty list, unknown biome, malformed
///   parameters), silently uses `preset` instead — a typo'd
///   inline list beside a valid preset decoded as the
///   preset, a different source than the document's author
///   wrote first. A present `biomes` is therefore decoded
///   on its own (same catalog, preset stripped) and its
///   failure propagates; only a valid inline list may win
///   over a preset, which is Horizon's documented
///   preference and stays.
/// - A mapper's nested `base` is validated the same way,
///   so neither substitution hides one level down — but
///   only a real mapper root's `base` (`mapper_root`): a
///   stray `base` key on a fixed/checkerboard/multi-noise
///   document is an unknown field Horizon's codec ignores
///   (like a null-free stray `config`), so an invalid
///   inline list inside it must not refuse a document
///   that decodes fine; previously any `base` key was
///   recursed into and over-refused such documents.
///   (Empty checkerboards are refused after decode
///   by [`reject_empty_checkerboard`], which also covers
///   holder-set/tag shapes resolving to no members.)
fn validate_definition_json(
    catalog: &BiomeSourceCatalog,
    json: &str,
    mapper_root: bool,
) -> Result<(), BiomeSourceLaneError> {
    fn reject_nulls(
        value: &serde_json::Value,
        exempt_root_config: bool,
    ) -> Result<(), BiomeSourceLaneError> {
        match value {
            serde_json::Value::Null => {
                Err(DecodeError::Field("null").into())
            }
            serde_json::Value::Array(values) => values
                .iter()
                .try_for_each(|value| reject_nulls(value, false)),
            serde_json::Value::Object(object) => {
                for (key, value) in object {
                    if value.is_null() {
                        return Err(DecodeError::Field("null").into());
                    }
                    // Only a real mapper root's `config` is
                    // opaque to this lane; its inner nulls
                    // are its own grammar. Any other
                    // `config` key is checked like the rest.
                    if !(exempt_root_config && key == "config") {
                        reject_nulls(value, false)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn validate_source(
        catalog: &BiomeSourceCatalog,
        value: &serde_json::Value,
        recurse_base: bool,
    ) -> Result<(), BiomeSourceLaneError> {
        let Some(object) = value.as_object() else {
            // Not an object: Horizon's codec refuses it;
            // nothing here can silently substitute.
            return Ok(());
        };
        let kind = object
            .get("type")
            .and_then(serde_json::Value::as_str)
            .and_then(bare_minecraft_name);
        if kind == Some("multi_noise") {
            if let Some(biomes) = object.get("biomes") {
                // Decode the inline list alone: its failure
                // is the document's failure, never a reason
                // to fall back to `preset`.
                let inline_only = serde_json::json!({
                    "type": "minecraft:multi_noise",
                    "biomes": biomes,
                });
                let inline_only = inline_only.to_string();
                catalog
                    .decode(&inline_only)
                    .map_err(|error| classify_decode_failure(&inline_only, error))?;
            }
        }
        // Only a real mapper root's `base` is a nested
        // source; a stray `base` elsewhere is an ignored
        // unknown field (its nulls still refuse above).
        // The nested base is never itself a mapper (the
        // codec refuses that), so it does not recurse.
        if recurse_base {
            if let Some(base) = object.get("base") {
                validate_source(catalog, base, false)?;
            }
        }
        Ok(())
    }
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(DecodeError::from)?;
    reject_nulls(&value, mapper_root)?;
    validate_source(catalog, &value, mapper_root)
}

/// Name the document shapes Horizon's codec refuses
/// with a generic error, once it has refused them:
/// a checkerboard `#tag` set (this lane registers no tags,
/// so it always fails), and an inline biome holder object
/// where an id string belongs. Classification runs only on
/// a decode failure and only re-labels it — a document the
/// codec accepts is untouched, and a failure with neither
/// shape keeps Horizon's original [`DecodeError`] — so
/// error precedence and every success path are exactly the
/// codec's. The scan mirrors the codec's own reach: the
/// root source, plus a nested `base` only when the root is
/// not a vanilla kind (a stray `base` on a fixed document
/// is an ignored unknown field and must not re-label its
/// real failure), and holder-set objects only in the
/// `neoforge:` grammar the codec actually reads.
fn classify_decode_failure(
    json: &str,
    error: DecodeError,
) -> BiomeSourceLaneError {
    // Sequential scan, not `find_map`: the codec resolves
    // holder-set entries in order and stops at the first
    // failure, so an earlier entry it refuses for a
    // non-classifiable reason (unknown biome, non-string
    // list entry, malformed holder-set object) must block
    // re-labelling the failure as a later entry's `#tag`
    // or inline holder — the document would still fail at
    // that earlier entry even if the tag were registered.
    // `Clean` means this subtree resolves as far as the
    // scan can tell (known biome, `any`, empty `or`/`and`),
    // so a later sibling may still classify.
    enum Scan {
        Clean,
        Blocked,
        Found(BiomeSourceLaneError),
    }
    fn scan(value: &serde_json::Value) -> Scan {
        match value {
            serde_json::Value::String(name) if name.starts_with('#') => {
                Scan::Found(BiomeSourceLaneError::UnregisteredBiomeTag(
                    name.to_owned(),
                ))
            }
            serde_json::Value::String(name)
                if bedrock_id_for_resolved_name(name).is_ok() =>
            {
                Scan::Clean
            }
            serde_json::Value::String(_) => Scan::Blocked,
            // A plain list holds id strings only: an object
            // entry is an inline holder, anything else
            // non-string blocks like an unknown biome.
            serde_json::Value::Array(values) => {
                for value in values {
                    match value {
                        serde_json::Value::String(_) => match scan(value) {
                            Scan::Clean => {}
                            blocked_or_found => return blocked_or_found,
                        },
                        serde_json::Value::Object(_) => {
                            return Scan::Found(
                                BiomeSourceLaneError::InlineBiomeHolder(
                                    "biomes[]",
                                ),
                            );
                        }
                        _ => return Scan::Blocked,
                    }
                }
                Scan::Clean
            }
            serde_json::Value::Object(object) => {
                let kind = object
                    .get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                match kind.strip_prefix("neoforge:").unwrap_or(kind) {
                    "any" => Scan::Clean,
                    "or" | "and" => {
                        let Some(values) = object
                            .get("values")
                            .and_then(serde_json::Value::as_array)
                        else {
                            return Scan::Blocked;
                        };
                        for value in values {
                            match scan(value) {
                                Scan::Clean => {}
                                blocked_or_found => {
                                    return blocked_or_found;
                                }
                            }
                        }
                        Scan::Clean
                    }
                    "not" => object
                        .get("value")
                        .map_or(Scan::Blocked, scan),
                    // An inline holder-set object in a grammar
                    // the codec does not read.
                    _ => Scan::Found(
                        BiomeSourceLaneError::InlineBiomeHolder("biomes"),
                    ),
                }
            }
            _ => Scan::Blocked,
        }
    }
    fn holder_set(value: &serde_json::Value) -> Option<BiomeSourceLaneError> {
        match scan(value) {
            Scan::Found(error) => Some(error),
            Scan::Clean | Scan::Blocked => None,
        }
    }
    fn source(
        value: &serde_json::Value,
        allow_base: bool,
    ) -> Option<BiomeSourceLaneError> {
        let object = value.as_object()?;
        let kind = object
            .get("type")
            .and_then(serde_json::Value::as_str)
            .and_then(bare_minecraft_name);
        match kind {
            Some("fixed") => object
                .get("biome")
                .filter(|biome| biome.is_object())
                .map(|_| BiomeSourceLaneError::InlineBiomeHolder("biome")),
            Some("checkerboard") => object.get("biomes").and_then(holder_set),
            Some("multi_noise") => {
                // Sequential, like the holder-set scan and
                // Horizon's `inline`: entries decode in
                // order, `parameters` before `biome`, so an
                // earlier entry the codec refuses for any
                // other reason (unknown/non-string biome,
                // malformed parameters, non-object entry)
                // blocks re-labelling a later entry's
                // inline holder — and malformed parameters
                // in the holder's own entry fail first.
                // Parameters are checked with Horizon's own
                // decoder, not a local copy of its grammar.
                let entries = object.get("biomes")?.as_array()?;
                for entry in entries {
                    let entry = entry.as_object()?;
                    let parameters = entry.get("parameters")?;
                    horizon_world::worldgen::climate::decode_parameter_point(
                        &parameters.to_string(),
                    )
                    .ok()?;
                    match entry.get("biome")? {
                        biome if biome.is_object() => {
                            return Some(
                                BiomeSourceLaneError::InlineBiomeHolder(
                                    "biomes[].biome",
                                ),
                            );
                        }
                        serde_json::Value::String(name)
                            if bedrock_id_for_resolved_name(name).is_ok() => {}
                        _ => return None,
                    }
                }
                None
            }
            // the_end carries no biome field; a stray `base`
            // on any vanilla kind is ignored by the codec.
            Some("the_end") => None,
            // Mapper or registered root: only a mapper's
            // nested `base` is a real nested source, and a
            // mapper document always carries its `config`
            // object beside it — require both, so a stray
            // `base` on a registered source cannot re-label
            // that source's own failure. The codec dispatches
            // mapper types by full id after the four vanilla
            // kinds, so a mapper id may sit in any namespace
            // — bare / `:mapper` / `minecraft:mapper` reach
            // this arm exactly like `modid:mapper`, instead
            // of falling into the vanilla-kind refusal above
            // merely for spelling the default namespace.
            _ if allow_base && object.contains_key("config") => object
                .get("base")
                .and_then(|base| source(base, false)),
            _ => None,
        }
    }
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|value| source(&value, true))
        .unwrap_or_else(|| BiomeSourceLaneError::Decode(error))
}

#[cfg(all(test, feature = "g1-tests"))]
mod classify_mapper_namespace_tests {
    use super::*;

    #[test]
    fn mapper_shaped_root_classifies_nested_base_in_any_namespace() {
        // Regression: classification recursed into a nested
        // `base` only for foreign-namespace roots, so the
        // same mapper-shaped document lost its typed refusal
        // when the mapper id spelled the default namespace
        // (bare / `:mapper` / `minecraft:mapper` all
        // normalise to one id in Horizon's codec, which
        // dispatches mapper types after the vanilla kinds
        // regardless of namespace).
        for kind in ["mapper", ":mapper", "minecraft:mapper", "modid:mapper"] {
            let json = format!(
                r##"{{"type":"{kind}","config":{{}},"base":{{"type":"minecraft:checkerboard","biomes":"#minecraft:is_ocean"}}}}"##
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_ocean"
                ),
                "kind {kind}"
            );
        }
        // The nested inline-holder shape classifies through
        // a default-namespace mapper root too.
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:mapper","config":{},"base":{"type":"minecraft:fixed","biome":{"biome":"minecraft:plains"}}}"#
            ),
            Err(BiomeSourceLaneError::InlineBiomeHolder("biome"))
        ));
        // Without the `config` half of the mapper shape the
        // nested tag must not re-label the root's own
        // unknown-source failure.
        assert!(matches!(
            decode_definition(
                r##"{"type":"minecraft:mapper","base":{"type":"minecraft:checkerboard","biomes":"#minecraft:is_ocean"}}"##
            ),
            Err(BiomeSourceLaneError::Decode(_))
        ));
        // A vanilla kind carrying both stray fields still
        // decodes as itself: its `base` is an ignored
        // unknown field, never a nested source.
        assert!(matches!(
            decode_definition(
                r##"{"type":"minecraft:the_end","config":{},"base":{"type":"minecraft:checkerboard","biomes":"#minecraft:is_ocean"}}"##
            ),
            Ok(BiomeSourceDefinition::End)
        ));
        // And a failing vanilla kind keeps its own failure
        // instead of the stray base's tag.
        assert!(matches!(
            decode_definition(
                r##"{"type":"minecraft:fixed","biome":"minecraft:no_such_biome","config":{},"base":{"type":"minecraft:checkerboard","biomes":"#minecraft:is_ocean"}}"##
            ),
            Err(BiomeSourceLaneError::Decode(_))
        ));
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod classify_holder_set_precedence_tests {
    use super::*;

    #[test]
    fn earlier_unclassifiable_entry_blocks_later_tag_or_holder() {
        // The codec resolves holder-set entries in order:
        // an unknown biome (or non-string entry) before a
        // `#tag` / inline holder is the failure, so the
        // later shape must not re-label it — registering
        // the tag would not make these documents decode.
        for json in [
            r##"{"type":"minecraft:checkerboard","biomes":["minecraft:nope","#minecraft:is_ocean"]}"##,
            r##"{"type":"minecraft:checkerboard","biomes":[123,"#minecraft:is_ocean"]}"##,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:nope",{"temperature":0.5}]}"#,
            r##"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":["minecraft:nope","#minecraft:is_ocean"]}}"##,
            r##"{"type":"checkerboard","biomes":{"type":"neoforge:and","values":[{"type":"neoforge:or","values":["minecraft:nope"]},"#minecraft:is_ocean"]}}"##,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
        // Controls: a known biome before the tag/holder
        // resolves cleanly, so the later shape is still
        // the classified failure, in a plain list and
        // nested inside holder-set objects alike.
        for json in [
            r##"{"type":"minecraft:checkerboard","biomes":["minecraft:plains","#minecraft:is_ocean"]}"##,
            r##"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":[{"type":"neoforge:or","values":["minecraft:plains"]},"#minecraft:is_ocean"]}}"##,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_ocean"
                ),
                "json {json}"
            );
        }
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains",{"temperature":0.5}]}"#
            ),
            Err(BiomeSourceLaneError::InlineBiomeHolder("biomes[]"))
        ));
    }

    #[test]
    fn multi_noise_holder_yields_to_earlier_entry_failure() {
        // Horizon's inline decoder walks entries in order,
        // parameters before biome: an earlier entry it
        // refuses for a non-holder reason is the failure,
        // so a later entry's inline holder must not
        // re-label it (the old `find_map` scan did).
        let parameters = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        let holder =
            format!(r#"{{"parameters":{parameters},"biome":{{"temperature":0.5}}}}"#);
        for json in [
            // Unknown / non-string biome in an earlier entry.
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:nope"}},{holder}]}}"#
            ),
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":123}},{holder}]}}"#
            ),
            // Non-object earlier entry.
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":[123,{holder}]}}"#
            ),
            // Malformed parameters in an earlier entry, and
            // in the holder's own entry (decoded first).
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{{"temperature":0.0}},"biome":"minecraft:plains"}},{holder}]}}"#
            ),
            r#"{"type":"minecraft:multi_noise","biomes":[{"parameters":{"temperature":0.0},"biome":{"temperature":0.5}}]}"#
                .to_owned(),
            // Missing parameters in the holder's own entry.
            r#"{"type":"minecraft:multi_noise","biomes":[{"biome":{"temperature":0.5}}]}"#
                .to_owned(),
        ] {
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
        // Control: a clean earlier entry leaves the holder
        // as the classified failure.
        let json = format!(
            r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:plains"}},{holder}]}}"#
        );
        assert!(
            matches!(
                decode_definition(&json),
                Err(BiomeSourceLaneError::InlineBiomeHolder(
                    "biomes[].biome"
                ))
            ),
            "json {json}"
        );
    }
}

/// Decode a vanilla-shaped biome-source JSON document
/// (`{"type":"minecraft:fixed","biome":"minecraft:desert"}`,
/// checkerboard, `the_end`, multi-noise inline/preset)
/// with Horizon's own codec over [`bedrock_biome_catalog`],
/// canonicalising Bedrock alias spellings (pass23; see
/// [`canonical_biome_name`]).
/// Unknown/foreign biomes, unknown sources and
/// out-of-range scales are [`BiomeSourceLaneError::Decode`],
/// never a substituted source. Two refusals are typed
/// instead (see [`classify_decode_failure`]): a checkerboard
/// `#tag` set is [`BiomeSourceLaneError::UnregisteredBiomeTag`]
/// naming the tag (no tags are registered or bundled), and
/// an inline biome holder object is
/// [`BiomeSourceLaneError::InlineBiomeHolder`] naming the
/// field. So are the codec's three
/// silent substitutions, refused before/after it runs
/// (see [`validate_definition_json`] and
/// [`reject_empty_checkerboard`]): a `null` field, an
/// invalid inline multi-noise `biomes` list beside a
/// preset, and an empty checkerboard.
pub fn decode_definition(
    json: &str,
) -> Result<BiomeSourceDefinition, BiomeSourceLaneError> {
    let catalog = bedrock_biome_catalog();
    // Decode first so the null check knows whether the
    // root `config` is a real mapper's opaque subtree or
    // an unrelated key on another source kind; the
    // substitutions validation refuses (null-as-absent,
    // invalid-inline-fallback) all decode successfully, so
    // validating the decoded document still catches them,
    // and documents the codec itself refuses error there.
    let decoded = catalog
        .decode(json)
        .map_err(|error| classify_decode_failure(json, error))?;
    validate_definition_json(
        &catalog,
        json,
        matches!(decoded, BiomeSourceDefinition::Mapped(_)),
    )?;
    let definition = canonicalise_definition(decoded);
    // The codec already refused an out-of-range JSON scale
    // as `Decode` above; this re-checks the invariant at
    // this lane's boundary so no decoded definition can
    // carry a masked-shift alias scale onward.
    reject_invalid_checkerboard_scale(&definition)?;
    reject_empty_checkerboard(&definition)?;
    Ok(definition)
}

/// Encode a definition to its canonical JSON document:
/// canonicalise, then encode with Horizon's codec.
/// [`canonicalise_definition`] recurses into a mapped
/// source's nested base, so no Bedrock alias spelling
/// (`minecraft:hell`, `minecraft:soulsand_valley`)
/// survives into encoded output at any nesting level,
/// and preset / registered / tag spellings are likewise
/// canonical before encoding — the first (only) encode
/// is the canonical document, with no decode/re-encode
/// round-trip and no JSON string rewriting. Horizon's
/// `encode` re-decodes its own output for validation,
/// so an unknown biome/source still refuses here; a
/// checkerboard Tag set refuses before encode with
/// [`BiomeSourceLaneError::UnregisteredBiomeTag`],
/// since the codec's `"#name"` document would drop
/// its members entirely and this lane registers no
/// tags to resolve them against.
/// A registered source refuses exactly as
/// [`resolve_definition`] refuses it — same
/// `Resolved(Registered("unknown biome source <id>"))`
/// naming the canonical id — including a bare alias of
/// a built-in type (`Registered("the_end")`): the codec
/// would encode that as the End document and re-decode
/// it as `End`, silently changing the arm, while
/// resolve looks `minecraft:the_end` up as a registered
/// source and refuses it. Encode must not succeed (or
/// fail as a missing-field `Decode`, for
/// `fixed`/`checkerboard`/`multi_noise`) where resolve
/// refuses. A malformed registered id (uppercase, empty
/// path, a second colon) likewise refuses with
/// resolve's `unknown biome source <id-as-written>`,
/// not the codec's `invalid registry identifier`
/// `Decode`: no document can name such a source, and
/// canonicalisation leaves the malformed spelling
/// untouched, so both routes name the same id.
/// `pub(crate)` production. Live caller:
/// [`definition_from_config_json`] encodes every
/// config-supplied JSON definition to its canonical
/// document before routing it. The encoded JSON is
/// never rendered into server.properties (that grammar
/// is `flat-biome=desert`, `checkerboard-biomes=
/// scale=2;desert,plains`; config stores the canonical
/// properties form), so encode is a validation /
/// canonicalisation step on the config route, not a
/// properties renderer.
pub(crate) fn encode_definition(
    definition: &BiomeSourceDefinition,
) -> Result<String, BiomeSourceLaneError> {
    // Horizon's encode re-decodes its output, but its codec
    // accepts an empty checkerboard, so that refusal is
    // this lane's (see `reject_empty_checkerboard`). An
    // out-of-range scale refuses first, naming it (see
    // `reject_invalid_checkerboard_scale`), instead of
    // surfacing as a bare codec `Decode` — and is never
    // clamped into range to make the document encodable.
    reject_invalid_checkerboard_scale(definition)?;
    reject_empty_checkerboard(definition)?;
    let canonical = canonicalise_definition(definition.clone());
    // The registered id a definition carries, at the root
    // or in a mapper's nested base (reached structurally
    // through `map_base`, as `tag_name` below does).
    fn registered_id(
        definition: &BiomeSourceDefinition,
    ) -> Option<String> {
        match definition {
            BiomeSourceDefinition::Registered(id) => Some(id.clone()),
            BiomeSourceDefinition::Mapped(source) => {
                let mut found = None;
                let _ = (**source).clone().map_base(|base| {
                    found = registered_id(&base);
                    base
                });
                found
            }
            _ => None,
        }
    }
    // A bare/empty-namespace alias canonicalises to a
    // built-in type id, which Horizon's codec encodes as
    // that built-in's document: `the_end` re-decodes as
    // `End` (encode would succeed and change the arm),
    // the rest fail re-decode on their missing fields.
    // Resolve instead looks the canonical id up as a
    // registered source and refuses it as unknown, so
    // refuse here with resolve's exact error; no
    // document can name a registered source by a
    // built-in type id, whatever is installed.
    if let Some(id) = registered_id(&canonical) {
        if matches!(
            id.as_str(),
            "minecraft:fixed"
                | "minecraft:checkerboard"
                | "minecraft:the_end"
                | "minecraft:multi_noise"
        ) {
            return Err(BiomeSourceLaneError::Resolved(
                BiomeSourceError::Registered(format!(
                    "unknown biome source {id}"
                )),
            ));
        }
    }
    // The encode-side twin of decode's #tag refusal:
    // Horizon's codec encodes a Tag set as only
    // `"#name"` -- its members are dropped from the
    // document entirely -- and this lane's catalog
    // registers no tags, so refuse a hand-built tag
    // checkerboard here, before encode, naming the
    // tag the same way decode does. Relying on the
    // codec's re-decode of that memberless document
    // failing would mask any other codec error as
    // this refusal, and would silently drop members
    // differing from a registered membership if tags
    // were ever registered.
    // The tag may sit in a mapper's nested base, not
    // only at the root — reach it structurally through
    // `map_base` (clone, as the other boundary checks
    // do) instead of matching the root alone and
    // losing the typed refusal one level down. A
    // hand-built name may also carry its `#` already
    // (`#minecraft:is_overworld`, bare `#is_overworld`,
    // or `minecraft:#is_overworld`); canonicalisation
    // strips a leading marker and namespaces the bare
    // spelling, and this naming strips any marker left
    // (leading, or right after the namespace colon) and
    // supplies the default namespace a bare/empty-
    // namespace spelling implies, so the refusal names
    // one canonical tag, never `##…` and never a bare
    // `#is_overworld` — an interior `#` is part of the
    // written name and must survive, or the refusal
    // would name a different tag (`is#overworld` ->
    // `isoverworld`).
    fn tag_name(definition: &BiomeSourceDefinition) -> Option<String> {
        match definition {
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag { name, .. },
                ..
            } => Some(match name.trim_start_matches('#').split_once(':') {
                Some((namespace, path)) => format!(
                    "#{}:{}",
                    if namespace.is_empty() {
                        "minecraft"
                    } else {
                        namespace
                    },
                    path.trim_start_matches('#')
                ),
                None => format!(
                    "#minecraft:{}",
                    name.trim_start_matches('#')
                ),
            }),
            BiomeSourceDefinition::Mapped(source) => {
                let mut found = None;
                let _ = (**source).clone().map_base(|base| {
                    found = tag_name(&base);
                    base
                });
                found
            }
            _ => None,
        }
    }
    if let Some(tag) = tag_name(&canonical) {
        return Err(
            BiomeSourceLaneError::UnregisteredBiomeTag(tag),
        );
    }
    bedrock_biome_catalog().encode(&canonical).map_err(|error| {
        // An unknown registered source is the same
        // failure resolve reports, so it keeps resolve's
        // variant and payload instead of surfacing as a
        // codec `Decode` only on the encode route (a bare
        // `Registered("chaos")` canonicalises to
        // `minecraft:chaos` on both routes and must refuse
        // identically on both). Its malformed twin is the
        // same refusal one step earlier: the codec's
        // re-decode rejects `Registered("Chaos")` /
        // `Registered("")` / `Registered("a:b:c")` as an
        // invalid registry identifier, while resolve's
        // table lookup simply finds no such source and
        // reports it unknown, naming the id as written
        // (canonicalisation leaves malformed spellings
        // untouched). Only those two exact refusals for
        // this id are remapped: any other codec failure
        // for a registered id (e.g. an installed source
        // whose biomes this catalog does not carry, or a
        // malformed mapper id around a valid registered
        // base, whose message names a different id) stays
        // `Decode`, unmasked.
        if let (Some(id), DecodeError::Registry(message)) =
            (registered_id(&canonical), &error)
        {
            if *message == format!("unknown biome source {id}")
                || *message
                    == format!("invalid registry identifier: {id}")
            {
                return BiomeSourceLaneError::Resolved(
                    BiomeSourceError::Registered(format!(
                        "unknown biome source {id}"
                    )),
                );
            }
        }
        BiomeSourceLaneError::Decode(error)
    })
}

#[cfg(all(test, feature = "g1-tests"))]
mod encode_registered_alias_consistency_tests {
    use super::*;

    /// Encode-truth pin: `encode_definition` emits the
    /// Horizon JSON document, never the
    /// server.properties grammar. Its production caller
    /// is `definition_from_config_json` (config JSON
    /// form of `flat-biome` / `checkerboard-biomes`),
    /// which encodes for canonicalisation/validation;
    /// the stored config form stays properties grammar.
    /// The header must keep stating that truth.
    #[test]
    fn encode_json_is_not_properties_grammar_no_config_caller_owed(
    ) {
        let fixed = encode_definition(
            &BiomeSourceDefinition::Fixed(
                "minecraft:desert".to_owned(),
            ),
        )
        .unwrap();
        assert!(
            fixed.starts_with('{') && fixed.ends_with('}'),
            "encode must emit a JSON document: {fixed}"
        );
        assert!(
            fixed.contains("\"type\":\"minecraft:fixed\""),
            "fixed JSON document: {fixed}"
        );
        assert_ne!(fixed, "desert");
        assert_ne!(fixed, "flat-biome=desert");
        let board = encode_definition(
            &BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:desert".to_owned(),
                    "minecraft:plains".to_owned(),
                ]),
                scale: 2,
            },
        )
        .unwrap();
        assert!(
            board.starts_with('{') && board.ends_with('}')
                && board.contains(
                    "\"type\":\"minecraft:checkerboard\""
                ),
            "checkerboard JSON document: {board}"
        );
        assert_ne!(board, "scale=2;desert,plains");
        assert_ne!(
            board, "checkerboard-biomes=scale=2;desert,plains"
        );
        // Header truth, checked on the header alone so
        // this test's own literals cannot satisfy it.
        const SOURCE: &str = include_str!("biome_source.rs");
        let header = SOURCE
            .split("\nuse std::collections")
            .next()
            .unwrap();
        for truth in [
            "LIVE via config",
            "definition_from_config_json",
            "NOT the server.properties grammar",
            "UnsupportedDefinitionArm",
        ] {
            assert!(
                header.contains(truth),
                "module header lost encode truth: {truth}"
            );
        }
        // Stale owed-caller claims, built from pieces
        // so this pin does not itself reintroduce them.
        for stale in [
            ["encode caller is ", "still owed"].concat(),
            ["encode caller is ", "owed in `config`"].concat(),
            ["while that caller ", "is owed"].concat(),
            ["pending ", "config"].concat(),
            ["config lane ", "that follows wires it"].concat(),
        ] {
            assert!(
                !SOURCE.contains(&stale),
                "stale encode-caller claim returned: {stale}"
            );
        }
    }

    /// Tag-set refusal parity between encode and resolve.
    /// `encode_definition` is already `pub(crate)`
    /// production (not `#[cfg(test)]`), but grep of
    /// src+crates finds no production caller outside
    /// this file -- only truthful comments in `config`
    /// naming it as callerless -- so it stays compiled,
    /// not live, and no visibility change is made here.
    /// No `config` caller is owed: the JSON document
    /// is not the server.properties grammar (pinned
    /// above). What must not drift meanwhile is the
    /// refusal contract: the shared pre-checks (scale, then
    /// empty members) refuse a tag set on both routes
    /// with the exact same error, whatever spelling the
    /// tag name carries -- marker-doubled, marker after
    /// the namespace colon, empty, malformed, or
    /// whitespace-bearing names included, since neither
    /// pre-check reads the name -- and scale outranks
    /// empty on both, at either scale extreme. The one
    /// deliberate non-parity is pinned beside it: a
    /// non-empty tag at a valid scale resolves from its
    /// members, while encode refuses
    /// `UnregisteredBiomeTag`, since its document would
    /// drop those members. That split is member-blind
    /// on the encode side and member-carrying on the
    /// resolve side: unknown/malformed members still
    /// refuse encode as the same unregistered tag
    /// (never a codec unknown-biome `Decode`, never
    /// leaking a member), while resolve carries them
    /// and only the possible-biomes report refuses,
    /// naming the member -- exactly as the Direct
    /// unknown-member pin splits, one arm over. The
    /// same member split holds under a malformed tag
    /// name at a valid scale: encode refuses naming
    /// the malformed tag as written (marker/namespace
    /// supplied only), while resolve -- which never
    /// reads the name, only the members -- still
    /// carries exactly those members, so a malformed
    /// name neither becomes a shared refusal once the
    /// pre-checks pass nor masks the member report.
    /// Member-blindness extends to member count,
    /// duplicates/spellings, alias and malformed
    /// members at either boundary scale, while
    /// resolve carries each list canonicalised.
    #[test]
    fn tag_encode_resolve_shared_refusal_parity() {
        for name in [
            "is_overworld",
            "#is_overworld",
            ":is_overworld",
            "minecraft:is_overworld",
            "modid:is_overworld",
            "minecraft:#is_overworld",
            "#:is_overworld",
            "##is_overworld",
            "",
            "#",
            "Is_Overworld",
            " is_overworld ",
            "a:b:c",
        ] {
            for (members, scale, expected) in [
                (
                    Vec::new(),
                    0,
                    "Checkerboard(EmptyBiomes)".to_owned(),
                ),
                (
                    Vec::new(),
                    62,
                    "Checkerboard(EmptyBiomes)".to_owned(),
                ),
                (
                    Vec::new(),
                    63,
                    "InvalidCheckerboardScale(63)".to_owned(),
                ),
                (
                    vec!["minecraft:plains".to_owned()],
                    -1,
                    "InvalidCheckerboardScale(-1)".to_owned(),
                ),
                (
                    vec!["minecraft:plains".to_owned()],
                    i32::MAX,
                    format!(
                        "InvalidCheckerboardScale({})",
                        i32::MAX
                    ),
                ),
                (
                    Vec::new(),
                    -1,
                    "InvalidCheckerboardScale(-1)".to_owned(),
                ),
                (
                    Vec::new(),
                    i32::MIN,
                    format!(
                        "InvalidCheckerboardScale({})",
                        i32::MIN
                    ),
                ),
                (
                    vec!["minecraft:plains".to_owned()],
                    63,
                    "InvalidCheckerboardScale(63)".to_owned(),
                ),
                (
                    vec!["minecraft:plains".to_owned()],
                    i32::MIN,
                    format!(
                        "InvalidCheckerboardScale({})",
                        i32::MIN
                    ),
                ),
            ] {
                let definition =
                    BiomeSourceDefinition::Checkerboard {
                        biomes: BiomeSet::Tag {
                            name: name.to_owned(),
                            members,
                        },
                        scale,
                    };
                let encode_err =
                    encode_definition(&definition)
                        .unwrap_err();
                let resolve_err = resolve_definition(
                    &definition,
                    &BTreeMap::new(),
                    42,
                )
                .unwrap_err();
                assert_eq!(
                    format!("{encode_err:?}"),
                    expected,
                    "tag {name:?} scale {scale} encode"
                );
                assert_eq!(
                    format!("{resolve_err:?}"),
                    expected,
                    "tag {name:?} scale {scale} resolve"
                );
                assert_eq!(
                    format!("{encode_err:?}"),
                    format!("{resolve_err:?}"),
                    "tag {name:?} scale {scale}: \
                     encode/resolve must agree"
                );
            }
        }
        // Boundary control: non-empty members at the
        // valid boundary scales reach the routes' one
        // deliberate split -- resolve samples the
        // members, encode refuses the unregistered tag
        // naming it canonically -- never a shared
        // pre-check refusal masking either outcome.
        for (name, expected_tag) in [
            ("is_overworld", "#minecraft:is_overworld"),
            ("#is_overworld", "#minecraft:is_overworld"),
            (":is_overworld", "#minecraft:is_overworld"),
            (
                "minecraft:is_overworld",
                "#minecraft:is_overworld",
            ),
            ("modid:is_overworld", "#modid:is_overworld"),
        ] {
            for scale in [0, 62] {
                let definition =
                    BiomeSourceDefinition::Checkerboard {
                        biomes: BiomeSet::Tag {
                            name: name.to_owned(),
                            members: vec![
                                "minecraft:plains".to_owned(),
                                "minecraft:desert".to_owned(),
                            ],
                        },
                        scale,
                    };
                assert!(
                    matches!(
                        encode_definition(&definition),
                        Err(BiomeSourceLaneError::
                            UnregisteredBiomeTag(ref tag))
                            if tag == expected_tag
                    ),
                    "tag {name:?} scale {scale} encode"
                );
                assert!(
                    resolve_definition(
                        &definition,
                        &BTreeMap::new(),
                        42,
                    )
                    .is_ok(),
                    "tag {name:?} scale {scale} resolve"
                );
            }
        }
        // Member facet of the same deliberate split:
        // valid scale, non-empty, but a member no
        // catalog carries. Encode refuses the tag
        // itself, member-blind -- the identical
        // `UnregisteredBiomeTag`, no member leaked,
        // never the codec's unknown-biome `Decode` a
        // Direct board gives -- while resolve carries
        // the written members (Horizon's checkerboard
        // constructor checks only emptiness) and the
        // possible-biomes report is where the unknown
        // member refuses, by name, never dropped.
        for member in ["minecraft:nope", "Not A Biome"] {
            let definition =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: "is_overworld".to_owned(),
                        members: vec![
                            "minecraft:plains".to_owned(),
                            member.to_owned(),
                        ],
                    },
                    scale: 2,
                };
            let encode_err =
                encode_definition(&definition).unwrap_err();
            assert_eq!(
                format!("{encode_err:?}"),
                "UnregisteredBiomeTag(\"#minecraft:is_overworld\")",
                "tag parity: unknown member {member:?} encode"
            );
            assert!(
                !format!("{encode_err:?}").contains(member),
                "member {member:?} leaked into {encode_err:?}"
            );
            let resolved = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .expect("resolve carries written tag members");
            assert!(
                matches!(
                    possible_bedrock_ids_resolved(&resolved),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == member
                ),
                "tag parity: unknown member {member:?} possible"
            );
        }
        // Malformed-name facet of the same split: at a
        // valid scale with non-empty members the shared
        // pre-checks above pass, and the routes part --
        // encode refuses `UnregisteredBiomeTag` naming
        // the malformed tag as written (only a leading
        // marker is stripped and the implied namespace
        // supplied; uppercase, whitespace, a second
        // colon, an empty path, and an interior `#`
        // all survive, never normalised into a
        // registrable-looking tag), member-blind, while
        // resolve ignores the name entirely and carries
        // exactly the written members. An unknown
        // member under a malformed name still refuses
        // only at the possible-biomes report, by member
        // name -- the malformed tag name masks neither
        // route's member handling.
        for (name, expected_tag) in [
            ("", "#minecraft:"),
            ("#", "#minecraft:"),
            (":", "#minecraft:"),
            ("minecraft:", "#minecraft:"),
            ("Is_Overworld", "#minecraft:Is_Overworld"),
            (
                "minecraft:Is_Overworld",
                "#minecraft:Is_Overworld",
            ),
            (" is_overworld ", "#minecraft: is_overworld "),
            ("a:b:c", "#a:b:c"),
            ("##is_overworld", "#minecraft:is_overworld"),
            ("#:is_overworld", "#minecraft:is_overworld"),
            (
                "minecraft:#is_overworld",
                "#minecraft:is_overworld",
            ),
            ("Minecraft:is_overworld", "#Minecraft:is_overworld"),
            ("is#overworld", "#minecraft:is#overworld"),
        ] {
            let definition =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: name.to_owned(),
                        members: vec![
                            "minecraft:plains".to_owned(),
                            "minecraft:desert".to_owned(),
                        ],
                    },
                    scale: 2,
                };
            let encode_err =
                encode_definition(&definition).unwrap_err();
            assert_eq!(
                format!("{encode_err:?}"),
                format!(
                    "UnregisteredBiomeTag({expected_tag:?})"
                ),
                "malformed tag {name:?} encode"
            );
            for member in
                ["minecraft:plains", "minecraft:desert"]
            {
                assert!(
                    !format!("{encode_err:?}")
                        .contains(member),
                    "member {member:?} leaked into \
                     {encode_err:?} for tag {name:?}"
                );
            }
            let resolved = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .expect("resolve ignores malformed tag name");
            assert_eq!(
                possible_java_names_resolved(&resolved)
                    .unwrap(),
                vec![
                    "minecraft:desert".to_owned(),
                    "minecraft:plains".to_owned(),
                ],
                "malformed tag {name:?} resolve members"
            );
            // Unknown member, same malformed name:
            // encode refusal is byte-identical (member-
            // blind) and resolve still carries the
            // members, refusing only at the report.
            let unknown =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: name.to_owned(),
                        members: vec![
                            "minecraft:plains".to_owned(),
                            "minecraft:nope".to_owned(),
                        ],
                    },
                    scale: 2,
                };
            assert_eq!(
                format!(
                    "{:?}",
                    encode_definition(&unknown)
                        .unwrap_err()
                ),
                format!("{encode_err:?}"),
                "malformed tag {name:?} unknown-member \
                 encode must match"
            );
            let resolved = resolve_definition(
                &unknown,
                &BTreeMap::new(),
                42,
            )
            .expect("resolve carries unknown member");
            assert!(
                matches!(
                    possible_bedrock_ids_resolved(&resolved),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == "minecraft:nope"
                ),
                "malformed tag {name:?} unknown member \
                 possible"
            );
        }
        // Member-blindness is total, not just unknown-
        // member-deep: at either valid boundary scale,
        // a single alias member, duplicate members in
        // mixed spellings, and a malformed member all
        // give the byte-identical malformed-tag encode
        // refusal above -- encode reads neither the
        // members nor (within range) the scale -- while
        // resolve carries each list as written
        // (canonicalised): the alias reports under its
        // canonical name, duplicates/spellings collapse
        // to the one set, and the malformed member
        // refuses only at the possible-biomes report,
        // naming it, never the malformed tag.
        for (name, expected_tag) in [
            ("", "#minecraft:"),
            ("Is_Overworld", "#minecraft:Is_Overworld"),
            ("a:b:c", "#a:b:c"),
        ] {
            for scale in [0, 62] {
                for (members, expected) in [
                    (
                        vec!["hell".to_owned()],
                        Ok(vec![
                            "minecraft:nether_wastes"
                                .to_owned(),
                        ]),
                    ),
                    (
                        vec![
                            "plains".to_owned(),
                            "minecraft:plains".to_owned(),
                            ":plains".to_owned(),
                            "minecraft:desert".to_owned(),
                            "desert".to_owned(),
                        ],
                        Ok(vec![
                            "minecraft:desert".to_owned(),
                            "minecraft:plains".to_owned(),
                        ]),
                    ),
                    (
                        vec![
                            "minecraft:plains".to_owned(),
                            "Not A Biome".to_owned(),
                        ],
                        Err("Not A Biome".to_owned()),
                    ),
                ] {
                    let definition =
                        BiomeSourceDefinition::Checkerboard {
                            biomes: BiomeSet::Tag {
                                name: name.to_owned(),
                                members,
                            },
                            scale,
                        };
                    assert_eq!(
                        format!(
                            "{:?}",
                            encode_definition(&definition)
                                .unwrap_err()
                        ),
                        format!(
                            "UnregisteredBiomeTag(\
                             {expected_tag:?})"
                        ),
                        "malformed tag {name:?} scale \
                         {scale} member-blind encode"
                    );
                    let resolved = resolve_definition(
                        &definition,
                        &BTreeMap::new(),
                        42,
                    )
                    .expect(
                        "resolve carries malformed-tag \
                         members",
                    );
                    match expected {
                        Ok(names) => assert_eq!(
                            possible_java_names_resolved(
                                &resolved,
                            )
                            .unwrap(),
                            names,
                            "malformed tag {name:?} \
                             scale {scale} resolve \
                             members"
                        ),
                        Err(member) => assert!(
                            matches!(
                                possible_bedrock_ids_resolved(
                                    &resolved,
                                ),
                                Err(BiomeSourceLaneError::
                                    UnknownJavaBiome(
                                        ref got
                                    )) if *got == member
                            ),
                            "malformed tag {name:?} \
                             scale {scale} malformed \
                             member possible"
                        ),
                    }
                }
            }
        }
    }

    /// Bare-alias round-trips and encode/resolve agreement
    /// for every identifier-bearing arm: bare biome and
    /// preset spellings encode to the canonical document
    /// and re-decode to the canonical definition, End
    /// round-trips as End, a bare tag refuses naming the
    /// canonical tag, and a bare registered id refuses
    /// on encode with resolve's exact error — never
    /// succeeding as a built-in document (`the_end`) and
    /// never failing as a codec `Decode` where resolve
    /// reports `Resolved(Registered(..))`.
    #[test]
    fn bare_preset_end_tag_registered_encode_round_trip() {
        // Bare biome alias: encodes canonical, round-trips.
        let canonical_fixed = BiomeSourceDefinition::Fixed(
            "minecraft:nether_wastes".to_owned(),
        );
        for alias in ["hell", ":hell", "minecraft:hell"] {
            let alias =
                BiomeSourceDefinition::Fixed(alias.to_owned());
            let encoded = encode_definition(&alias).unwrap();
            assert_eq!(
                encoded,
                encode_definition(&canonical_fixed).unwrap(),
                "alias {alias:?}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                canonical_fixed,
                "alias {alias:?} encoded {encoded}"
            );
        }

        // Bare preset: encodes canonical, round-trips, and
        // resolves through the bundled overworld table
        // (single-owner overworld_points, offsets still
        // unverified) exactly like the canonical spelling.
        for inline in [false, true] {
            let canonical = BiomeSourceDefinition::Preset {
                name: "minecraft:overworld".to_owned(),
                inline,
            };
            for alias in ["overworld", ":overworld"] {
                let alias = BiomeSourceDefinition::Preset {
                    name: alias.to_owned(),
                    inline,
                };
                let encoded = encode_definition(&alias).unwrap();
                assert_eq!(
                    encoded,
                    encode_definition(&canonical).unwrap(),
                    "alias {alias:?}"
                );
                assert_eq!(
                    decode_definition(&encoded).unwrap(),
                    canonical,
                    "alias {alias:?} encoded {encoded}"
                );
                let resolved_alias = resolve_definition(
                    &alias,
                    &BTreeMap::new(),
                    42,
                )
                .unwrap();
                let resolved_canonical = resolve_definition(
                    &canonical,
                    &BTreeMap::new(),
                    42,
                )
                .unwrap();
                assert_eq!(
                    possible_bedrock_ids_resolved(
                        &resolved_alias
                    )
                    .unwrap(),
                    possible_bedrock_ids_resolved(
                        &resolved_canonical
                    )
                    .unwrap(),
                    "alias {alias:?} bundled table"
                );
                assert!(!VANILLA_OFFSETS_TRANSCRIBED);
            }
        }

        // End: encodes and re-decodes as End (not as a
        // registered source), and resolves to Bedrock 9.
        let encoded_end =
            encode_definition(&BiomeSourceDefinition::End).unwrap();
        assert_eq!(
            decode_definition(&encoded_end).unwrap(),
            BiomeSourceDefinition::End
        );
        let resolved_end = resolve_definition(
            &BiomeSourceDefinition::End,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved_end).unwrap(),
            vec![9]
        );

        // Bare tag: no tags are registered, so encode
        // refuses naming the one canonical tag for every
        // bare spelling; there is no document to
        // round-trip and none is invented.
        for tag_name in ["is_overworld", "#is_overworld", ":is_overworld"]
        {
            let alias = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: tag_name.to_owned(),
                    members: vec!["hell".to_owned()],
                },
                scale: 2,
            };
            assert!(matches!(
                encode_definition(&alias),
                Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                    ref tag
                )) if tag == "#minecraft:is_overworld"
            ), "tag {tag_name}");
        }

        // Registered: bare, empty-namespace, canonical and
        // foreign spellings — including bare aliases of
        // every built-in type — refuse on encode with
        // exactly the error resolve gives for the same
        // definition (variant and payload), naming the
        // canonical id. In particular
        // `Registered("the_end")` must not encode as the
        // End document above.
        for (alias, canonical_id) in [
            ("chaos", "minecraft:chaos"),
            (":chaos", "minecraft:chaos"),
            ("minecraft:chaos", "minecraft:chaos"),
            ("modid:chaos", "modid:chaos"),
            ("the_end", "minecraft:the_end"),
            (":the_end", "minecraft:the_end"),
            ("minecraft:the_end", "minecraft:the_end"),
            ("fixed", "minecraft:fixed"),
            (":fixed", "minecraft:fixed"),
            ("minecraft:fixed", "minecraft:fixed"),
            ("checkerboard", "minecraft:checkerboard"),
            (":checkerboard", "minecraft:checkerboard"),
            ("minecraft:checkerboard", "minecraft:checkerboard"),
            ("multi_noise", "minecraft:multi_noise"),
            (":multi_noise", "minecraft:multi_noise"),
            ("minecraft:multi_noise", "minecraft:multi_noise"),
            // Bare aliases of the registered preset
            // holders: a preset holder name is not a
            // registered source, so encode must not
            // succeed as (or refuse as) a preset
            // document where resolve refuses the
            // canonical id as an unknown source.
            ("overworld", "minecraft:overworld"),
            (":overworld", "minecraft:overworld"),
            ("minecraft:overworld", "minecraft:overworld"),
            ("nether", "minecraft:nether"),
            (":nether", "minecraft:nether"),
            ("minecraft:nether", "minecraft:nether"),
            // Bare biome names are not registered
            // sources either, and the registered arm
            // takes identifier canonicalisation only:
            // `hell` stays `minecraft:hell` here, never
            // flushed to the biome alias target
            // `minecraft:nether_wastes`, on either
            // route's refusal.
            ("plains", "minecraft:plains"),
            (":plains", "minecraft:plains"),
            ("hell", "minecraft:hell"),
            (":hell", "minecraft:hell"),
            ("minecraft:hell", "minecraft:hell"),
            // Valid identifier-path charset beyond
            // `[a-z0-9_]`: `/`, `.`, `-` bare paths
            // canonicalise and refuse unknown exactly
            // like their namespaced twins.
            ("chaos/source", "minecraft:chaos/source"),
            (":chaos/source", "minecraft:chaos/source"),
            ("a.b-c_d0", "minecraft:a.b-c_d0"),
            (":a.b-c_d0", "minecraft:a.b-c_d0"),
        ] {
            let definition = BiomeSourceDefinition::Registered(
                alias.to_owned(),
            );
            let encode_err =
                encode_definition(&definition).unwrap_err();
            assert!(
                matches!(
                    &encode_err,
                    BiomeSourceLaneError::Resolved(
                        BiomeSourceError::Registered(message)
                    ) if message
                        == &format!(
                            "unknown biome source {canonical_id}"
                        )
                ),
                "alias {alias} encode err {encode_err:?}"
            );
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            assert_eq!(
                format!("{encode_err:?}"),
                format!("{resolve_err:?}"),
                "alias {alias}: encode/resolve must agree"
            );
        }

        // Malformed registered ids: no document can name
        // them (the codec's identifier grammar refuses
        // uppercase, an empty path, a second colon, and
        // stray whitespace), and canonicalisation leaves
        // each spelling untouched, so encode must refuse
        // with resolve's exact unknown-source error
        // naming the id as written — never the codec's
        // `invalid registry identifier` as a `Decode`
        // only on the encode route.
        for malformed in [
            "Chaos",
            ":Chaos",
            "minecraft:Chaos",
            "modid:Chaos",
            "",
            "minecraft:",
            "a:b:c",
            " minecraft:chaos",
            "minecraft:chaos ",
        ] {
            let definition = BiomeSourceDefinition::Registered(
                malformed.to_owned(),
            );
            let encode_err =
                encode_definition(&definition).unwrap_err();
            assert!(
                matches!(
                    &encode_err,
                    BiomeSourceLaneError::Resolved(
                        BiomeSourceError::Registered(message)
                    ) if message
                        == &format!(
                            "unknown biome source {malformed}"
                        )
                ),
                "malformed {malformed:?} encode err {encode_err:?}"
            );
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            assert_eq!(
                format!("{encode_err:?}"),
                format!("{resolve_err:?}"),
                "malformed {malformed:?}: encode/resolve must agree"
            );
        }
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    /// Intersection pin the bare-alias test above does
    /// not reach: preset names and built-in type names
    /// carrying a path, namespaced / foreign twins of
    /// the bare paths, path-edge spellings the
    /// identifier charset still admits, and malformed
    /// namespace / tag-like spellings. None of these is
    /// a preset holder, a built-in document, or an
    /// installed source, so encode must refuse with
    /// resolve's exact `Resolved(Registered(
    /// "unknown biome source <canonical>"))` -- never
    /// succeeding as a preset/End document, never a
    /// codec `Decode` (`invalid registry identifier`)
    /// only on the encode route. In particular the
    /// built-in pre-check is exact-id only:
    /// `the_end/chaos` is an unknown registered source,
    /// not the End arm with a suffix.
    #[test]
    fn preset_bare_path_registered_encode_refusal_matches_resolve(
    ) {
        for (alias, canonical_id) in [
            // Preset holder names with a path, in every
            // namespace spelling, plus the foreign and
            // preset-as-namespace forms.
            ("overworld/chaos", "minecraft:overworld/chaos"),
            (":overworld/chaos", "minecraft:overworld/chaos"),
            (
                "minecraft:overworld/chaos",
                "minecraft:overworld/chaos",
            ),
            ("modid:overworld/chaos", "modid:overworld/chaos"),
            ("overworld/", "minecraft:overworld/"),
            ("nether/chaos", "minecraft:nether/chaos"),
            (":nether/chaos", "minecraft:nether/chaos"),
            ("minecraft:nether/chaos", "minecraft:nether/chaos"),
            ("modid:overworld", "modid:overworld"),
            ("modid:nether", "modid:nether"),
            ("overworld:chaos", "overworld:chaos"),
            ("nether:chaos", "nether:chaos"),
            // Built-in type names with a path suffix are
            // not the built-in arms.
            ("fixed/chaos", "minecraft:fixed/chaos"),
            ("checkerboard/chaos", "minecraft:checkerboard/chaos"),
            ("the_end/chaos", "minecraft:the_end/chaos"),
            ("multi_noise/chaos", "minecraft:multi_noise/chaos"),
            (
                "minecraft:the_end/chaos",
                "minecraft:the_end/chaos",
            ),
            // Namespaced / foreign twins of the bare
            // paths pinned above, and a namespace using
            // the full namespace charset (`-`, `.`, `_`).
            ("minecraft:chaos/source", "minecraft:chaos/source"),
            ("modid:chaos/source", "modid:chaos/source"),
            ("minecraft:a.b-c_d0", "minecraft:a.b-c_d0"),
            ("modid:a.b-c_d0", "modid:a.b-c_d0"),
            (
                "mod-id.x_y:chaos/source",
                "mod-id.x_y:chaos/source",
            ),
            // Path-edge spellings the identifier charset
            // admits (leading / trailing / doubled `/`,
            // lone `.` / `-` / `/`): canonicalisation
            // namespaces them and both routes refuse the
            // canonical id as unknown.
            ("/chaos", "minecraft:/chaos"),
            (":/chaos", "minecraft:/chaos"),
            ("chaos/", "minecraft:chaos/"),
            ("chaos//source", "minecraft:chaos//source"),
            ("./chaos", "minecraft:./chaos"),
            ("chaos/.", "minecraft:chaos/."),
            (".", "minecraft:."),
            ("-", "minecraft:-"),
            ("/", "minecraft:/"),
            // Malformed spellings canonicalisation leaves
            // untouched: a `/` in the namespace, a
            // tag-like `#`, a lone colon, a second colon
            // after an empty namespace, and an uppercase
            // preset path. Encode's codec refusal must
            // still surface as resolve's unknown-source
            // error naming the id as written.
            ("mod/id:chaos", "mod/id:chaos"),
            ("#chaos", "#chaos"),
            ("#minecraft:chaos", "#minecraft:chaos"),
            (":", ":"),
            (":chaos:source", ":chaos:source"),
            ("overworld/Chaos", "overworld/Chaos"),
            (
                "minecraft:overworld/Chaos",
                "minecraft:overworld/Chaos",
            ),
        ] {
            let definition = BiomeSourceDefinition::Registered(
                alias.to_owned(),
            );
            let encode_err =
                encode_definition(&definition).unwrap_err();
            assert!(
                matches!(
                    &encode_err,
                    BiomeSourceLaneError::Resolved(
                        BiomeSourceError::Registered(message)
                    ) if message
                        == &format!(
                            "unknown biome source {canonical_id}"
                        )
                ),
                "alias {alias} encode err {encode_err:?}"
            );
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            assert_eq!(
                format!("{encode_err:?}"),
                format!("{resolve_err:?}"),
                "alias {alias}: encode/resolve must agree"
            );
        }
    }

    /// Byte-identical pin: `Registered` takes
    /// identifier canonicalisation only, so every
    /// `hell` spelling stays `minecraft:hell` --
    /// never flushed to the biome alias target
    /// `minecraft:nether_wastes` -- and encode and
    /// resolve refuse with exactly the same Debug
    /// and Display bytes for all three spellings.
    /// The literals below are the pin: a route
    /// diverging in variant, payload, or wording
    /// (or canonicalising `hell` away) fails here
    /// even if the two routes still agreed with
    /// each other. The second table extends the
    /// same pin to the hell-bearing spellings the
    /// literal loop does not reach -- foreign
    /// namespace, path suffix, uppercase, and
    /// tag-like forms -- each naming its own
    /// canonical/as-written id, none flushed to
    /// any nether name on either route.
    #[test]
    fn registered_hell_encode_resolve_refusal_byte_identical(
    ) {
        let expected_debug = "Resolved(Registered(\
            \"unknown biome source minecraft:hell\"))";
        let expected_display = "Resolved(Registered): \
            registered biome source unknown biome \
            source minecraft:hell is gone or no \
            longer fits this world's biomes; use a \
            built-in biome source instead";
        for spelling in ["hell", ":hell", "minecraft:hell"] {
            let definition =
                BiomeSourceDefinition::Registered(
                    spelling.to_owned(),
                );
            let encode_err =
                encode_definition(&definition).unwrap_err();
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            for (route, err) in [
                ("encode", &encode_err),
                ("resolve", &resolve_err),
            ] {
                assert_eq!(
                    format!("{err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "{route} {spelling} debug bytes"
                );
                assert_eq!(
                    err.to_string().as_bytes(),
                    expected_display.as_bytes(),
                    "{route} {spelling} display bytes"
                );
                assert!(
                    !format!("{err:?} {err}")
                        .contains("nether_wastes"),
                    "{route} {spelling} hell flushed: {err:?}"
                );
            }
            // Explicit route-vs-route byte equality,
            // not only transitivity through the
            // literals above.
            assert_eq!(
                format!("{encode_err:?}").as_bytes(),
                format!("{resolve_err:?}").as_bytes(),
                "{spelling} encode/resolve debug bytes"
            );
            assert_eq!(
                encode_err.to_string().as_bytes(),
                resolve_err.to_string().as_bytes(),
                "{spelling} encode/resolve display bytes"
            );
        }
        // Hell-bearing spellings beyond the literal
        // loop: identifier canonicalisation only, so
        // a foreign `hell` stays foreign, a path
        // suffix stays a path (never the biome
        // alias), and malformed uppercase / tag-like
        // forms refuse naming the id as written.
        // Encode and resolve must refuse with
        // byte-identical Debug and Display, and no
        // refusal may contain a nether name at all.
        for (spelling, canonical_id) in [
            ("modid:hell", "modid:hell"),
            ("hell/chaos", "minecraft:hell/chaos"),
            (":hell/chaos", "minecraft:hell/chaos"),
            ("minecraft:hell/chaos", "minecraft:hell/chaos"),
            ("modid:hell/chaos", "modid:hell/chaos"),
            ("Hell", "Hell"),
            (":Hell", ":Hell"),
            ("minecraft:Hell", "minecraft:Hell"),
            ("modid:Hell", "modid:Hell"),
            ("#hell", "#hell"),
            ("#minecraft:hell", "#minecraft:hell"),
        ] {
            let definition =
                BiomeSourceDefinition::Registered(
                    spelling.to_owned(),
                );
            let encode_err =
                encode_definition(&definition).unwrap_err();
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            let expected_debug = format!(
                "Resolved(Registered(\"unknown biome \
                 source {canonical_id}\"))"
            );
            let expected_display = format!(
                "Resolved(Registered): registered biome \
                 source unknown biome source \
                 {canonical_id} is gone or no longer \
                 fits this world's biomes; use a \
                 built-in biome source instead"
            );
            for (route, err) in [
                ("encode", &encode_err),
                ("resolve", &resolve_err),
            ] {
                assert_eq!(
                    format!("{err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "{route} {spelling} debug bytes"
                );
                assert_eq!(
                    err.to_string().as_bytes(),
                    expected_display.as_bytes(),
                    "{route} {spelling} display bytes"
                );
                assert!(
                    !format!("{err:?} {err}")
                        .contains("nether"),
                    "{route} {spelling} hell flushed: {err:?}"
                );
            }
            assert_eq!(
                format!("{encode_err:?}").as_bytes(),
                format!("{resolve_err:?}").as_bytes(),
                "{spelling} encode/resolve debug bytes"
            );
            assert_eq!(
                encode_err.to_string().as_bytes(),
                resolve_err.to_string().as_bytes(),
                "{spelling} encode/resolve display bytes"
            );
        }
    }

    /// Byte-identical pin for built-in aliases and an
    /// unknown source: the pins above prove Debug
    /// agreement for bare/empty-namespace/canonical
    /// built-in spellings, but not Display bytes, and
    /// never reach the foreign-namespace or uppercase
    /// spellings. A foreign `modid:the_end` is not the
    /// End arm and an uppercase `Fixed` is not the
    /// fixed arm: both are unknown registered sources,
    /// so encode must refuse with resolve's exact
    /// `Resolved(Registered("unknown biome source
    /// <id>"))` -- never succeeding as a built-in
    /// document, never a codec `Decode` -- with Debug
    /// and Display byte-identical on both routes and
    /// against the literals below.
    #[test]
    fn builtin_alias_unknown_encode_resolve_byte_identical() {
        let mut cases: Vec<(String, String)> = Vec::new();
        for name in ["fixed", "checkerboard", "the_end", "multi_noise", "chaos"] {
            for spelling in [
                name.to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
            ] {
                cases.push((spelling, format!("minecraft:{name}")));
            }
            cases.push((
                format!("modid:{name}"),
                format!("modid:{name}"),
            ));
            // Uppercase twin: canonicalisation leaves it
            // as written on both routes.
            let upper = format!(
                "{}{}",
                name[..1].to_uppercase(),
                &name[1..]
            );
            for spelling in [
                upper.clone(),
                format!(":{upper}"),
                format!("minecraft:{upper}"),
                format!("modid:{upper}"),
            ] {
                cases.push((spelling.clone(), spelling));
            }
        }
        for (spelling, canonical_id) in cases {
            let definition =
                BiomeSourceDefinition::Registered(spelling.clone());
            let encode_err =
                encode_definition(&definition).unwrap_err();
            let resolve_err = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_err();
            let expected_debug = format!(
                "Resolved(Registered(\"unknown biome \
                 source {canonical_id}\"))"
            );
            let expected_display = format!(
                "Resolved(Registered): registered biome \
                 source unknown biome source \
                 {canonical_id} is gone or no longer \
                 fits this world's biomes; use a \
                 built-in biome source instead"
            );
            for (route, err) in [
                ("encode", &encode_err),
                ("resolve", &resolve_err),
            ] {
                assert_eq!(
                    format!("{err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "{route} {spelling} debug bytes"
                );
                assert_eq!(
                    err.to_string().as_bytes(),
                    expected_display.as_bytes(),
                    "{route} {spelling} display bytes"
                );
            }
            assert_eq!(
                format!("{encode_err:?}").as_bytes(),
                format!("{resolve_err:?}").as_bytes(),
                "{spelling} encode/resolve debug bytes"
            );
            assert_eq!(
                encode_err.to_string().as_bytes(),
                resolve_err.to_string().as_bytes(),
                "{spelling} encode/resolve display bytes"
            );
        }
    }

    /// Byte-identical encode tag refusal: the pins above
    /// prove the tag refusal's Debug text for individual
    /// spellings, but not its exact Debug *and* Display
    /// bytes held identical across every input that must
    /// not matter. Every canonical-equivalent spelling of
    /// the tag (bare, marker-carrying, empty-namespace,
    /// marker after the namespace colon, doubled marker),
    /// every member list (valid, repeated/reordered,
    /// alias-spelled, unknown, malformed -- encode reads
    /// none of them, since its document would drop them),
    /// and every valid scale (both boundaries and the
    /// default) must refuse encode with one and the same
    /// error, byte for byte in Debug and in Display, on
    /// a repeated encode of the same definition too --
    /// never naming the spelling as written, a member,
    /// or the scale, and never a codec `Decode`. Decode
    /// of the canonical `#tag` document refuses with
    /// those same bytes, so the two routes cannot drift
    /// apart in wording either.
    #[test]
    fn tag_encode_refusal_byte_identical() {
        let expected_debug =
            "UnregisteredBiomeTag(\"#minecraft:is_overworld\")";
        let expected_display = "UnregisteredBiomeTag: biome \
            tag #minecraft:is_overworld is not registered \
            in this lane's catalog (no tag membership is \
            bundled); list the checkerboard biomes \
            explicitly instead";
        for name in [
            "is_overworld",
            "#is_overworld",
            ":is_overworld",
            "#:is_overworld",
            "##is_overworld",
            "minecraft:is_overworld",
            "#minecraft:is_overworld",
            "minecraft:#is_overworld",
        ] {
            for members in [
                vec!["minecraft:plains"],
                vec![
                    "minecraft:desert",
                    "minecraft:plains",
                    "minecraft:desert",
                ],
                vec!["hell", "minecraft:soulsand_valley"],
                vec!["minecraft:nope"],
                vec!["Not A Biome"],
            ] {
                for scale in [0, 2, 62] {
                    let definition =
                        BiomeSourceDefinition::Checkerboard {
                            biomes: BiomeSet::Tag {
                                name: name.to_owned(),
                                members: members
                                    .iter()
                                    .map(|member| {
                                        member.to_string()
                                    })
                                    .collect(),
                            },
                            scale,
                        };
                    // Repeated encode: identical bytes,
                    // not merely an equal variant.
                    for attempt in 0..2 {
                        let err =
                            encode_definition(&definition)
                                .unwrap_err();
                        assert_eq!(
                            format!("{err:?}").as_bytes(),
                            expected_debug.as_bytes(),
                            "tag {name:?} members \
                             {members:?} scale {scale} \
                             attempt {attempt} debug bytes"
                        );
                        assert_eq!(
                            err.to_string().as_bytes(),
                            expected_display.as_bytes(),
                            "tag {name:?} members \
                             {members:?} scale {scale} \
                             attempt {attempt} display \
                             bytes"
                        );
                    }
                }
            }
        }
        // Decode twin: the canonical `#tag` document
        // refuses with the encode refusal's exact bytes.
        let decode_err = decode_definition(
            r##"{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld","scale":2}"##,
        )
        .unwrap_err();
        assert_eq!(
            format!("{decode_err:?}").as_bytes(),
            expected_debug.as_bytes(),
            "decode tag debug bytes"
        );
        assert_eq!(
            decode_err.to_string().as_bytes(),
            expected_display.as_bytes(),
            "decode tag display bytes"
        );
    }

    /// Escaped-name encode tag refusal: the byte pins
    /// above use plain identifier spellings, so a
    /// refusal that sanitised, trimmed, or lossy-
    /// converted a tag name carrying characters no
    /// identifier allows would still pass them. A
    /// hand-built tag name with a quote, backslash,
    /// newline, tab, carriage return, NUL, DEL, ESC,
    /// or non-ASCII letter is malformed, never
    /// registrable, and encode must refuse naming it
    /// exactly as written (only the leading marker /
    /// marker after the namespace colon is stripped
    /// and the implied namespace supplied): the
    /// payload keeps the raw bytes, Debug escapes
    /// them, and Display carries them raw -- never a
    /// codec `Decode`, never a cleaned-up tag that
    /// could be mistaken for a registered one. The
    /// refusal stays member-blind and leaves the
    /// definition unmutated, resolve still carries
    /// the members (it never reads the name), and
    /// the Direct twin encodes and round-trips, so
    /// the escaped name is the only refusal cause.
    #[test]
    fn tag_encode_refusal_preserves_escaped_name_bytes() {
        for (name, expected_tag, expected_debug) in [
            (
                "is\"overworld",
                "#minecraft:is\"overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\"overworld")"##,
            ),
            (
                "minecraft:#is\"overworld",
                "#minecraft:is\"overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\"overworld")"##,
            ),
            (
                "minecraft:is\\overworld",
                "#minecraft:is\\overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\\overworld")"##,
            ),
            (
                "is\noverworld",
                "#minecraft:is\noverworld",
                r##"UnregisteredBiomeTag("#minecraft:is\noverworld")"##,
            ),
            (
                "is\toverworld",
                "#minecraft:is\toverworld",
                r##"UnregisteredBiomeTag("#minecraft:is\toverworld")"##,
            ),
            (
                "modid:is\roverworld",
                "#modid:is\roverworld",
                r##"UnregisteredBiomeTag("#modid:is\roverworld")"##,
            ),
            (
                "#is\u{0}overworld",
                "#minecraft:is\u{0}overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\0overworld")"##,
            ),
            (
                "is\u{7f}overworld",
                "#minecraft:is\u{7f}overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\u{7f}overworld")"##,
            ),
            (
                "is\u{1b}overworld",
                "#minecraft:is\u{1b}overworld",
                r##"UnregisteredBiomeTag("#minecraft:is\u{1b}overworld")"##,
            ),
            (
                "th\u{e9}_tag",
                "#minecraft:th\u{e9}_tag",
                "UnregisteredBiomeTag(\"#minecraft:th\u{e9}_tag\")",
            ),
        ] {
            let definition =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: name.to_owned(),
                        members: vec![
                            "minecraft:plains".to_owned(),
                            "minecraft:desert".to_owned(),
                        ],
                    },
                    scale: 2,
                };
            let before = definition.clone();
            // Repeated encode: identical escaped bytes,
            // and the input is never mutated.
            for attempt in 0..2 {
                let err = encode_definition(&definition)
                    .unwrap_err();
                assert!(
                    matches!(
                        &err,
                        BiomeSourceLaneError::
                            UnregisteredBiomeTag(tag)
                            if tag == expected_tag
                    ),
                    "tag {name:?} attempt {attempt} err {err:?}"
                );
                assert_eq!(
                    format!("{err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "tag {name:?} attempt {attempt} debug bytes"
                );
                assert_eq!(
                    err.to_string(),
                    format!(
                        "UnregisteredBiomeTag: biome tag \
                         {expected_tag} is not registered \
                         in this lane's catalog (no tag \
                         membership is bundled); list the \
                         checkerboard biomes explicitly \
                         instead"
                    ),
                    "tag {name:?} attempt {attempt} display"
                );
            }
            assert_eq!(
                definition, before,
                "encode mutated tag {name:?} input"
            );
            // Member-blind: an unknown member refuses
            // with the identical escaped bytes.
            let unknown =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: name.to_owned(),
                        members: vec![
                            "minecraft:nope".to_owned(),
                        ],
                    },
                    scale: 2,
                };
            assert_eq!(
                format!(
                    "{:?}",
                    encode_definition(&unknown)
                        .unwrap_err()
                )
                .as_bytes(),
                expected_debug.as_bytes(),
                "tag {name:?} unknown-member debug bytes"
            );
            // Resolve never reads the name and carries
            // exactly the written members.
            let resolved = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .expect("resolve ignores escaped tag name");
            assert_eq!(
                possible_java_names_resolved(&resolved)
                    .unwrap(),
                vec![
                    "minecraft:desert".to_owned(),
                    "minecraft:plains".to_owned(),
                ],
                "tag {name:?} resolve members"
            );
        }
        // Direct twin: the same members encode and
        // round-trip, so only the tag set refuses.
        let direct = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ]),
            scale: 2,
        };
        let encoded = encode_definition(&direct).unwrap();
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            direct,
            "direct twin round-trip {encoded}"
        );
    }

    /// Registered-alias pin for the two Bedrock biome
    /// aliases the `hell` pin does not reach:
    /// `soulsand_valley` and `mushroom_island_shore`.
    /// The Fixed arm flushes both to their canonical
    /// Java names on encode (asserted first, so the
    /// alias table is proven present), but the
    /// Registered arm takes identifier canonicalisation
    /// only: every spelling refuses encode and resolve
    /// with byte-identical Debug and Display naming
    /// the alias id itself -- never flushed to
    /// `minecraft:soul_sand_valley` /
    /// `minecraft:mushroom_field_shore`, never a codec
    /// `Decode`. The canonical names as registered
    /// ids refuse under their own ids, distinct bytes
    /// from the alias refusals: alias and canonical
    /// are two different unknown sources here, not
    /// one source under two spellings.
    #[test]
    fn registered_bedrock_alias_encode_resolve_not_flushed() {
        for (alias, canonical_biome) in [
            ("soulsand_valley", "minecraft:soul_sand_valley"),
            (
                "mushroom_island_shore",
                "minecraft:mushroom_field_shore",
            ),
        ] {
            // Contrast: the biome arm DOES flush.
            let canonical_fixed = BiomeSourceDefinition::Fixed(
                canonical_biome.to_owned(),
            );
            for spelling in [
                alias.to_owned(),
                format!(":{alias}"),
                format!("minecraft:{alias}"),
            ] {
                let fixed =
                    BiomeSourceDefinition::Fixed(spelling.clone());
                let encoded = encode_definition(&fixed).unwrap();
                assert_eq!(
                    encoded,
                    encode_definition(&canonical_fixed).unwrap(),
                    "fixed {spelling} must flush to {canonical_biome}"
                );
                assert_eq!(
                    decode_definition(&encoded).unwrap(),
                    canonical_fixed,
                    "fixed {spelling} round-trip {encoded}"
                );
            }
            // Registered arm: identifier canonicalisation
            // only, in every namespace spelling, plus
            // foreign, path-suffix, uppercase, and
            // tag-like forms naming the id as written.
            let upper = format!(
                "{}{}",
                alias[..1].to_uppercase(),
                &alias[1..]
            );
            let mut cases: Vec<(String, String)> = vec![
                (alias.to_owned(), format!("minecraft:{alias}")),
                (format!(":{alias}"), format!("minecraft:{alias}")),
                (
                    format!("minecraft:{alias}"),
                    format!("minecraft:{alias}"),
                ),
                (format!("modid:{alias}"), format!("modid:{alias}")),
                (
                    format!("{alias}/chaos"),
                    format!("minecraft:{alias}/chaos"),
                ),
                (
                    format!("modid:{alias}/chaos"),
                    format!("modid:{alias}/chaos"),
                ),
                (format!("#{alias}"), format!("#{alias}")),
                (
                    format!("#minecraft:{alias}"),
                    format!("#minecraft:{alias}"),
                ),
            ];
            for spelling in [
                upper.clone(),
                format!(":{upper}"),
                format!("minecraft:{upper}"),
                format!("modid:{upper}"),
            ] {
                cases.push((spelling.clone(), spelling));
            }
            let mut alias_debug = String::new();
            for (spelling, canonical_id) in &cases {
                let definition = BiomeSourceDefinition::Registered(
                    spelling.clone(),
                );
                let before = definition.clone();
                let expected_debug = format!(
                    "Resolved(Registered(\"unknown biome \
                     source {canonical_id}\"))"
                );
                let expected_display = format!(
                    "Resolved(Registered): registered biome \
                     source unknown biome source \
                     {canonical_id} is gone or no longer \
                     fits this world's biomes; use a \
                     built-in biome source instead"
                );
                if spelling == alias {
                    alias_debug = expected_debug.clone();
                }
                // Repeated encode: identical bytes, and
                // the input is never mutated.
                for attempt in 0..2 {
                    let err = encode_definition(&definition)
                        .unwrap_err();
                    assert_eq!(
                        format!("{err:?}").as_bytes(),
                        expected_debug.as_bytes(),
                        "encode {spelling} attempt {attempt} \
                         debug bytes"
                    );
                    assert_eq!(
                        err.to_string().as_bytes(),
                        expected_display.as_bytes(),
                        "encode {spelling} attempt {attempt} \
                         display bytes"
                    );
                    assert!(
                        !format!("{err:?} {err}")
                            .contains(canonical_biome),
                        "encode {spelling} flushed to \
                         {canonical_biome}: {err:?}"
                    );
                }
                assert_eq!(
                    definition, before,
                    "encode mutated registered {spelling} input"
                );
                let resolve_err = resolve_definition(
                    &definition,
                    &BTreeMap::new(),
                    42,
                )
                .unwrap_err();
                assert_eq!(
                    format!("{resolve_err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "resolve {spelling} debug bytes"
                );
                assert_eq!(
                    resolve_err.to_string().as_bytes(),
                    expected_display.as_bytes(),
                    "resolve {spelling} display bytes"
                );
                assert!(
                    !format!("{resolve_err:?} {resolve_err}")
                        .contains(canonical_biome),
                    "resolve {spelling} flushed to \
                     {canonical_biome}: {resolve_err:?}"
                );
            }
            // Canonical twin: refuses under its own id,
            // byte-identical across routes, and its
            // bytes differ from the alias refusal's.
            let canonical_path = canonical_biome
                .strip_prefix("minecraft:")
                .unwrap();
            for spelling in [
                canonical_path.to_owned(),
                format!(":{canonical_path}"),
                canonical_biome.to_owned(),
            ] {
                let definition = BiomeSourceDefinition::Registered(
                    spelling.clone(),
                );
                let encode_err =
                    encode_definition(&definition).unwrap_err();
                let resolve_err = resolve_definition(
                    &definition,
                    &BTreeMap::new(),
                    42,
                )
                .unwrap_err();
                let expected_debug = format!(
                    "Resolved(Registered(\"unknown biome \
                     source {canonical_biome}\"))"
                );
                assert_eq!(
                    format!("{encode_err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "encode canonical {spelling} debug bytes"
                );
                assert_eq!(
                    format!("{resolve_err:?}").as_bytes(),
                    expected_debug.as_bytes(),
                    "resolve canonical {spelling} debug bytes"
                );
                assert_eq!(
                    encode_err.to_string().as_bytes(),
                    resolve_err.to_string().as_bytes(),
                    "canonical {spelling} display bytes"
                );
                assert_ne!(
                    format!("{encode_err:?}"),
                    alias_debug,
                    "canonical {spelling} refusal must \
                     differ from alias {alias} refusal"
                );
            }
        }
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }
}

/// One-call JSON entry for the integrator: decode +
/// [`resolve_definition`]. Sample the result through
/// [`ResolvedBiomeSampler`] (one per worker); preset
/// documents still need their external table in `presets`.
pub fn resolve_definition_json(
    json: &str,
    presets: &BTreeMap<String, String>,
    seed: i64,
) -> Result<ResolvedBiomeSource, BiomeSourceLaneError> {
    resolve_definition(&decode_definition(json)?, presets, seed)
}

/// Bundled `minecraft:overworld` preset table in Horizon's
/// quantized import format, generated from the single-owner
/// `biome_params::overworld_points` -- the same points the
/// production multi-noise searcher answers from, so the
/// preset arm and production cannot drift apart. This is
/// NOT a transcribed vanilla table: offsets are the local
/// unverified `BUILDER_OFFSET = 0.0`
/// ([`VANILLA_OFFSETS_TRANSCRIBED`] stays `false`).
fn bundled_overworld_preset_table() -> String {
    let mut out = String::from("[");
    for (i, point) in
        crate::biome_params::overworld_points().iter().enumerate()
    {
        if i > 0 {
            out.push(',');
        }
        let name = java_name_for_id(point.biome)
            .unwrap_or_else(|| "minecraft:plains".to_owned());
        out.push_str("{\"coordinates\":[");
        for (j, span) in point.spans.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "[{},{}]",
                crate::biome_params::quantize_coord(span.min),
                crate::biome_params::quantize_coord(span.max)
            ));
        }
        out.push_str(&format!(
            "],\"offset\":{},\"biome\":\"{name}\"}}",
            crate::biome_params::quantize_coord(point.offset)
        ));
    }
    out.push(']');
    out
}

/// Arm name for [`BiomeSourceLaneError::
/// UnsupportedDefinitionArm`].
fn definition_arm_name(
    definition: &BiomeSourceDefinition,
) -> &'static str {
    match definition {
        BiomeSourceDefinition::Fixed(_) => "minecraft:fixed",
        BiomeSourceDefinition::Checkerboard { .. } => {
            "minecraft:checkerboard"
        }
        BiomeSourceDefinition::End => "minecraft:the_end",
        BiomeSourceDefinition::MultiNoise(_) => {
            "minecraft:multi_noise"
        }
        BiomeSourceDefinition::Preset { .. } => {
            "minecraft:multi_noise preset"
        }
        BiomeSourceDefinition::Registered(_) => "registered",
        BiomeSourceDefinition::Mapped(_) => "mapped",
    }
}

/// Multi-noise definition entries -> climate arm over
/// the single-owner searcher. Entries are Horizon's
/// quantized parameter points; construction is cached
/// per exact entry list (`from_horizon_points_cached`)
/// so per-chunk config rebuilds do not leak a source
/// per chunk. An entry naming a biome outside the
/// overworld searcher table, or outside the datapack
/// codec ranges the searcher constructor asserts,
/// refuses typed instead of panicking or dropping the
/// entry.
fn climate_source_from_entries(
    entries: &[(horizon_world::worldgen::climate::ParameterPoint, String)],
) -> Result<BedrockBiomeSource, BiomeSourceLaneError> {
    if entries.is_empty() {
        return Err(BiomeSourceLaneError::UnsupportedDefinitionArm(
            "minecraft:multi_noise (no entries)".to_owned(),
        ));
    }
    let mut points = Vec::with_capacity(entries.len());
    let mut possible_ids = Vec::new();
    let mut possible_names = Vec::new();
    for (point, name) in entries {
        let id = bedrock_id_for_resolved_name(name)?;
        if !BEDROCK_BIOME_NAMES.iter().any(|(known, _)| *known == id) {
            return Err(
                BiomeSourceLaneError::UnsupportedDefinitionArm(
                    format!(
                        "minecraft:multi_noise (biome {name} \
                         id {id} outside the overworld \
                         searcher table)"
                    ),
                ),
            );
        }
        let in_codec_range = (0..=10_000).contains(&point.offset)
            && point.coordinates.iter().all(|span| {
                (-20_000..=20_000).contains(&span.min)
                    && (-20_000..=20_000).contains(&span.max)
                    && span.min <= span.max
            });
        if !in_codec_range {
            return Err(
                BiomeSourceLaneError::UnsupportedDefinitionArm(
                    format!(
                        "minecraft:multi_noise (entry for \
                         {name} outside datapack codec ranges)"
                    ),
                ),
            );
        }
        points.push((*point, id));
        if !possible_ids.contains(&id) {
            possible_ids.push(id);
            possible_names.push(
                java_name_for_id(id).unwrap_or_else(|| name.clone()),
            );
        }
    }
    Ok(BedrockBiomeSource {
        inner: BedrockBiomeSourceInner::Climate {
            searcher: BiomeSearcher::from_horizon_points_cached(&points),
            possible_ids,
            possible_names,
        },
    })
}

/// Production config entry for a Horizon JSON biome-source
/// definition: decode + resolve (bundled overworld preset
/// included) + encode-canonicalise, convert every arm to
/// [`BedrockBiomeSource`] (the type chunk generation
/// already consumes), and cross-check one
/// [`ResolvedBiomeSampler`] sample at the centre quart and
/// the resolved possible id/name lists
/// ([`possible_bedrock_ids_resolved`] /
/// [`possible_java_names_resolved`]) against the converted
/// source so the definition path and the routed source
/// cannot disagree. Multi-noise / preset arms convert to
/// the climate arm (single-owner searcher, production
/// climate lanes at sample time); registered / mapped
/// arms carry Horizon's resolved source. A multi-noise
/// entry naming a biome outside the overworld searcher
/// table (nether/End/hill ids) refuses with
/// [`BiomeSourceLaneError::UnsupportedDefinitionArm`]
/// naming it — that searcher cannot answer for it and
/// no second table is invented here. Returns the decoded
/// definition beside the source so callers can enforce
/// which arm their key accepts.
pub fn definition_from_config_json(
    json: &str,
    seed: i64,
) -> Result<
    (BiomeSourceDefinition, BedrockBiomeSource),
    BiomeSourceLaneError,
> {
    let definition = decode_definition(json)?;
    // Resolve through the one-call JSON entry (decode +
    // resolve) so that entry is the production route, not
    // a test-only twin of the two calls above/below; the
    // first decode is kept only for the arm conversion
    // and encode below, and both decodes refuse
    // identically.
    let mut resolved =
        Some(resolve_definition_json(json, &BTreeMap::new(), seed)?);
    // Canonical document must encode; a definition that
    // decodes+resolves but cannot encode is refused here
    // rather than routed in a form config cannot restate.
    let _canonical = encode_definition(&definition)?;
    let resolved_ref = resolved.as_ref().expect("just resolved");
    let possible_ids = possible_bedrock_ids_resolved(resolved_ref)?;
    let possible_names = possible_java_names_resolved(resolved_ref)?;
    let mut source = match &definition {
        BiomeSourceDefinition::Fixed(name) => {
            BedrockBiomeSource::fixed(bedrock_id_for_name(name)?)?
        }
        BiomeSourceDefinition::Checkerboard { biomes, scale } => {
            let ids = biomes
                .members()
                .iter()
                .map(|name| bedrock_id_for_name(name))
                .collect::<Result<Vec<_>, _>>()?;
            BedrockBiomeSource::checkerboard(ids, *scale)?
        }
        BiomeSourceDefinition::End => BedrockBiomeSource::end(),
        BiomeSourceDefinition::MultiNoise(entries) => {
            climate_source_from_entries(entries)?
        }
        BiomeSourceDefinition::Preset { name, .. }
            if matches!(
                name.as_str(),
                "minecraft:overworld" | "overworld" | ":overworld"
            ) =>
        {
            // The bundled preset table is generated from
            // the single-owner overworld points, so the
            // preset arm IS the shared overworld searcher
            // — no second point list, no recursion into
            // this definition path.
            BedrockBiomeSource {
                inner: BedrockBiomeSourceInner::Climate {
                    searcher: BiomeSearcher::overworld(),
                    possible_ids: possible_ids.clone(),
                    possible_names: possible_names.clone(),
                },
            }
        }
        BiomeSourceDefinition::Preset { .. }
        | BiomeSourceDefinition::Registered(_)
        | BiomeSourceDefinition::Mapped(_) => BedrockBiomeSource {
            inner: BedrockBiomeSourceInner::Resolved {
                resolved: Box::new(
                    resolved.take().expect("resolved present"),
                ),
                possible_ids: possible_ids.clone(),
                possible_names: possible_names.clone(),
            },
        },
    };
    // Sampler cross-check at the centre quart: fixed /
    // checkerboard / End-centre never read climate or
    // erosion there, so constant samplers are exact, not
    // fabricated inputs.
    let climate = ClimateSampler::new(
        [(); 6].map(|_| {
            std::sync::Arc::new(
                horizon_core::density::ConstantSampler(0.0),
            ) as std::sync::Arc<dyn DensitySampler>
        }),
    );
    let erosion = horizon_core::density::ConstantSampler(0.0);
    let mut context = SamplerContext::default();
    // Centre-quart cross-check inputs: constant zero
    // climate lanes both sides (fixed/checkerboard/End
    // never read them; climate/resolved arms read the
    // same zeros the resolved sampler is fed).
    let centre_inputs = |inputs: &mut SampleInputs<'_>| {
        inputs.climate5 = Some([0.0; 5]);
        inputs.depth = 0.0;
    };
    let resolved_id = match &resolved {
        Some(resolved) => {
            let mut sampler = ResolvedBiomeSampler::new(
                resolved, &climate, &erosion,
            );
            sampler.sample(&mut context, [0, 0, 0])?
        }
        // Resolved arm: the routed source IS Horizon's
        // resolved source, sampled through the same
        // lanes below; possible-list equality is the
        // cross-check that remains meaningful.
        None => {
            let mut inputs = SampleInputs::none();
            centre_inputs(&mut inputs);
            source.sample_quart([0, 0, 0], &mut inputs)?
        }
    };
    let routed_id = {
        let mut inputs = SampleInputs::none();
        centre_inputs(&mut inputs);
        source.sample_quart([0, 0, 0], &mut inputs)?
    };
    if resolved_id != routed_id {
        return Err(BiomeSourceLaneError::UnsupportedDefinitionArm(
            format!(
                "{} (resolved sample {resolved_id} != routed \
                 sample {routed_id})",
                definition_arm_name(&definition)
            ),
        ));
    }
    // Possible-list cross-check: the resolved source's
    // producible ids/names must equal the routed source's
    // as sets (direct reports are first-occurrence order,
    // resolved reports canonical-name order, so compare
    // sorted). A centre-quart sample alone cannot catch a
    // checkerboard member the conversion dropped or
    // renamed; this refuses such a definition here
    // instead of routing a board that differs from the
    // document config accepted.
    let mut resolved_ids = possible_ids.clone();
    let mut routed_ids = source.possible_bedrock_ids();
    resolved_ids.sort_unstable();
    routed_ids.sort_unstable();
    let mut resolved_names = possible_names.clone();
    let mut routed_names = source.possible_java_names();
    resolved_names.sort();
    routed_names.sort();
    if resolved_ids != routed_ids || resolved_names != routed_names {
        return Err(BiomeSourceLaneError::UnsupportedDefinitionArm(
            format!(
                "{} (resolved possible {resolved_ids:?} \
                 {resolved_names:?} != routed possible \
                 {routed_ids:?} {routed_names:?})",
                definition_arm_name(&definition)
            ),
        ));
    }
    // Prepared-volume cross-check at a second quart: the
    // bulk path (`prepare_volume` + `sample_prepared`)
    // must agree with the routed source away from the
    // centre too, where a checkerboard cell differs -- a
    // member-order drift in conversion passes the centre
    // sample and the possible-set check above but not
    // this. Fixed/checkerboard/End are stateless, so
    // `prepare_volume` must return `None`; a `Some`
    // volume is refused by `sample_prepared` as
    // `UnexpectedVolume` rather than silently discarded.
    // The End arm stays at the centre quart (outside it
    // the routed source needs an erosion sampler this
    // config entry does not carry) and additionally
    // cross-checks the five-way diagnostic, which the
    // id-9 sample above cannot distinguish. Tie state is
    // reset between the scalar and prepared walks.
    if let Some(resolved) = &resolved {
        let mut sampler =
            ResolvedBiomeSampler::new(resolved, &climate, &erosion);
        sampler.reset_previous();
        let prepared_quart = match &definition {
            BiomeSourceDefinition::End => [0, 0, 0],
            _ => [4, 0, 4],
        };
        let volume =
            sampler.prepare_volume(&mut context, [0, 0, 0], [5, 1, 5])?;
        let prepared_id = sampler.sample_prepared(
            &mut context,
            volume.as_ref(),
            prepared_quart,
        )?;
        let routed_prepared_id = {
            let mut inputs = SampleInputs::none();
            centre_inputs(&mut inputs);
            source.sample_quart(prepared_quart, &mut inputs)?
        };
        if prepared_id != routed_prepared_id {
            return Err(BiomeSourceLaneError::UnsupportedDefinitionArm(
                format!(
                    "{} (resolved prepared sample {prepared_id} \
                     != routed sample {routed_prepared_id} at \
                     {prepared_quart:?})",
                    definition_arm_name(&definition)
                ),
            ));
        }
        if matches!(definition, BiomeSourceDefinition::End) {
            let resolved_diagnostic =
                sampler.end_biome_diagnostic(&mut context, [0, 0, 0])?;
            let routed_diagnostic = source
                .end_biome_diagnostic_quart(
                    [0, 0, 0],
                    &mut SampleInputs::none(),
                )?;
            if resolved_diagnostic != routed_diagnostic {
                return Err(
                    BiomeSourceLaneError::UnsupportedDefinitionArm(
                        format!(
                            "{} (resolved End diagnostic \
                             {resolved_diagnostic:?} != routed \
                             {routed_diagnostic:?})",
                            definition_arm_name(&definition)
                        ),
                    ),
                );
            }
        }
    }
    Ok((definition, source))
}

/// Checkerboard config JSON form: definition document ->
/// `(member Bedrock ids in board order, scale)`, through
/// [`definition_from_config_json`]. A non-checkerboard arm
/// is [`BiomeSourceLaneError::UnsupportedDefinitionArm`].
pub fn definition_checkerboard_from_config_json(
    json: &str,
) -> Result<(Vec<i32>, i32), BiomeSourceLaneError> {
    let (definition, source) =
        definition_from_config_json(json, 0)?;
    match (
        source.checkerboard_members(),
        source.checkerboard_scale(),
    ) {
        (Some(members), Some(scale)) => {
            Ok((members.to_vec(), scale))
        }
        _ => Err(BiomeSourceLaneError::UnsupportedDefinitionArm(
            definition_arm_name(&definition).to_owned(),
        )),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod json_decode_error_tests {
    use super::*;

    // Supervisor: checkerboard `#tag` always fails (empty
    // tag catalog), preset resolve is a nameless
    // MissingPreset, and inline biome holder objects are
    // rejected with a bare serde error. All three now name
    // themselves; nothing is bundled to make them pass.
    #[test]
    fn tag_preset_and_inline_holder_errors_are_typed_and_named() {
        // #tag checkerboard: bare set, list entry, and
        // inside a holder-set object — same typed refusal
        // naming the tag as written, on decode and on the
        // one-call JSON entry.
        for json in [
            r##"{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld"}"##,
            r##"{"type":"minecraft:checkerboard","biomes":["#minecraft:is_overworld"]}"##,
            r##"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":["#minecraft:is_overworld"]}}"##,
            r##"{"type":"checkerboard","biomes":{"type":"neoforge:not","value":"#is_overworld"}}"##,
        ] {
            let expected = if json.contains("#is_overworld") {
                "#is_overworld"
            } else {
                "#minecraft:is_overworld"
            };
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == expected
                ),
                "json {json}"
            );
            assert!(
                matches!(
                    resolve_definition_json(json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(_))
                ),
                "json {json}"
            );
        }
        let tag_error = decode_definition(
            r##"{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld"}"##,
        )
        .unwrap_err();
        let message = tag_error.to_string();
        assert!(message.contains("#minecraft:is_overworld"), "{message}");
        assert!(
            message.contains("no tag membership is bundled"),
            "{message}"
        );
        // The supported holder-set object beside it still
        // decodes: explicit members, no tag invented.
        assert!(decode_definition(
            r#"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":["minecraft:plains","minecraft:desert"]}}"#
        )
        .is_ok());
        // Encode twin: a hand-built tag checkerboard names
        // its tag the same way.
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_overworld".into(),
                    members: vec!["minecraft:plains".into()],
                },
                scale: 2,
            }),
            Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                if tag == "#minecraft:is_overworld"
        ));
        // Bare and already-`#`-prefixed spellings name the
        // same single tag in the refusal — never a bare
        // name without `#`, never `##…`.
        for name in ["is_overworld", "#is_overworld", "#minecraft:is_overworld"] {
            assert!(
                matches!(
                    encode_definition(&BiomeSourceDefinition::Checkerboard {
                        biomes: BiomeSet::Tag {
                            name: name.into(),
                            members: vec!["minecraft:plains".into()],
                        },
                        scale: 2,
                    }),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_overworld"
                ),
                "name {name}"
            );
        }
        // Only the marker `#` is stripped: doubled markers
        // collapse to one, but an interior `#` is part of
        // the written name and the refusal must name that
        // tag, not a silently rewritten one.
        for (name, expected) in [
            ("##minecraft:is_overworld", "#minecraft:is_overworld"),
            ("minecraft:##is_overworld", "#minecraft:is_overworld"),
            ("minecraft:is#overworld", "#minecraft:is#overworld"),
        ] {
            assert!(
                matches!(
                    encode_definition(&BiomeSourceDefinition::Checkerboard {
                        biomes: BiomeSet::Tag {
                            name: name.into(),
                            members: vec!["minecraft:plains".into()],
                        },
                        scale: 2,
                    }),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == expected
                ),
                "name {name}"
            );
        }

        // Inline biome holder objects: fixed, checkerboard
        // list entry, multi-noise entry — and the invalid
        // inline list beside a preset, which must not fall
        // back to the preset or lose the field name.
        let parameters = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        for (json, field) in [
            (
                r#"{"type":"minecraft:fixed","biome":{"temperature":0.5}}"#.to_owned(),
                "biome",
            ),
            (
                r#"{"type":"minecraft:checkerboard","biomes":[{"temperature":0.5}]}"#
                    .to_owned(),
                "biomes[]",
            ),
            (
                format!(
                    r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":{{"temperature":0.5}}}}]}}"#
                ),
                "biomes[].biome",
            ),
            (
                format!(
                    r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":{{"temperature":0.5}}}}],"preset":"minecraft:overworld"}}"#
                ),
                "biomes[].biome",
            ),
        ] {
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::InlineBiomeHolder(got))
                        if got == field
                ),
                "json {json}"
            );
        }
        let holder_error = decode_definition(
            r#"{"type":"minecraft:fixed","biome":{"temperature":0.5}}"#,
        )
        .unwrap_err();
        let message = holder_error.to_string();
        assert!(message.contains("`biome`"), "{message}");
        assert!(message.contains("registered biome id"), "{message}");

        // Preset: the holder decodes. `minecraft:overworld`
        // resolves from the bundled table generated from
        // the single-owner overworld points (offsets still
        // unverified); `minecraft:nether` has no bundled
        // table and names itself in MissingPresetTable on
        // both resolve entries.
        assert!(resolve_definition_json(
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
            &BTreeMap::new(),
            42,
        )
        .is_ok());
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        let nether_json =
            r#"{"type":"minecraft:multi_noise","preset":{"preset":"minecraft:nether"}}"#;
        let definition = decode_definition(nether_json).unwrap();
        assert!(matches!(
            resolve_definition(&definition, &BTreeMap::new(), 42),
            Err(BiomeSourceLaneError::MissingPresetTable(ref got))
                if got == "minecraft:nether"
        ));
        let preset_error = resolve_definition_json(
            nether_json,
            &BTreeMap::new(),
            42,
        )
        .unwrap_err();
        let message = preset_error.to_string();
        assert!(message.contains("minecraft:nether"), "{message}");
        assert!(
            message.contains("no external quantized preset table"),
            "{message}"
        );

        // Negative controls: failures with none of the three
        // shapes keep Horizon's generic Decode, and a stray
        // `base` carrying a #tag does not re-label a fixed
        // document's real (unknown-biome) failure.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:nope"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":63}"#,
            r##"{"type":"minecraft:fixed","biome":"minecraft:nope","base":{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld"}}"##,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
    }
}

/// Java name a resolved Horizon source answered with -> Bedrock
/// id: End names collapse to 9 via [`EndBiome`] in every
/// identifier spelling Horizon normalises (bare and
/// empty-namespace included, foreign namespaces excluded); any
/// other name goes through [`bedrock_id_for_name`] (overworld
/// table, nether/`the_end`, Bedrock aliases), and a name with
/// no Bedrock id is an error, never a substituted id.
fn bedrock_id_for_resolved_name(name: &str) -> Result<i32, BiomeSourceLaneError> {
    if let Some(end) = EndBiome::from_java_name(name) {
        return Ok(end.bedrock_id());
    }
    bedrock_id_for_name(name)
}

/// Every Bedrock id a resolved Horizon source can return, as
/// a set. Pass16 audit: the direct source has
/// [`BedrockBiomeSource::possible_bedrock_ids`] (set
/// semantics since pass8) but the definition-driven path had
/// no equivalent — a caller checking a resolved source
/// before wiring it could only reach Horizon's
/// `possible_biomes()`, a `BTreeSet` of Java names as
/// written, so one biome under its three identifier
/// spellings (or a Bedrock alias plus its Java name) counted
/// two or three times, and the End's five Java names mapped
/// naively to five copies of id 9. (Pass25 canonicalisation
/// in [`resolve_definition`] now collapses the spellings
/// before Horizon sees them; the dedup here still covers
/// the End collapse and a source resolved by bypassing this
/// lane.) This maps each possible
/// name through the same [`bedrock_id_for_resolved_name`]
/// sampling uses (End collapse, nether ids, aliases,
/// spellings) and dedups, so the report cannot disagree
/// with what sampling can return. Order is sorted by
/// canonical Java name — Horizon's `BTreeSet` order for
/// the canonical names Horizon itself produces
/// (`minecraft:desert` before `minecraft:plains`) —
/// computed after canonicalisation, not first occurrence
/// in the written-spelling set: whether pass25
/// canonicalisation ran in [`resolve_definition`] or a
/// source was resolved by bypassing this lane with
/// spellings/aliases intact must not reorder the report
/// (that spelling-dependent order is what broke this
/// report twice when canonicalisation moved). The
/// definition's own order is already lost in Horizon's
/// set, and this does not invent one. A possible name with no
/// Bedrock id (foreign namespace, unknown biome) is an
/// error naming it, never silently dropped: sampling
/// that source would error on that name, and a report
/// omitting it would claim the
/// source safe to wire. An empty checkerboard cannot be
/// resolved at all: this lane refuses it
/// ([`reject_empty_checkerboard`]) and Horizon's
/// `CheckerboardBiomeSource::new` now refuses it at
/// construction too, so no resolved source reports an
/// empty list here.
/// Production caller: [`definition_from_config_json`]
/// cross-checks this report (and its name twin) against
/// the routed source before config accepts a JSON
/// definition.
pub fn possible_bedrock_ids_resolved(
    source: &ResolvedBiomeSource,
) -> Result<Vec<i32>, BiomeSourceLaneError> {
    let ids = resolved_possible_pairs(source)?
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    Ok(dedup_first_occurrence(ids))
}

/// `(canonical Java name, Bedrock id)` for every biome a
/// resolved source can return, sorted by canonical name
/// (then id) and deduped — the single ordering both
/// resolved possible reports derive from, so ids and
/// names are pairwise by construction (the End's five
/// names keep five pairs over the one id 9; only the id
/// report collapses them). Sorting after canonicalisation
/// makes the order spelling-invariant: `plains` /
/// `:plains` / `hell` written into a source resolved by
/// bypassing this lane report in the same position as
/// their canonical twins from [`resolve_definition`],
/// matching Horizon's sorted-set order over canonical
/// names. Unknown/foreign names error naming the written
/// spelling, in Horizon's sorted written order, before
/// any sorting — never dropped.
fn resolved_possible_pairs(
    source: &ResolvedBiomeSource,
) -> Result<Vec<(String, i32)>, BiomeSourceLaneError> {
    let mut pairs = Vec::new();
    for name in source.possible_biomes() {
        let pair = if let Some(end) = EndBiome::from_java_name(name) {
            (end.java_name().to_owned(), end.bedrock_id())
        } else {
            // Every id `bedrock_id_for_name` returns has a
            // canonical reverse name (overworld table or
            // the nether/`the_end` arms of
            // `java_name_for_id`); the error arm is
            // unreachable today and kept honest rather
            // than panicking if that changes.
            let id = bedrock_id_for_name(name)?;
            let canonical = java_name_for_id(id).ok_or_else(|| {
                BiomeSourceLaneError::UnknownJavaBiome(name.to_owned())
            })?;
            (canonical, id)
        };
        pairs.push(pair);
    }
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    pairs.dedup();
    Ok(pairs)
}

/// Canonical namespaced Java names a resolved source can
/// return, as a set — the name-side twin of
/// [`possible_bedrock_ids_resolved`], with the same pass16
/// audit behind it. Spellings and Bedrock aliases
/// canonicalise (`plains` / `:plains` / `minecraft:plains`
/// are one entry, `hell` reports as
/// `minecraft:nether_wastes`), while the End keeps all
/// five Java names, exactly as the direct source's
/// [`BedrockBiomeSource::possible_java_names`] does — the
/// five-way distinction is real Java-side even though the
/// ids collapse to `[9]`. Unknown/foreign names error as
/// in [`possible_bedrock_ids_resolved`], never dropped.
pub fn possible_java_names_resolved(
    source: &ResolvedBiomeSource,
) -> Result<Vec<String>, BiomeSourceLaneError> {
    let names = resolved_possible_pairs(source)?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    Ok(dedup_first_occurrence(names))
}

#[cfg(all(test, feature = "g1-tests"))]
mod resolved_possible_order_tests {
    use super::*;
    use crate::biome_params::{BIOME_DESERT, BIOME_PLAINS};

    // The pass16 test pins only membership/length of the
    // resolved possible lists; their documented order —
    // sorted by canonical name (Horizon's sorted-set
    // order), definition order already lost — was
    // unpinned, so a
    // sort-by-id / keep-definition-order regression would
    // pass silently and change every caller's report bytes.
    #[test]
    fn resolved_possible_lists_keep_sorted_written_first_occurrence_order() {
        let presets = BTreeMap::new();
        // Pass25: resolve_definition canonicalises before
        // Horizon sees the definition, so the written
        // spellings below collapse to the canonical set
        // {"minecraft:desert", "minecraft:nether_wastes",
        // "minecraft:plains", "minecraft:soul_sand_valley"},
        // which sorts desert < nether_wastes < plains <
        // soul_sand_valley — canonical-name order, not id
        // order ([1, 2, 8, 178]) and not definition order.
        // (This test originally expected the pre-pass25
        // written-spelling sort, plains/hell/desert/
        // soulsand; that spelling set no longer reaches
        // Horizon through this lane.)
        let written = [
            "minecraft:plains",
            "plains",
            ":plains",
            "hell",
            "minecraft:nether_wastes",
            "minecraft:desert",
            "soulsand_valley",
        ];
        // Literal canonical-nether wire ids, not the
        // symbolic constants: `bedrock_id_for_name` /
        // `java_name_for_id` both key off
        // `BIOME_HELL` / `BIOME_SOULSAND_VALLEY`, so a
        // drifted constant would move the resolved
        // report and this expectation together and
        // pass while reporting a non-Bedrock id for
        // `minecraft:nether_wastes` /
        // `minecraft:soul_sand_valley`. Pin 8 / 178
        // here so the pairwise loop below also pins
        // each canonical name to its literal id.
        assert_eq!((BIOME_HELL, BIOME_SOULSAND_VALLEY), (8, 178));
        let expected_ids = vec![
            BIOME_DESERT,
            8,   // minecraft:nether_wastes
            BIOME_PLAINS,
            178, // minecraft:soul_sand_valley
        ];
        let expected_names = vec![
            "minecraft:desert".to_owned(),
            "minecraft:nether_wastes".to_owned(),
            "minecraft:plains".to_owned(),
            "minecraft:soul_sand_valley".to_owned(),
        ];
        // Definition order must not leak into the report:
        // the reversed checkerboard reports identically.
        for order in [written, {
            let mut reversed = written;
            reversed.reverse();
            reversed
        }] {
            let board = resolve_definition(
                &BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(
                        order.iter().map(|name| (*name).to_owned()).collect(),
                    ),
                    scale: 0,
                },
                &presets,
                42,
            )
            .unwrap();
            assert_eq!(
                possible_bedrock_ids_resolved(&board).unwrap(),
                expected_ids
            );
            assert_eq!(
                possible_java_names_resolved(&board).unwrap(),
                expected_names
            );
        }

        // Spelling-invariance: the same checkerboard
        // resolved by bypassing this lane (Horizon
        // directly, spellings/aliases intact in its
        // possible set — seven written names, not the
        // canonical four) must report in exactly the same
        // order as the lane-resolved twin above. Sorting
        // by written spelling instead of canonical name
        // would report plains/nether/desert/soul here.
        let bypassed = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(
                written.iter().map(|name| (*name).to_owned()).collect(),
            ),
            scale: 0,
        }
        .resolve(&presets, 42)
        .unwrap();
        assert_eq!(bypassed.possible_biomes().len(), 7);
        assert_eq!(
            possible_bedrock_ids_resolved(&bypassed).unwrap(),
            expected_ids
        );
        assert_eq!(
            possible_java_names_resolved(&bypassed).unwrap(),
            expected_names
        );
        // Pairwise: each reported name resolves to the id
        // reported at the same position.
        for (name, id) in expected_names.iter().zip(&expected_ids) {
            assert_eq!(bedrock_id_for_resolved_name(name).unwrap(), *id);
        }

        // End names likewise report in sorted canonical
        // order, not `EndBiome::ALL` declaration order.
        let end =
            resolve_definition(&BiomeSourceDefinition::End, &presets, 42)
                .unwrap();
        assert_eq!(
            possible_java_names_resolved(&end).unwrap(),
            vec![
                "minecraft:end_barrens".to_owned(),
                "minecraft:end_highlands".to_owned(),
                "minecraft:end_midlands".to_owned(),
                "minecraft:small_end_islands".to_owned(),
                "minecraft:the_end".to_owned(),
            ]
        );
        assert_eq!(possible_bedrock_ids_resolved(&end).unwrap(), vec![9]);
    }

    // Tie-state/reset must not reorder the resolved
    // possible reports: a multi-noise definition written
    // plains-then-desert reports desert-then-plains
    // (canonical-name order, not definition, id, or
    // tie-winner order) before sampling, while the
    // retained sampler's previous leaf is primed to the
    // non-fresh tie winner, and after `reset_previous`.
    // Reading the reports neither primes nor clears that
    // leaf: the primed winner still decides the tie after
    // the reads, and only the reset returns the fresh
    // winner.
    #[test]
    fn resolved_possible_order_survives_tie_sampler_reset() {
        use std::sync::Arc;

        use horizon_world::worldgen::climate::{Parameter, ParameterPoint};

        #[derive(Debug)]
        struct TemperatureByX;
        impl DensitySampler for TemperatureByX {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                position: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(match position[0].cmp(&0) {
                    std::cmp::Ordering::Less => -0.5,
                    std::cmp::Ordering::Equal => 0.0,
                    std::cmp::Ordering::Greater => 0.5,
                })
            }
        }
        let climate = ClimateSampler::new([
            Arc::new(TemperatureByX) as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
        ]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let point = |temperature: Parameter| ParameterPoint {
            coordinates: [
                temperature,
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
            ],
            offset: 0,
        };
        let resolved = resolve_definition(
            &BiomeSourceDefinition::MultiNoise(vec![
                (
                    point(Parameter::new(-10_000, 0)),
                    "minecraft:plains".into(),
                ),
                (
                    point(Parameter::new(0, 10_000)),
                    "minecraft:desert".into(),
                ),
            ]),
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        // Literal wire ids: a drifted BIOME_DESERT /
        // BIOME_PLAINS constant would move the report and
        // a symbolic expectation together. Desert (2)
        // before plains (1) is canonical-name order,
        // deliberately not id order and not tie-winner
        // order, at every tie/reset stage below.
        assert_eq!((BIOME_DESERT, BIOME_PLAINS), (2, 1));
        let expected_ids = vec![2, 1];
        let expected_names = vec![
            "minecraft:desert".to_owned(),
            "minecraft:plains".to_owned(),
        ];
        let assert_possible_order = |stage: &str| {
            let ids = possible_bedrock_ids_resolved(&resolved).unwrap();
            let names =
                possible_java_names_resolved(&resolved).unwrap();
            assert_eq!(ids, expected_ids, "possible ids {stage}");
            assert_eq!(names, expected_names, "possible names {stage}");
            // Sorted invariant itself, not just this pair:
            // names strictly ascending (canonical sorted
            // set), ids pairwise with the name at the same
            // position, and ids not re-sorted by id.
            assert!(
                names.windows(2).all(|pair| pair[0] < pair[1]),
                "possible names not strictly sorted {stage}: {names:?}"
            );
            assert!(
                ids.windows(2).all(|pair| pair[0] > pair[1]),
                "possible ids must keep name order, not id \
                 order {stage}: {ids:?}"
            );
            for (name, id) in names.iter().zip(&ids) {
                assert_eq!(
                    bedrock_id_for_resolved_name(name).unwrap(),
                    *id,
                    "possible name/id pairing {stage}"
                );
            }
        };
        assert_possible_order("before sampling");

        let mut context = SamplerContext::default();
        let (cold, tie, hot) = ([-1, 0, 0], [0, 0, 0], [1, 0, 0]);
        let mut sampler =
            ResolvedBiomeSampler::new(&resolved, &climate, &erosion);
        let fresh = sampler.sample(&mut context, tie).unwrap();
        assert!(
            fresh == BIOME_PLAINS || fresh == BIOME_DESERT,
            "fresh tie winner {fresh} is not a tied biome"
        );
        let (prime_quart, primed) = if fresh == BIOME_PLAINS {
            (hot, BIOME_DESERT)
        } else {
            (cold, BIOME_PLAINS)
        };

        sampler.reset_previous();
        assert_eq!(sampler.sample(&mut context, prime_quart).unwrap(), primed);
        assert_possible_order("while tie is primed");
        assert_possible_order("while tie is primed, second read");
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            primed,
            "reading possible lists must not reset the tie"
        );

        sampler.reset_previous();
        assert_possible_order("after reset");
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            fresh,
            "reset returns the fresh tie winner"
        );

        // A second reset (now primed by the fresh winner
        // itself) changes neither the sorted possible
        // order nor the fresh winner: reset is idempotent
        // and the reports stay tie-state independent.
        sampler.reset_previous();
        assert_possible_order("after second reset");
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            fresh,
            "second reset keeps the fresh tie winner"
        );
    }
}

/// A climate volume stamped with the exact climate sampler
/// and resolved source that prepared it. Horizon's
/// `ClimateVolume` is opaque values with no provenance, so
/// a volume prepared from one sampler's fields was silently
/// accepted by another sampler (different climate and/or
/// source) and answered from the wrong fields. The stamp is
/// the two references themselves, compared by identity in
/// [`ResolvedBiomeSampler::sample_prepared`]; the lifetime
/// keeps both alive while the volume exists, so an identity
/// cannot be recycled by a dropped sampler. Fields are
/// private: only `prepare_volume` can mint one, so a raw
/// Horizon volume cannot enter this lane unstamped. Sharing
/// is still allowed where it is sound — another sampler
/// instance over the same source and climate references
/// (e.g. a second worker) may sample it; a cloned climate
/// sampler is a different sampler and must prepare its own.
#[derive(Debug)]
pub struct PreparedClimateVolume<'a> {
    volume: ClimateVolume,
    climate: &'a ClimateSampler,
    source: &'a ResolvedBiomeSource,
}

/// Per-worker sampler over a resolved Horizon source, mapping
/// each answer to a Bedrock id. This keeps one Horizon
/// resolver per worker, as Horizon requires: a fresh resolver
/// per call would reset Horizon's previous-leaf tie state at
/// every quart cell (exact ties always answered as a fresh
/// search, never as the walk's previous winner), and reaching
/// for `ResolvedBiomeSource::resolver` directly would leave
/// the caller holding Java names with the Bedrock mapping
/// (End collapse, nether ids, aliases, spellings) private to
/// this lane, to reimplement or get wrong. No production
/// caller today (grep-verified 2026-12-16: the definition
/// path is referenced only by this file's tests), so this
/// changes no output bytes; it makes the definition-driven
/// path walk-correct for its first caller, once the config
/// decision owed in the module header is made.
pub struct ResolvedBiomeSampler<'a> {
    source: &'a ResolvedBiomeSource,
    climate: &'a ClimateSampler,
    erosion: &'a dyn DensitySampler,
    resolver: BiomeSourceResolver<'a>,
}

impl<'a> ResolvedBiomeSampler<'a> {
    pub fn new(
        source: &'a ResolvedBiomeSource,
        climate: &'a ClimateSampler,
        erosion: &'a dyn DensitySampler,
    ) -> Self {
        ResolvedBiomeSampler {
            source,
            climate,
            erosion,
            resolver: source.resolver(climate, erosion),
        }
    }

    /// Bedrock biome id at quart cell `quart`. Tie state is
    /// the retained resolver's: an exact multi-noise tie
    /// answers the previous winner, as Horizon's searcher
    /// does, until [`Self::reset_previous`]. Errors carry the
    /// same lane variants as the direct sources (pass12: an
    /// empty checkerboard is `Checkerboard(..)`, a failing
    /// erosion sampler `Sample(..)`, never `Resolved(..)`).
    pub fn sample(
        &mut self,
        context: &mut SamplerContext,
        quart: [i32; 3],
    ) -> Result<i32, BiomeSourceLaneError> {
        let name = self.resolver.sample(context, quart)?;
        bedrock_id_for_resolved_name(name)
    }

    /// Prepare Horizon's climate volume over a quart extent
    /// for [`Self::sample_prepared`] — the bulk path a chunk
    /// walk needs. Pass19 audit: Horizon's resolver exposes
    /// `prepare_volume`/`sample_prepared` (multi-noise and
    /// region sources pre-sample the six climate fields once
    /// per extent; fixed/checkerboard/End/registered return
    /// `None` and never read climate), but this lane exposed
    /// only the scalar [`Self::sample`], so the first
    /// definition-driven chunk caller had to either resample
    /// all six fields at every quart cell through the scalar
    /// path or reach for `ResolvedBiomeSource::resolver`
    /// directly and lose this lane's Bedrock mapping (End
    /// collapse, nether ids, aliases, spellings). This
    /// delegates to Horizon's own preparation unchanged:
    /// `Some(volume)` exactly for the arms Horizon prepares,
    /// `None` for the stateless arms, and preparation
    /// failures keep Horizon's error (a failing climate
    /// field is `Resolved(Biome(Sample(..)))`, the same
    /// variant the scalar multi-noise sample returns for it).
    /// The volume is stamped with this sampler's climate and
    /// source references ([`PreparedClimateVolume`]) so
    /// [`Self::sample_prepared`] can refuse a cross-sampler
    /// volume instead of silently answering from its fields.
    /// Production caller: [`definition_from_config_json`]
    /// prepares + [`Self::sample_prepared`]-samples a
    /// second quart and refuses the JSON definition if it
    /// disagrees with the routed source.
    pub fn prepare_volume(
        &self,
        context: &mut SamplerContext,
        minimum: [i32; 3],
        extents: [i32; 3],
    ) -> Result<Option<PreparedClimateVolume<'a>>, BiomeSourceLaneError> {
        Ok(self
            .resolver
            .prepare_volume(context, minimum, extents)?
            .map(|volume| PreparedClimateVolume {
                volume,
                climate: self.climate,
                source: self.source,
            }))
    }

    /// Bedrock biome id at quart cell `quart` from a volume
    /// prepared by [`Self::prepare_volume`]: `Some(volume)`
    /// exactly for the multi-noise/region arms (a mapper
    /// over one included), `None` exactly for the stateless
    /// arms. The pairing is checked here, not delegated:
    /// Horizon's runtime ignores a volume handed to a
    /// stateless arm (extent checks included, so a volume
    /// prepared for another source/extent would vanish
    /// silently) and scalar-resamples climate for a
    /// multi-noise/region arm handed `None` — both mask a
    /// caller wiring mistake, so they are
    /// [`BiomeSourceLaneError::UnexpectedVolume`] /
    /// [`BiomeSourceLaneError::MissingVolume`] here, before
    /// any sampling or tie-state change. A volume stamped
    /// for a different climate sampler or resolved source
    /// is likewise [`BiomeSourceLaneError::MismatchedVolume`]
    /// (identity, not value equality: equal-valued fields
    /// from another sampler are still that sampler's volume,
    /// and a stateful field could diverge on the next
    /// extent); the same source+climate references through
    /// another sampler instance are accepted. The retained
    /// resolver is the same one [`Self::sample`] uses, so
    /// previous-leaf tie state is shared between scalar and
    /// prepared queries in walk order, and
    /// [`Self::reset_previous`] clears both. A
    /// multi-noise/region query outside the prepared extent
    /// is Horizon's `OutsideVolume` error, never an aliased
    /// neighbour cell or a scalar resample; answers map
    /// through the same Bedrock boundary as [`Self::sample`]
    /// (End collapse, unknown names error, pass12 variants).
    pub fn sample_prepared(
        &mut self,
        context: &mut SamplerContext,
        volume: Option<&PreparedClimateVolume<'_>>,
        quart: [i32; 3],
    ) -> Result<i32, BiomeSourceLaneError> {
        match (self.source.uses_climate_volume(), volume) {
            (true, None) => return Err(BiomeSourceLaneError::MissingVolume),
            (false, Some(_)) => {
                return Err(BiomeSourceLaneError::UnexpectedVolume)
            }
            _ => {}
        }
        if let Some(prepared) = volume {
            if !std::ptr::eq(prepared.climate, self.climate)
                || !std::ptr::eq(prepared.source, self.source)
            {
                return Err(BiomeSourceLaneError::MismatchedVolume);
            }
        }
        let name = self
            .resolver
            .sample_prepared(context, volume.map(|prepared| &prepared.volume), quart)?;
        bedrock_id_for_resolved_name(name)
    }

    /// Five-way End answer for a resolved End source, with
    /// nothing discarded — the resolved twin of
    /// [`BedrockBiomeSource::end_biome_diagnostic_quart`].
    /// Pass17 audit: the direct End source preserves variant
    /// + exact erosion sample in [`EndBiomeDiagnostic`]
    /// (whose `#[must_use]` exists to prevent reducing it to
    /// id 9), but a definition-driven End source sampled
    /// through this lane could only return that id — the
    /// variant and the deciding erosion value/position were
    /// dropped inside [`Self::sample`], so the first caller
    /// wiring a resolved `the_end` definition got strictly
    /// less evidence than the direct path for the same
    /// Horizon sample. This runs Horizon's resolver over a
    /// capturing wrapper around the erosion sampler given
    /// to [`Self::new`] (a local resolver, so the retained
    /// resolver's tie state is untouched; End holds none
    /// anyway) and reports the captured sample. Centre
    /// quart cells sample erosion zero times, as Horizon
    /// bypasses it there, so even a failing erosion sampler
    /// cannot break a centre answer; outside the centre a
    /// failing sampler is `Sample(..)` (pass12), never a
    /// fabricated value. A non-End source is
    /// `NotEndSource`, and a hand-built End source carrying
    /// a name outside the five Java End biomes is
    /// `UnknownJavaBiome` naming it — never collapsed to a
    /// variant it is not. Production caller:
    /// [`definition_from_config_json`] cross-checks the
    /// resolved End diagnostic against the routed
    /// source's before config accepts a JSON End
    /// definition; the erosion identity status is
    /// unchanged
    /// ([`VANILLA_END_EROSION_IDENTITY_PROVEN`] is `false`).
    pub fn end_biome_diagnostic(
        &mut self,
        context: &mut SamplerContext,
        quart: [i32; 3],
    ) -> Result<EndBiomeDiagnostic, BiomeSourceLaneError> {
        if !matches!(self.source, ResolvedBiomeSource::End(_)) {
            return Err(BiomeSourceLaneError::NotEndSource);
        }
        let capturing = CapturingErosion {
            inner: self.erosion,
            captured: std::sync::Mutex::new(None),
            samples: std::sync::atomic::AtomicUsize::new(0),
        };
        let name = self
            .source
            .resolver(self.climate, &capturing)
            .sample(context, quart)?;
        let biome = EndBiome::from_java_name(name)
            .ok_or_else(|| BiomeSourceLaneError::UnknownJavaBiome(name.to_owned()))?;
        let captured = *capturing.captured.lock().unwrap();
        Ok(EndBiomeDiagnostic {
            biome,
            quart,
            erosion: captured.map(|(_, value)| value),
            erosion_position: captured.map(|(position, _)| position),
            erosion_samples: capturing
                .samples
                .load(std::sync::atomic::Ordering::Relaxed),
        })
    }

    /// Clear the previous-leaf tie state between walks.
    /// Horizon exposes no reset on its resolver/searcher, so
    /// this rebuilds the resolver from the same source and
    /// samplers — a fresh resolver's previous result is
    /// `None`, exactly the state [`Self::new`] starts in (the
    /// same rebuild `BiomeSearcher::reset_previous` does).
    /// Fixed/checkerboard/End resolvers hold no sample
    /// history, so for them this is a truthful no-op in
    /// effect, not a missing arm.
    pub fn reset_previous(&mut self) {
        self.resolver = self.source.resolver(self.climate, self.erosion);
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;
    use std::sync::Arc;
    use crate::biome_params::{
        quart_from_block, BIOME_DESERT, BIOME_DRIPSTONE_CAVES,
        BIOME_LUSH_CAVES, BIOME_PLAINS,
    };
    use crate::dimensions::{
        BIOME_BASALT_DELTAS, BIOME_CRIMSON_FOREST, BIOME_WARPED_FOREST,
    };

    #[test]
    fn decode_ignores_stray_base_on_non_mapper() {
        // A stray `base` on a non-mapper document is an
        // unknown field Horizon's codec ignores, so an
        // invalid inline multi-noise list inside it must
        // not refuse a document that decodes fine (the
        // null-free stray-`config` rule). Only a real
        // mapper root's `base` is validated as a source.
        let stray = r#"{"type":"minecraft:multi_noise","biomes":[],"preset":"minecraft:overworld"}"#;
        // Every vanilla kind, not only fixed/checkerboard:
        // the stray `base` must neither refuse the document
        // nor alter the definition it decodes to (equality
        // with the plain twin, not merely `is_ok`).
        let parameters = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        for plain in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#.to_owned(),
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"]}"#
                .to_owned(),
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#
                .to_owned(),
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":[{{"parameters":{parameters},"biome":"minecraft:plains"}}]}}"#
            ),
            r#"{"type":"minecraft:the_end"}"#.to_owned(),
        ] {
            let with_stray = format!(
                "{},\"base\":{stray}}}",
                plain.strip_suffix('}').unwrap()
            );
            assert_eq!(
                decode_definition(&with_stray).unwrap(),
                decode_definition(&plain).unwrap(),
                "json {with_stray}"
            );
        }
        // Nulls inside a stray `base` still refuse on every
        // kind: the any-null rule has no stray-field
        // exemption, even where the stray subtree itself
        // is otherwise ignored.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains","base":{"x":null}}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"base":{"x":[null]}}"#,
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld","base":{"x":null}}"#,
            r#"{"type":"minecraft:multi_noise","biomes":[{"parameters":{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0},"biome":"minecraft:plains","base":{"x":null}}]}"#,
            r#"{"type":"minecraft:the_end","base":{"x":null}}"#,
            // `base` itself null is no more exempt than a
            // null inside it.
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains","base":null}"#,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
    }

    // Test-local forms of the zero-caller pub wrappers this
    // lane deleted: coverage of the retained core entries
    // (name mapping, catalog encode, retained sampler) stays,
    // production surface does not.
    fn constant_climate(values: [f32; 6]) -> ClimateSampler {
        ClimateSampler::new(values.map(|v| {
            std::sync::Arc::new(horizon_core::density::ConstantSampler(v))
                as std::sync::Arc<dyn DensitySampler>
        }))
    }

    fn fixed_java_name(
        name: &str,
    ) -> Result<BedrockBiomeSource, BiomeSourceLaneError> {
        BedrockBiomeSource::fixed(bedrock_id_for_name(name)?)
    }

    fn checkerboard_java_names(
        names: &[&str],
        scale: i32,
    ) -> Result<BedrockBiomeSource, BiomeSourceLaneError> {
        let ids = names
            .iter()
            .map(|name| bedrock_id_for_name(name))
            .collect::<Result<Vec<_>, _>>()?;
        BedrockBiomeSource::checkerboard(ids, scale)
    }

    fn sample_resolved(
        source: &ResolvedBiomeSource,
        climate: &ClimateSampler,
        erosion: &dyn DensitySampler,
        context: &mut SamplerContext,
        quart: [i32; 3],
    ) -> Result<i32, BiomeSourceLaneError> {
        ResolvedBiomeSampler::new(source, climate, erosion)
            .sample(context, quart)
    }

    fn end_at(erosion: f32, quart: [i32; 3]) -> EndBiome {
        let mut source = BedrockBiomeSource::end();
        let sampler = horizon_core::density::ConstantSampler(erosion);
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&sampler, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        source.end_biome_quart(quart, &mut inputs).unwrap()
    }

    #[test]
    fn decode_refuses_null_inside_non_mapper_config() {
        // Only a real mapper root's `config` subtree is
        // opaque; a `config` key on any other document (or
        // inside an inline entry) is not mapper grammar,
        // so its inner nulls refuse like any other null
        // instead of decoding silently.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains","config":{"x":null}}"#,
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains","config":null}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"config":{"x":[null]}}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"config":null}"#,
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld","config":{"x":null}}"#,
            r#"{"type":"minecraft:multi_noise","biomes":[{"parameters":{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0},"biome":"minecraft:plains","config":{"x":null}}]}"#,
            r#"{"type":"minecraft:multi_noise","biomes":[{"parameters":{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0},"biome":"minecraft:plains","config":null}]}"#,
            r#"{"type":"minecraft:the_end","config":{"x":null}}"#,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
        // No over-refusal: a null-free extra `config` is
        // still just an ignored unknown field on every
        // vanilla kind, as in Horizon's codec — it neither
        // refuses the document nor alters the definition
        // (equality with the plain twin). Both stray
        // fields together likewise do not make the
        // document mapper-shaped: the invalid inline list
        // inside the stray `base` stays ignored.
        for plain in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"]}"#,
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
            r#"{"type":"minecraft:the_end"}"#,
        ] {
            let with_config = format!(
                "{},\"config\":{{\"x\":1}}}}",
                plain.strip_suffix('}').unwrap()
            );
            assert_eq!(
                decode_definition(&with_config).unwrap(),
                decode_definition(plain).unwrap(),
                "json {with_config}"
            );
        }
        assert_eq!(
            decode_definition(
                r#"{"type":"minecraft:fixed","biome":"minecraft:plains","config":{"x":1},"base":{"type":"minecraft:multi_noise","biomes":[],"preset":"minecraft:overworld"}}"#
            )
            .unwrap(),
            decode_definition(
                r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#
            )
            .unwrap()
        );
    }

    #[test]
    fn fixed_and_checkerboard_are_horizon_answers() {
        let mut fixed = fixed_java_name("minecraft:plains").unwrap();
        assert_eq!(
            fixed.sample_quart([9, 9, 9], &mut SampleInputs::none()).unwrap(),
            BIOME_PLAINS
        );
        // Scale 0: cell = (qx>>2) + (qz>>2), euclid mod 2.
        let mut board =
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, BIOME_DESERT], 0).unwrap();
        let row: Vec<i32> = (0..4)
            .map(|qx| {
                board
                    .sample_quart([qx * 4, 0, 0], &mut SampleInputs::none())
                    .unwrap()
            })
            .collect();
        assert_eq!(row, [BIOME_PLAINS, BIOME_DESERT, BIOME_PLAINS, BIOME_DESERT]);
        // Negative quart cells wrap euclid-style, never negative-index.
        assert_eq!(
            board
                .sample_quart([-4, 0, 0], &mut SampleInputs::none())
                .unwrap(),
            BIOME_DESERT
        );
        // Empty checkerboard: refused at construction, not
        // deferred to every sample as Horizon defers it.
        assert!(matches!(
            BedrockBiomeSource::checkerboard(vec![], 2),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        // Java-only End names have no Bedrock id: refused.
        assert!(matches!(
            fixed_java_name("minecraft:end_highlands"),
            Err(BiomeSourceLaneError::UnknownJavaBiome(_))
        ));
        // Nether + the_end names have real Bedrock ids (pass3).
        for (name, id) in [
            ("minecraft:nether_wastes", BIOME_HELL),
            ("soul_sand_valley", BIOME_SOULSAND_VALLEY),
            ("minecraft:crimson_forest", BIOME_CRIMSON_FOREST),
            ("minecraft:warped_forest", BIOME_WARPED_FOREST),
            ("minecraft:basalt_deltas", BIOME_BASALT_DELTAS),
            ("minecraft:the_end", BIOME_THE_END),
        ] {
            let mut src = fixed_java_name(name).unwrap();
            assert_eq!(
                src.sample_quart([0, 0, 0], &mut SampleInputs::none()).unwrap(),
                id,
                "{name}"
            );
            assert_eq!(src.possible_java_names().len(), 1);
            assert!(src.possible_java_names()[0].starts_with("minecraft:"));
        }
    }

    // Production caller surface for the checkerboard arm,
    // now server-routed (module header): these tests pin
    // exactly what production calls — construct once (via
    // `Config::checkerboard_source`), sample a chunk walk
    // with `SampleInputs::none()`, read `possible_*`,
    // propagate `BiomeSourceLaneError`.
    #[test]
    fn checkerboard_caller_surface_chunk_walk_is_stateless() {
        // One source, reused for a whole walk (the shape a
        // generation caller needs), at a scale the row test
        // above does not cover: scale 1 shifts by 3, so one
        // cell spans 8 quart cells. Expected answers come
        // from Horizon's formula written out independently:
        // cell = (qx >> 3) + (qz >> 3), index rem_euclid len.
        let ids = vec![BIOME_PLAINS, BIOME_DESERT, BIOME_HELL];
        let mut board = BedrockBiomeSource::checkerboard(ids.clone(), 1).unwrap();
        assert_eq!(board.possible_bedrock_ids(), ids);
        let quarts: Vec<[i32; 3]> = (-20..20)
            .flat_map(|qx| (-20..20).map(move |qz| [qx, 7, qz]))
            .collect();
        let expected = |quart: [i32; 3]| {
            ids[((quart[0] >> 3) + (quart[2] >> 3)).rem_euclid(3) as usize]
        };
        let forward: Vec<i32> = quarts
            .iter()
            .map(|quart| {
                board
                    .sample_quart(*quart, &mut SampleInputs::none())
                    .unwrap()
            })
            .collect();
        for (quart, got) in quarts.iter().zip(&forward) {
            assert_eq!(*got, expected(*quart), "quart {quart:?}");
        }
        // Order independence: the same source walked in
        // reverse, then reset and walked again, answers
        // identically — no previous-result state leaks
        // between columns or walks (unlike the overworld
        // searcher, whose reset this arm truthfully no-ops).
        let reverse: Vec<i32> = quarts
            .iter()
            .rev()
            .map(|quart| {
                board
                    .sample_quart(*quart, &mut SampleInputs::none())
                    .unwrap()
            })
            .collect();
        assert_eq!(
            reverse,
            forward.iter().rev().copied().collect::<Vec<_>>()
        );
        board.reset_previous();
        for (quart, got) in quarts.iter().zip(&forward) {
            assert_eq!(
                board
                    .sample_quart(*quart, &mut SampleInputs::none())
                    .unwrap(),
                *got,
                "after reset, quart {quart:?}"
            );
            // Y never participates, at either extreme.
            for y in [-64, i32::MAX] {
                assert_eq!(
                    board
                        .sample_quart([quart[0], y, quart[2]], &mut SampleInputs::none())
                        .unwrap(),
                    *got,
                    "y {y}, quart {quart:?}"
                );
            }
        }
        // Sampling does not mutate the possible-list report.
        assert_eq!(board.possible_bedrock_ids(), ids);
        assert_eq!(board.possible_java_names().len(), 3);
        // A generation caller may move the source to its
        // worker thread; sampling itself stays `&mut`.
        fn assert_send<T: Send>() {}
        assert_send::<BedrockBiomeSource>();
    }

    #[test]
    fn checkerboard_caller_surface_ignores_unused_inputs_and_matches_wrapper() {
        // The two retained entry points an integrator can
        // pick — this source directly, or the one-shot
        // `biome_params::checkerboard_biome_at_quart` wrapper
        // — agree at every in-range scale/quart, quart
        // extremes included, so the choice is purely
        // construct-once vs one-shot. (Out-of-range scales
        // refuse identically at both entries; pinned in
        // the error-contract test below.)
        let ids = vec![BIOME_PLAINS, BIOME_DESERT];
        let quarts = [
            [0, 0, 0],
            [4, 0, -4],
            [-1, 99, 1],
            [i32::MAX, 0, i32::MIN],
            [i32::MIN, 0, i32::MAX],
        ];
        for scale in [0, 2, 62] {
            let mut board =
                BedrockBiomeSource::checkerboard(ids.clone(), scale).unwrap();
            for quart in quarts {
                assert_eq!(
                    board
                        .sample_quart(quart, &mut SampleInputs::none())
                        .unwrap(),
                    crate::biome_params::checkerboard_biome_at_quart(
                        ids.clone(),
                        scale,
                        quart,
                    )
                    .unwrap(),
                    "scale {scale}, quart {quart:?}"
                );
            }
        }
        // Inputs this arm does not need are neither required
        // nor consumed: a caller that uniformly supplies
        // erosion/climate/depth (even NaN climate) gets the
        // same answer, and the erosion sampler is never
        // sampled — no MissingClimate/MissingErosion can
        // leak out of the checkerboard arm.
        let mut board =
            BedrockBiomeSource::checkerboard(ids, 0).unwrap();
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        assert_eq!(board.sample_quart([4, 0, 0], &mut inputs).unwrap(), BIOME_DESERT);
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn checkerboard_large_scales_keep_java_masked_shift() {
        // Horizon/Java shift distances mask modulo 32, so
        // in-codec scales 30 and 62 both shift by 0 (cell =
        // qx + qz, wrapping) and scale 31 shifts by 1 — not
        // by a clamped 31, which would answer one biome
        // almost everywhere. The wrapper-agreement test
        // above cannot catch that: both entries share the
        // same Horizon sampler, so both would drift together.
        let ids = vec![BIOME_PLAINS, BIOME_DESERT];
        for scale in [30, 62] {
            let mut board =
                BedrockBiomeSource::checkerboard(ids.clone(), scale).unwrap();
            for (quart, expected) in [
                ([0, 0, 0], BIOME_PLAINS),
                ([1, 0, 0], BIOME_DESERT),
                ([2, 0, 0], BIOME_PLAINS),
                ([-1, 0, 0], BIOME_DESERT),
                ([0, 0, -2], BIOME_PLAINS),
                // Cell sum wraps i32 before the euclid modulus.
                ([i32::MAX, 0, 1], BIOME_PLAINS),
                ([i32::MAX, 0, 2], BIOME_DESERT),
            ] {
                assert_eq!(
                    board
                        .sample_quart(quart, &mut SampleInputs::none())
                        .unwrap(),
                    expected,
                    "scale {scale}, quart {quart:?}"
                );
            }
        }
        // Scale 31 is the first masked alias past 30: shift
        // 1, so pairs of quart cells share an answer and
        // negative cells floor-shift, never truncate.
        let mut board = BedrockBiomeSource::checkerboard(ids, 31).unwrap();
        for (quart, expected) in [
            ([0, 0, 0], BIOME_PLAINS),
            ([1, 0, 0], BIOME_PLAINS),
            ([2, 0, 0], BIOME_DESERT),
            ([3, 0, 0], BIOME_DESERT),
            ([-1, 0, 0], BIOME_DESERT),
            ([-2, 0, 0], BIOME_DESERT),
            ([-3, 0, 0], BIOME_PLAINS),
        ] {
            assert_eq!(
                board
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                expected,
                "scale 31, quart {quart:?}"
            );
        }
    }

    #[test]
    fn checkerboard_quart_geometry_negative_chunks_floor_not_truncate() {
        // Geometry chain production actually walks for a
        // block column: `quart_origin(block)` in worldgen,
        // then the installed board sampled at
        // `[qx >> 2, 0, qz >> 2]`
        // (`installed_biome_at_quart_origin`). The quart
        // tests above start from quart coords, so they
        // cannot catch a truncation-toward-zero anywhere in
        // that chain -- which would move blocks -3..=-1 of
        // chunk -1 into quart 0 / chunk 0 and flip their
        // biome. Pin the floor boundaries first.
        for (block, quart, origin) in [
            (-17, -5, -20),
            (-16, -4, -16),
            (-13, -4, -16),
            (-12, -3, -12),
            (-5, -2, -8),
            (-4, -1, -4),
            (-1, -1, -4),
            (0, 0, 0),
        ] {
            assert_eq!(quart_from_block(block), quart, "block {block}");
            assert_eq!(
                crate::biome_params::quart_origin(block),
                origin,
                "block {block}"
            );
        }
        // The composed production quart is the block's own
        // quart cell on both sides of the origin.
        for block in -64..64 {
            assert_eq!(
                crate::biome_params::quart_origin(block) >> 2,
                quart_from_block(block),
                "block {block}"
            );
        }
        // Sample exactly as worldgen samples the installed
        // board: quart-origin block coords, shifted back
        // to quart cells.
        fn at(board: &mut BedrockBiomeSource, x: i32, z: i32) -> i32 {
            board
                .sample_quart(
                    [
                        crate::biome_params::quart_origin(x) >> 2,
                        0,
                        crate::biome_params::quart_origin(z) >> 2,
                    ],
                    &mut SampleInputs::none(),
                )
                .unwrap()
        }
        // Scale 0 shifts quart coords by 2, so one checker
        // cell is 4 quart cells = 16 blocks = exactly one
        // chunk: every block column of a chunk answers the
        // chunk's biome, and chunk (cx, cz) takes index
        // (cx + cz) rem_euclid 3 -- negative chunks wrap
        // euclid-style, never truncate toward chunk 0.
        // Rows cx = -3..=0, columns cz = -3..=0.
        let ids = [BIOME_PLAINS, BIOME_DESERT, BIOME_HELL];
        let table = [
            [0, 1, 2, 0],
            [1, 2, 0, 1],
            [2, 0, 1, 2],
            [0, 1, 2, 0],
        ];
        let mut board =
            BedrockBiomeSource::checkerboard(ids.to_vec(), 0).unwrap();
        for (i, cx) in (-3..=0).enumerate() {
            for (j, cz) in (-3..=0).enumerate() {
                for lx in 0..16 {
                    for lz in 0..16 {
                        assert_eq!(
                            at(&mut board, cx * 16 + lx, cz * 16 + lz),
                            ids[table[i][j]],
                            "chunk ({cx}, {cz}) block ({}, {})",
                            cx * 16 + lx,
                            cz * 16 + lz
                        );
                    }
                }
            }
        }
        // Scale 1 shifts by 3, so one cell spans two
        // chunks -- and floor geometry pairs the negative
        // chunks as (-4, -3), (-2, -1), never (-1, 0):
        // chunk -1 (quart -4..=-1) shares its cell with
        // chunk -2, not with chunk 0 across the origin.
        let pair = [BIOME_PLAINS, BIOME_DESERT];
        let mut board =
            BedrockBiomeSource::checkerboard(pair.to_vec(), 1).unwrap();
        for (cx, want) in (-4..=2).zip([
            BIOME_PLAINS,
            BIOME_PLAINS,
            BIOME_DESERT,
            BIOME_DESERT,
            BIOME_PLAINS,
            BIOME_PLAINS,
            BIOME_DESERT,
        ]) {
            for lx in 0..16 {
                for lz in 0..16 {
                    assert_eq!(
                        at(&mut board, cx * 16 + lx, lz),
                        want,
                        "scale 1 chunk ({cx}, 0) block ({}, {lz})",
                        cx * 16 + lx
                    );
                }
            }
        }
        // The same pairing on the z axis: diagonal chunk
        // (-1, -1) is plains (cell -1 + -1), while the
        // chunks straddling one axis each are desert.
        for ((cx, cz), want) in [
            ((-1, -1), BIOME_PLAINS),
            ((-1, 0), BIOME_DESERT),
            ((0, -1), BIOME_DESERT),
            ((0, 0), BIOME_PLAINS),
            ((-2, -2), BIOME_PLAINS),
            ((-3, -1), BIOME_DESERT),
        ] {
            for lx in [0, 15] {
                for lz in [0, 15] {
                    assert_eq!(
                        at(&mut board, cx * 16 + lx, cz * 16 + lz),
                        want,
                        "scale 1 chunk ({cx}, {cz})"
                    );
                }
            }
        }
        // Scale 2 shifts by 4, so one cell spans 16 quart
        // cells = 64 blocks = four chunks. Floor geometry
        // groups the negative chunks as (-8..=-5) and
        // (-4..=-1) -- never (-3..=0) across the origin.
        // Three biomes keep cell -2 distinct from cell 0
        // (a pair would alias them), so a truncation that
        // pulled chunk -1 into cell 0, or chunk -5 into
        // cell -1, flips the answer. Row cz = 0, cx =
        // -9..=4: cells -3, -2 x4, -1 x4, 0 x4, 1.
        let mut board =
            BedrockBiomeSource::checkerboard(ids.to_vec(), 2).unwrap();
        for (cx, want) in (-9..=4).zip([
            BIOME_PLAINS,
            BIOME_DESERT,
            BIOME_DESERT,
            BIOME_DESERT,
            BIOME_DESERT,
            BIOME_HELL,
            BIOME_HELL,
            BIOME_HELL,
            BIOME_HELL,
            BIOME_PLAINS,
            BIOME_PLAINS,
            BIOME_PLAINS,
            BIOME_PLAINS,
            BIOME_DESERT,
        ]) {
            for lx in 0..16 {
                for lz in 0..16 {
                    assert_eq!(
                        at(&mut board, cx * 16 + lx, lz),
                        want,
                        "scale 2 chunk ({cx}, 0) block ({}, {lz})",
                        cx * 16 + lx
                    );
                }
            }
        }
        // Exact 64-block cell boundaries on x (z = 0):
        // -65 is the last block of cell -2, -64..=-1 is
        // cell -1 whole, 0..=63 cell 0, 64 opens cell 1.
        for (x, want) in [
            (-65, BIOME_DESERT),
            (-64, BIOME_HELL),
            (-1, BIOME_HELL),
            (0, BIOME_PLAINS),
            (63, BIOME_PLAINS),
            (64, BIOME_DESERT),
        ] {
            assert_eq!(at(&mut board, x, 0), want, "scale 2 block x {x}");
            assert_eq!(at(&mut board, 0, x), want, "scale 2 block z {x}");
        }
        // Diagonal negative chunks sum both floored cells:
        // (-1, -1) and (-4, -4) share cell (-1, -1), while
        // (-5, -1) steps to (-2, -1) and (-5, -5) to
        // (-2, -2); neither straddles the origin pairing.
        for ((cx, cz), want) in [
            ((-1, -1), BIOME_DESERT),
            ((-4, -4), BIOME_DESERT),
            ((-5, -1), BIOME_PLAINS),
            ((-1, -5), BIOME_PLAINS),
            ((-5, -5), BIOME_HELL),
            ((-8, -4), BIOME_PLAINS),
            ((-1, 0), BIOME_HELL),
            ((0, -1), BIOME_HELL),
            ((3, 3), BIOME_PLAINS),
            ((4, 4), BIOME_HELL),
        ] {
            for lx in [0, 15] {
                for lz in [0, 15] {
                    assert_eq!(
                        at(&mut board, cx * 16 + lx, cz * 16 + lz),
                        want,
                        "scale 2 chunk ({cx}, {cz})"
                    );
                }
            }
        }
        // Exhaustive scale-2 negative geometry: EVERY
        // block column from the last block of cell -3
        // (-129) through the first block of cell 1 (64),
        // on both axes -- cells -2, -1 and 0 whole, plus
        // both outer boundary strips. The expected cell
        // is floor division by the 64-block cell width
        // (div_euclid), never truncation toward zero, so
        // any block in -64..=-1 landing in cell 0, or in
        // -128..=-65 landing in cell -1, flips its biome
        // against the three-biome cycle and fails here.
        // Sampled through the same production chain
        // (`at`), so quart_origin, the >> 2 back-shift
        // and the board's scale shift are all pinned
        // together at every negative block, not just at
        // chunk corners and named boundaries above.
        for x in -129i32..=64 {
            for z in -129i32..=64 {
                let cell = x.div_euclid(64) + z.div_euclid(64);
                assert_eq!(
                    at(&mut board, x, z),
                    ids[cell.rem_euclid(3) as usize],
                    "scale 2 exhaustive block ({x}, {z})"
                );
            }
        }
    }

    #[test]
    fn checkerboard_geometry_floor_scales_past_two() {
        // The geometry pin above stops at scale 2
        // (64-block cells). Nothing there catches a shift
        // clamped at scale 2, or a floor that degrades to
        // truncation once cells span many chunks, so pin
        // the same production chain (`quart_origin` block
        // coords shifted back to quart cells, then the
        // board) at scale 3 exhaustively on both axes and
        // at every cell boundary for scales 4..=12. Cell
        // width in blocks is 16 << scale; the expected
        // cell is floor division by that width
        // (`div_euclid`), so blocks -width..=-1 are cell
        // -1 whole -- never pulled across the origin into
        // cell 0 -- at every scale. Three biomes keep
        // cells -2, -1 and 0 distinct (a pair would alias
        // -2 with 0 and hide exactly that drift).
        let ids = [BIOME_PLAINS, BIOME_DESERT, BIOME_HELL];
        fn at(board: &mut BedrockBiomeSource, x: i32, z: i32) -> i32 {
            board
                .sample_quart(
                    [
                        crate::biome_params::quart_origin(x) >> 2,
                        0,
                        crate::biome_params::quart_origin(z) >> 2,
                    ],
                    &mut SampleInputs::none(),
                )
                .unwrap()
        }
        // Scale 3: 128-block cells. Named boundaries on
        // both axes: -257 opens cell -3, -256..=-129 is
        // cell -2, -128..=-1 cell -1, 0..=127 cell 0,
        // 128..=255 cell 1, 256 opens cell 2.
        let mut board =
            BedrockBiomeSource::checkerboard(ids.to_vec(), 3).unwrap();
        for (coord, want) in [
            (-257, BIOME_PLAINS),
            (-256, BIOME_DESERT),
            (-129, BIOME_DESERT),
            (-128, BIOME_HELL),
            (-1, BIOME_HELL),
            (0, BIOME_PLAINS),
            (127, BIOME_PLAINS),
            (128, BIOME_DESERT),
            (255, BIOME_DESERT),
            (256, BIOME_HELL),
        ] {
            assert_eq!(at(&mut board, coord, 0), want, "scale 3 x {coord}");
            assert_eq!(at(&mut board, 0, coord), want, "scale 3 z {coord}");
        }
        // Exhaustive scale-3 axis: every block from the
        // last of cell -3 through the first of cell 2,
        // on x, on z, and on the diagonal (both floored
        // cells summed, so (-1, -1) is cell sum -2, not
        // the origin cell a truncation would give).
        for coord in -257i32..=256 {
            let cell = coord.div_euclid(128);
            let want = ids[cell.rem_euclid(3) as usize];
            assert_eq!(at(&mut board, coord, 0), want, "scale 3 x {coord}");
            assert_eq!(at(&mut board, 0, coord), want, "scale 3 z {coord}");
            assert_eq!(
                at(&mut board, coord, coord),
                ids[(2 * cell).rem_euclid(3) as usize],
                "scale 3 diagonal {coord}"
            );
        }
        // Chunk grouping at scale 3: eight chunks per
        // cell, grouped (-8..=-1) and (0..=7) -- chunk
        // -1 shares its cell with chunk -8, never with
        // chunk 0 across the origin; chunk -9 already
        // belongs to cell -2 and chunk 8 to cell 1.
        for cx in -9i32..=8 {
            let want = ids[(cx * 16).div_euclid(128).rem_euclid(3) as usize];
            for lx in [0, 15] {
                assert_eq!(
                    at(&mut board, cx * 16 + lx, 0),
                    want,
                    "scale 3 chunk {cx} lx {lx}"
                );
                assert_eq!(
                    at(&mut board, 0, cx * 16 + lx),
                    want,
                    "scale 3 chunk z {cx} lz {lx}"
                );
            }
        }
        // Diagonal/straddle pairs sum both floored cells:
        // (-129, -1) steps to (-2, -1), (-128, 128)
        // cancels to cell sum 0, and neither axis alone
        // straddling the origin flips the pair.
        for ((x, z), want) in [
            ((-1, -1), BIOME_DESERT),
            ((-128, -128), BIOME_DESERT),
            ((-129, -1), BIOME_PLAINS),
            ((-1, 0), BIOME_HELL),
            ((0, -1), BIOME_HELL),
            ((-128, 127), BIOME_HELL),
            ((-128, 128), BIOME_PLAINS),
            ((127, 127), BIOME_PLAINS),
            ((128, 128), BIOME_HELL),
        ] {
            assert_eq!(at(&mut board, x, z), want, "scale 3 block ({x}, {z})");
        }
        // Scales 4..=12 (256..=65536-block cells): every
        // cell boundary around the origin, on each axis,
        // on the diagonal, and paired against block -1
        // (cell -1 on the other axis). A shift clamped
        // below the requested scale moves every one of
        // these boundaries; truncation toward zero moves
        // only the negative ones -- both flip a biome
        // against the three-biome cycle here.
        for scale in 4..=12 {
            let width = 1i32 << (scale + 4);
            let mut board =
                BedrockBiomeSource::checkerboard(ids.to_vec(), scale).unwrap();
            for coord in [
                -2 * width - 1,
                -2 * width,
                -width - 1,
                -width,
                -1,
                0,
                width - 1,
                width,
                2 * width - 1,
                2 * width,
            ] {
                let cell = coord.div_euclid(width);
                let want = ids[cell.rem_euclid(3) as usize];
                assert_eq!(
                    at(&mut board, coord, 0),
                    want,
                    "scale {scale} x {coord}"
                );
                assert_eq!(
                    at(&mut board, 0, coord),
                    want,
                    "scale {scale} z {coord}"
                );
                assert_eq!(
                    at(&mut board, coord, coord),
                    ids[(2 * cell).rem_euclid(3) as usize],
                    "scale {scale} diagonal {coord}"
                );
                assert_eq!(
                    at(&mut board, coord, -1),
                    ids[(cell - 1).rem_euclid(3) as usize],
                    "scale {scale} block ({coord}, -1)"
                );
            }
        }
    }

    #[test]
    fn unused_inputs_never_sampled_or_validated_by_other_arms() {
        // Dispatch regression (checkerboard arm pinned
        // above): a caller supplying every input uniformly
        // must not have an input its arm does not use
        // sampled or validated. A failing erosion sampler
        // plus NaN climate/depth therefore cannot turn a
        // fixed, overworld, or centre-End answer into an
        // error — only the arm's own input decides.
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        let mut fixed = BedrockBiomeSource::fixed(BIOME_DESERT).unwrap();
        assert_eq!(
            fixed.sample_quart([9, 9, 9], &mut inputs).unwrap(),
            BIOME_DESERT
        );
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));

        // Overworld uses climate/depth only: the supplied
        // erosion sampler is untouched and the report form
        // fabricates no End variant.
        let climate5 = [0.1, 0.0, 0.3, 0.2, 0.0];
        let expected = BedrockBiomeSource::overworld().sample_climate(climate5, 0.0);
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: Some(climate5),
            depth: 0.0,
        };
        let report = BedrockBiomeSource::overworld()
            .sample_quart_report([0, 16, 0], &mut inputs)
            .unwrap();
        assert_eq!(report.bedrock_id, expected);
        assert_eq!(report.end_variant, None);
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));

        // Centre End bypasses erosion positionally, so even
        // through the report form a failing sampler and NaN
        // climate/depth leave Center/id 9 untouched.
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        let report = BedrockBiomeSource::end()
            .sample_quart_report([0, 16, 0], &mut inputs)
            .unwrap();
        assert_eq!(report.bedrock_id, BIOME_THE_END);
        assert_eq!(report.end_variant, Some(EndBiome::Center));
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn outer_end_ignores_nan_climate_and_reports_missing_erosion() {
        // Complement of the centre-End arm above: outside
        // the centre the End arm's only input is erosion,
        // so NaN climate/depth supplied uniformly must
        // neither be validated nor mask the erosion answer
        // — and when erosion is absent the error names
        // erosion, never the irrelevant climate.
        let sampler = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&sampler, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        let report = BedrockBiomeSource::end()
            .sample_quart_report([300, 16, 0], &mut inputs)
            .unwrap();
        assert_eq!(report.bedrock_id, BIOME_THE_END);
        assert_eq!(report.end_variant, Some(EndBiome::Midlands));

        let mut inputs = SampleInputs {
            erosion: None,
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        assert!(matches!(
            BedrockBiomeSource::end()
                .sample_quart_report([300, 16, 0], &mut inputs),
            Err(BiomeSourceLaneError::MissingErosion)
        ));
    }

    #[test]
    fn fixed_biomes_at_quarts_propagates_error_never_plains() {
        // The requested biome is the answer at every quart,
        // extremes included — desert stays desert, and
        // plains appears only when plains was requested.
        let quarts = [[0, 0, 0], [9, 9, 9], [i32::MAX, 0, i32::MIN]];
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(BIOME_DESERT, &quarts)
                .unwrap(),
            vec![BIOME_DESERT; quarts.len()]
        );
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(BIOME_PLAINS, &quarts)
                .unwrap(),
            vec![BIOME_PLAINS; quarts.len()]
        );
        // An unknown id propagates, naming itself, instead
        // of silently filling every column with plains
        // (the old per-column `unwrap_or(BIOME_PLAINS)`).
        for bad in [-1, 9999] {
            assert!(matches!(
                BedrockBiomeSource::fixed_biomes_at_quarts(bad, &quarts),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                    if got == bad
            ), "bad id {bad}");
            // Zero columns do not hide a bad configured id:
            // validation runs before sampling, not per cell.
            assert!(matches!(
                BedrockBiomeSource::fixed_biomes_at_quarts(bad, &[]),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                    if got == bad
            ), "bad id {bad}, empty quarts");
        }
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(BIOME_DESERT, &[])
                .unwrap(),
            Vec::<i32>::new()
        );
    }

    #[test]
    fn flat_bulk_fill_and_whitespace_contract_pinned() {
        // Bulk fill is the flat chunk's actual shape (256
        // columns, header), but the pins above exercise it
        // only for desert/plains and two bad ids: pin every
        // registered id at full chunk width, length/order
        // preserved (duplicates included), and every gap
        // id refusing all-or-nothing -- nonempty and empty
        // alike, so no column is ever filled with a
        // substitute and a bad id cannot hide behind zero
        // columns. Agreement with the config constructor
        // per row: the bulk id is the id flat config
        // resolves that row's name to.
        let quarts: Vec<[i32; 3]> = (0..256)
            .map(|i| [i % 16, -64 + i, i / 16])
            .collect();
        for (id, name) in BIOME_NAMES {
            let filled =
                BedrockBiomeSource::fixed_biomes_at_quarts(*id, &quarts)
                    .unwrap_or_else(|e| panic!("bulk id {id}: {e}"));
            assert_eq!(filled.len(), 256, "bulk id {id}");
            assert!(
                filled.iter().all(|got| got == id),
                "bulk id {id} ({name})"
            );
            assert_eq!(
                BedrockBiomeSource::flat_from_config(name)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![*id],
                "flat config {name}"
            );
        }
        let dup = [[5, 5, 5], [5, 5, 5], [i32::MIN, 0, i32::MAX]];
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(BIOME_DESERT, &dup)
                .unwrap(),
            vec![BIOME_DESERT; dup.len()]
        );
        for id in (-2..=200).chain([i32::MIN, i32::MAX]) {
            if BIOME_NAMES.iter().any(|(known, _)| *known == id) {
                continue;
            }
            for cells in [&quarts[..], &[][..]] {
                assert!(
                    matches!(
                        BedrockBiomeSource::fixed_biomes_at_quarts(
                            id, cells
                        ),
                        Err(BiomeSourceLaneError::UnknownBedrockBiomeId(
                            got
                        )) if got == id
                    ),
                    "bulk bad id {id}, {} cells",
                    cells.len()
                );
            }
        }
        // Trimming is Unicode whitespace (config values
        // routinely carry it), for names and decimal ids
        // alike; BOM / NUL / zero-width space are not
        // whitespace and are never stripped into a valid
        // biome -- they refuse naming the value verbatim.
        for (value, id) in [
            ("\u{00A0}desert\u{2003}", BIOME_DESERT),
            ("\u{000B}2\u{000C}", BIOME_DESERT),
            ("\u{2003}minecraft:plains\u{00A0}", BIOME_PLAINS),
        ] {
            assert_eq!(
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![id],
                "flat config {value:?}"
            );
        }
        for value in [
            "\u{FEFF}desert",
            "desert\u{0}",
            "\u{200B}desert",
            "desert\u{200B}",
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got == value
                ),
                "flat config {value:?}"
            );
        }
    }

    #[test]
    fn fixed_source_plains_id_is_literal_one() {
        // Wire-id pin: every other fixed-plains test in
        // this file asserts against `BIOME_PLAINS` itself,
        // so a drift in that constant (or in the name
        // table behind `bedrock_id_for_name`) would move
        // the expectation with the defect and pass. Bedrock
        // 1.21.50 plains is id 1 — the id production
        // flat/void writes for every column — so pin the
        // literal at every fixed-source entry point, not
        // the constant.
        assert_eq!(BIOME_PLAINS, 1);

        // Raw-id construction: possible set, Java name,
        // sample (extremes included), and the report form
        // all answer the literal, with no End variant
        // fabricated for a fixed source.
        let mut fixed = BedrockBiomeSource::fixed(1).unwrap();
        assert_eq!(fixed.possible_bedrock_ids(), vec![1]);
        assert_eq!(fixed.possible_java_names(), vec!["minecraft:plains"]);
        for quart in [[0, 0, 0], [9, 9, 9], [i32::MAX, 0, i32::MIN]] {
            assert_eq!(
                fixed
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                1,
                "quart {quart:?}"
            );
        }
        let report = fixed
            .sample_quart_report([0, 0, 0], &mut SampleInputs::none())
            .unwrap();
        assert_eq!(report.bedrock_id, 1);
        assert_eq!(report.end_variant, None);

        // Name construction, every accepted spelling: the
        // name table must land on the same literal id.
        for name in ["plains", ":plains", "minecraft:plains"] {
            let mut source = fixed_java_name(name).unwrap();
            assert_eq!(source.possible_bedrock_ids(), vec![1], "{name}");
            assert_eq!(
                source
                    .sample_quart([0, 0, 0], &mut SampleInputs::none())
                    .unwrap(),
                1,
                "{name}"
            );
        }

        // Config construction, name and decimal forms.
        for value in ["plains", "minecraft:plains", "1", " 1 "] {
            assert_eq!(
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![1],
                "flat config {value:?}"
            );
        }

        // Bulk fixed fill (the flat/void column shape):
        // every cell is the literal, empty stays empty.
        let quarts = [[0, 0, 0], [9, 9, 9], [i32::MAX, 0, i32::MIN]];
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(1, &quarts).unwrap(),
            vec![1; quarts.len()]
        );
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(1, &[]).unwrap(),
            Vec::<i32>::new()
        );

        // Definition-driven fixed source: Horizon's
        // `minecraft:plains` resolves to the same literal
        // on the possible-ids report.
        let resolved = resolve_definition(
            &BiomeSourceDefinition::Fixed("minecraft:plains".into()),
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved).unwrap(),
            vec![1]
        );
    }

    #[test]
    fn flat_from_config_validates_name_and_id_never_plains() {
        // Every accepted name spelling resolves to the
        // requested biome — desert stays desert at sample
        // time, extremes included, and plains appears only
        // when plains is the configured value.
        for value in [
            "desert",
            ":desert",
            "minecraft:desert",
            "  desert\t",
        ] {
            let mut source = BedrockBiomeSource::flat_from_config(value)
                .unwrap_or_else(|e| panic!("flat config {value:?}: {e}"));
            assert_eq!(source.possible_bedrock_ids(), vec![BIOME_DESERT]);
            assert_eq!(
                source
                    .sample_quart(
                        [i32::MAX, 0, i32::MIN],
                        &mut SampleInputs::none()
                    )
                    .unwrap(),
                BIOME_DESERT,
                "flat config {value:?}"
            );
        }
        // The two Bedrock aliases resolve as at the other
        // name entry points.
        for (value, id) in [
            ("hell", BIOME_HELL),
            ("minecraft:soulsand_valley", BIOME_SOULSAND_VALLEY),
            ("plains", BIOME_PLAINS),
        ] {
            assert_eq!(
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![id],
                "flat config {value:?}"
            );
        }
        // A whole-string decimal id is validated as a raw
        // id (surrounding whitespace trimmed first).
        for (value, id) in [("2", BIOME_DESERT), (" 1 ", BIOME_PLAINS)] {
            assert_eq!(
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![id],
                "flat config {value:?}"
            );
        }
        // An unknown numeric id names itself; it is never
        // rewritten to plains.
        for (value, bad) in [("-1", -1), ("9999", 9999)] {
            assert!(matches!(
                BedrockBiomeSource::flat_from_config(value),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                    if got == bad
            ), "flat config {value:?}");
        }
        // Empty/whitespace-only does not default to plains,
        // and unknown, foreign-namespace, double-namespaced,
        // wrongly-cased, or non-integer values name the
        // trimmed value instead of resolving to a substitute.
        for value in [
            "",
            "   ",
            "no_such_biome",
            "velors:desert",
            "minecraft:minecraft:desert",
            "Desert",
            "2.0",
            "desert hills",
        ] {
            assert!(matches!(
                BedrockBiomeSource::flat_from_config(value),
                Err(BiomeSourceLaneError::UnknownJavaBiome(got))
                    if got == value.trim()
            ), "flat config {value:?}");
        }
    }

    #[test]
    fn flat_from_config_config_entry_pinned_server_routed() {
        // Source pin for the production-caller state in
        // `flat_from_config`'s docs + module header
        // (needles concat!-built so this test cannot
        // satisfy them): config entry wired through this
        // constructor, flat + checkerboard server-routed
        // into chunk generation, both keys out of the
        // parse-only census, legacy plains wrapper gone.
        // Unwiring any of that fails here until the docs
        // are updated in the same change -- that failure
        // is the point, not a reason to weaken the pin.
        const CONFIG: &str = include_str!("../config.rs");
        const SERVER: &str = include_str!("../server.rs");
        const WORLDGEN: &str = include_str!("../worldgen.rs");
        fn body<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
            let at = src.find(start).expect(start);
            let rest = &src[at..];
            let stop = rest.find(end).expect(end);
            &rest[..stop]
        }
        // Parse/apply/clamp validation entry.
        let canonical = body(
            CONFIG,
            concat!("fn canonical_flat_", "biome"),
            concat!("fn checkerboard_biomes_", "error"),
        );
        assert!(
            canonical.contains(concat!(
                "BedrockBiomeSource::flat_from_",
                "config(value)")),
            "canonical_flat_biome must validate via              flat_from_config");
        // Typed getter re-validates direct field writes.
        let getter = body(
            CONFIG,
            concat!("pub fn flat_biome_", "source("),
            concat!("pub fn flat_biome_", "id("),
        );
        assert!(
            getter.contains(concat!(
                "flat_from_", "config(&self.flat_biome)")),
            "flat_biome_source must re-run flat_from_config");
        // Server-routed, not parse-only: neither key is
        // in the census any more.
        let census = body(
            CONFIG,
            concat!("pub const PARSE_ONLY_", "KEYS"),
            concat!("pub const ALL_PARSE_ONLY_", "KEYS"),
        );
        assert!(
            !census.contains("\"flat-biome\"")
                && !census.contains("\"checkerboard-biomes\""),
            "flat-biome/checkerboard-biomes stay out of              PARSE_ONLY_KEYS while server-routed");
        // Census sizes 22/27, and neither key in the
        // 27-key union either.
        assert!(
            CONFIG.contains(concat!(
                "pub const PARSE_ONLY_",
                "KEYS: [&str; 22]"))
                && CONFIG.contains(concat!(
                    "pub const ALL_PARSE_ONLY_",
                    "KEYS: [&str; 27]")),
            "config parse-only census is 22/27");
        // End at the array's own `];`, not at
        // GAMERULE_PROPERTY_KEYS: a const-assert census
        // block quoting many keys sits between the two
        // declarations, and slicing to the latter counted
        // those quoted keys too (58, not 27).
        let all_census = body(
            CONFIG,
            concat!("pub const ALL_PARSE_ONLY_", "KEYS"),
            "\n];",
        );
        assert!(
            !all_census.contains("\"flat-biome\"")
                && !all_census
                    .contains("\"checkerboard-biomes\""),
            "flat-biome/checkerboard-biomes stay out of              ALL_PARSE_ONLY_KEYS while server-routed");
        // Declaration size alone could keep 22/27 while
        // duplicating one key, dropping another, or
        // breaking the union: count the quoted entries
        // actually listed, require uniqueness, and
        // require every parse-only key in the union.
        fn quoted_keys<'a>(src: &'a str) -> Vec<&'a str> {
            src.lines()
                .map(str::trim)
                .take_while(|line| *line != "];")
                .filter_map(|line| line.strip_prefix('"'))
                .filter_map(|line| line.split('"').next())
                .collect()
        }
        let census_keys = quoted_keys(census);
        let all_census_keys = quoted_keys(all_census);
        assert_eq!(
            census_keys.len(),
            22,
            "PARSE_ONLY_KEYS lists 22 keys: {census_keys:?}"
        );
        assert_eq!(
            all_census_keys.len(),
            27,
            "ALL_PARSE_ONLY_KEYS lists 27 keys: \
             {all_census_keys:?}"
        );
        for (label, keys) in [
            ("PARSE_ONLY_KEYS", &census_keys),
            ("ALL_PARSE_ONLY_KEYS", &all_census_keys),
        ] {
            let mut sorted = keys.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(
                sorted.len(),
                keys.len(),
                "{label} has no duplicate keys: {keys:?}"
            );
        }
        for key in &census_keys {
            assert!(
                all_census_keys.contains(key),
                "ALL_PARSE_ONLY_KEYS must contain \
                 PARSE_ONLY_KEYS key {key}"
            );
        }
        // Exact union, in order, fully literal: all 27
        // keys named here, not derived from census_keys.
        // Deriving the 22-key prefix from the census
        // itself would let PARSE_ONLY_KEYS swap, drop,
        // or reorder a key and still pass sizes +
        // no-duplicates + subset + exact-extras; this
        // fails on any swap, drop, addition, or reorder
        // in either list until updated in the same
        // change. First 22 = PARSE_ONLY_KEYS, last five
        // = the ALL-only extras.
        let expected_parse_only = [
            "online-mode",
            "hardcore",
            "server-authoritative-movement",
            "player-movement-score-threshold",
            "player-movement-action-direction-threshold",
            "player-movement-distance-threshold",
            "player-movement-duration-threshold-in-ms",
            "correct-player-movement",
            "server-authoritative-block-breaking",
            "disable-player-interaction",
            "emit-server-telemetry",
            "allow-outbound-script-debugging",
            "allow-inbound-script-debugging",
            "script-debugger-auto-attach",
            "texturepack-required",
            "block-network-ids-are-hashes",
            "do-entity-drops",
            "command-block-output",
            "send-command-feedback",
            "spawn-radius",
            "max-command-chain-length",
            "function-command-limit",
        ];
        assert_eq!(
            census_keys, expected_parse_only,
            "PARSE_ONLY_KEYS is exactly these 22 keys, \
             in order"
        );
        let expected_union = [
            "online-mode",
            "hardcore",
            "server-authoritative-movement",
            "player-movement-score-threshold",
            "player-movement-action-direction-threshold",
            "player-movement-distance-threshold",
            "player-movement-duration-threshold-in-ms",
            "correct-player-movement",
            "server-authoritative-block-breaking",
            "disable-player-interaction",
            "emit-server-telemetry",
            "allow-outbound-script-debugging",
            "allow-inbound-script-debugging",
            "script-debugger-auto-attach",
            "texturepack-required",
            "block-network-ids-are-hashes",
            "do-entity-drops",
            "command-block-output",
            "send-command-feedback",
            "spawn-radius",
            "max-command-chain-length",
            "function-command-limit",
            "content-log-file-enabled",
            "content-log-console-output-enabled",
            "content-log-level",
            "disable-persona",
            "disable-custom-skins",
        ];
        assert_eq!(
            all_census_keys, expected_union,
            "ALL_PARSE_ONLY_KEYS is exactly these 27 \
             keys (22 parse-only + five extras), in order"
        );
        // The five ALL-only extras are exactly the
        // zero-consumer census, in order: naming them
        // only in expected_union would let
        // BDS_UNCONSUMED_KEYS swap, drop, or reorder a
        // key while ALL_PARSE_ONLY_KEYS still matched
        // the literal 27, silently breaking the
        // documented 22 + 5 union. Pin the source list
        // itself, its declared size, and the
        // flat/checkerboard absence there too
        // (server-routed keys belong in neither census).
        assert!(
            CONFIG.contains(concat!(
                "pub const BDS_UNCONSUMED_",
                "KEYS: [&str; 5]")),
            "config zero-consumer census is 5");
        let unconsumed = body(
            CONFIG,
            concat!("pub const BDS_UNCONSUMED_", "KEYS"),
            concat!("pub const PARSE_ONLY_", "KEYS"),
        );
        assert!(
            !unconsumed.contains("\"flat-biome\"")
                && !unconsumed
                    .contains("\"checkerboard-biomes\""),
            "flat-biome/checkerboard-biomes stay out of \
             BDS_UNCONSUMED_KEYS while server-routed");
        let unconsumed_keys = quoted_keys(unconsumed);
        let expected_unconsumed = [
            "content-log-file-enabled",
            "content-log-console-output-enabled",
            "content-log-level",
            "disable-persona",
            "disable-custom-skins",
        ];
        assert_eq!(
            unconsumed_keys, expected_unconsumed,
            "BDS_UNCONSUMED_KEYS is exactly the five \
             ALL-only extras, in order"
        );
        assert_eq!(
            &all_census_keys[22..],
            unconsumed_keys.as_slice(),
            "ALL_PARSE_ONLY_KEYS tail is \
             BDS_UNCONSUMED_KEYS, in order"
        );
        // Duplicate-free across the whole census, not
        // just within PARSE_ONLY_KEYS /
        // ALL_PARSE_ONLY_KEYS above: the zero-consumer
        // list itself repeats no key, and no key sits
        // in both source lists (a cross-list repeat
        // would double-count in the 27-key union
        // warning even if each list looked clean
        // alone). The exact-literal pins above imply
        // this today; this names the defect directly
        // if those literals are ever loosened.
        let mut sorted_unconsumed = unconsumed_keys.clone();
        sorted_unconsumed.sort_unstable();
        sorted_unconsumed.dedup();
        assert_eq!(
            sorted_unconsumed.len(),
            unconsumed_keys.len(),
            "BDS_UNCONSUMED_KEYS has no duplicate \
             keys: {unconsumed_keys:?}"
        );
        for key in &unconsumed_keys {
            assert!(
                !census_keys.contains(key),
                "{key} is in both PARSE_ONLY_KEYS and \
                 BDS_UNCONSUMED_KEYS"
            );
        }
        // Compiled census, exact order: the pins above
        // read config.rs as text, so a cfg-selected or
        // otherwise divergent compiled definition could
        // drift from the quoted lists undetected. Pin
        // the actual consts to the same literal order,
        // plus the 22-prefix / 5-tail / chained-union
        // shape consumers iterate.
        assert_eq!(crate::config::PARSE_ONLY_KEYS.len(), 22);
        assert_eq!(crate::config::BDS_UNCONSUMED_KEYS.len(), 5);
        assert_eq!(crate::config::ALL_PARSE_ONLY_KEYS.len(), 27);
        assert_eq!(
            crate::config::PARSE_ONLY_KEYS.as_slice(),
            expected_parse_only.as_slice(),
            "compiled PARSE_ONLY_KEYS matches the \
             literal 22, in order"
        );
        assert_eq!(
            crate::config::BDS_UNCONSUMED_KEYS.as_slice(),
            expected_unconsumed.as_slice(),
            "compiled BDS_UNCONSUMED_KEYS matches the \
             literal five, in order"
        );
        assert_eq!(
            crate::config::ALL_PARSE_ONLY_KEYS.as_slice(),
            expected_union.as_slice(),
            "compiled ALL_PARSE_ONLY_KEYS matches the \
             literal 27, in order"
        );
        assert_eq!(
            &all_census_keys[..22],
            census_keys.as_slice(),
            "ALL_PARSE_ONLY_KEYS prefix is \
             PARSE_ONLY_KEYS, in order"
        );
        let chained_census: Vec<&str> = census_keys
            .iter()
            .chain(unconsumed_keys.iter())
            .copied()
            .collect();
        assert_eq!(
            all_census_keys, chained_census,
            "ALL_PARSE_ONLY_KEYS is PARSE_ONLY_KEYS \
             chained with BDS_UNCONSUMED_KEYS, in order"
        );
        // Explicit compiled exclusion, by key constant
        // and by literal: exact-literal equality above
        // implies it today, but naming the server-routed
        // keys here keeps the 22/27 census honest if
        // those literals are ever loosened -- neither
        // flat nor checkerboard may re-enter any census
        // list (parse-only, unconsumed, or the union)
        // while both route into chunk generation. The
        // loop covers every compiled config key list
        // they must stay out of, not just the census:
        // the BDS-compat lists (velors' own keys, not
        // BDS properties) and the gamerule lists
        // (world-creation options, not gamerules). The
        // only compiled lists they belong in are
        // PROPERTIES (documented keys) and
        // RESTART_PROPERTIES (world-creation, restart-
        // only); inclusion there is pinned after the
        // loop so exclusion is never "fixed" by
        // deleting those legitimate entries.
        assert_eq!(
            crate::config::FLAT_BIOME_KEY, "flat-biome");
        assert_eq!(
            crate::config::CHECKERBOARD_BIOMES_KEY,
            "checkerboard-biomes");
        assert_eq!(
            crate::config::ALL_PARSE_ONLY_KEYS.len()
                - crate::config::PARSE_ONLY_KEYS.len(),
            5,
            "27-key union is the 22 parse-only keys \
             plus exactly five extras");
        for (label, keys) in [
            (
                "PARSE_ONLY_KEYS",
                crate::config::PARSE_ONLY_KEYS.as_slice(),
            ),
            (
                "BDS_UNCONSUMED_KEYS",
                crate::config::BDS_UNCONSUMED_KEYS
                    .as_slice(),
            ),
            (
                "ALL_PARSE_ONLY_KEYS",
                crate::config::ALL_PARSE_ONLY_KEYS
                    .as_slice(),
            ),
            (
                "BDS_KEYS",
                crate::config::BDS_KEYS.as_slice(),
            ),
            (
                "BDS_RESTART_KEYS",
                crate::config::BDS_RESTART_KEYS.as_slice(),
            ),
            (
                "GAMERULE_PROPERTY_KEYS",
                crate::config::GAMERULE_PROPERTY_KEYS
                    .as_slice(),
            ),
            (
                "CONFIG_VETO_GAMERULE_KEYS",
                crate::config::CONFIG_VETO_GAMERULE_KEYS
                    .as_slice(),
            ),
        ] {
            for excluded in [
                crate::config::FLAT_BIOME_KEY,
                crate::config::CHECKERBOARD_BIOMES_KEY,
                "flat-biome",
                "checkerboard-biomes",
            ] {
                assert!(
                    !keys.contains(&excluded),
                    "{excluded} stays out of compiled \
                     {label} while server-routed");
            }
        }
        // Legitimate compiled inclusion, the complement
        // of the exclusion above: both keys stay
        // documented in PROPERTIES and restart-only in
        // RESTART_PROPERTIES (world-creation options),
        // by constant and by literal.
        for included in [
            crate::config::FLAT_BIOME_KEY,
            crate::config::CHECKERBOARD_BIOMES_KEY,
            "flat-biome",
            "checkerboard-biomes",
        ] {
            assert!(
                crate::config::RESTART_PROPERTIES
                    .contains(&included),
                "{included} stays in compiled \
                 RESTART_PROPERTIES (world-creation)");
            assert!(
                crate::config::PROPERTIES
                    .iter()
                    .any(|(_, key, _)| *key == included),
                "{included} stays in compiled \
                 PROPERTIES (documented key)");
        }
        // Exact flag pins, matching the definitions:
        // overworld arm live, offsets untranscribed,
        // End erosion unproven.
        assert_eq!(
            BedrockBiomeSource::OVERWORLD_ARM_IS_LIVE, true,
            "overworld arm is live");
        assert_eq!(
            BedrockBiomeSource::overworld_arm_is_live(), true,
            "overworld arm query is live");
        assert_eq!(
            VANILLA_OFFSETS_TRANSCRIBED, false,
            "vanilla offsets are not transcribed");
        assert_eq!(
            VANILLA_END_EROSION_IDENTITY_PROVEN, false,
            "End erosion identity is not proven");
        // Server seam: snapshot + per-chunk install for
        // flat, snapshot rebuild + worldgen seam for
        // checkerboard, dimension fallback threaded.
        for needle in [
            concat!("config.flat_biome_", "id()"),
            concat!("gen.set_flat_biome_", "id(flat_biome_id)"),
            concat!(
                "generate_dimension_chunk_options_",
                "with_flat_biome"),
            concat!("checkerboard_source_", "snapshot"),
            concat!(
                "with_cached_gen_checkerboard_",
                "source"),
            concat!("config.checkerboard_", "source()"),
        ] {
            assert!(
                SERVER.contains(needle),
                "server.rs must route {needle}");
        }
        // Worldgen consumes the installed values: flat
        // branch passes the installed id (legacy plains
        // wrapper deleted), installed source (checkerboard
        // and JSON arms) sampled at the quart origin.
        assert!(
            WORLDGEN.contains(concat!(
                "self.flat_biome_id.", "clone()")),
            "Gen::generate flat branch must pass the              installed flat biome");
        assert!(
            !WORLDGEN.contains(concat!(
                "pub fn generate_flat_or_", "void(")),
            "legacy plains wrapper stays deleted");
        assert!(
            WORLDGEN.contains(concat!(
                "installed_biome_at_quart_", "origin"))
                && WORLDGEN.contains(concat!(
                    "source.sample_", "quart(")),
            "installed checkerboard must be sampled in              worldgen selection");
    }

    #[test]
    fn checkerboard_caller_surface_error_contract() {
        // Construction refuses unknown ids, naming the FIRST
        // unknown in list order, through both entry points —
        // a config surface can report the offending entry
        // verbatim instead of guessing which id was bad.
        for (ids, named) in [
            (vec![9999, -1], 9999),
            (vec![BIOME_PLAINS, -1, 9999], -1),
        ] {
            assert!(matches!(
                BedrockBiomeSource::checkerboard(ids.clone(), 0),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got)) if got == named
            ), "ids {ids:?}");
            assert!(matches!(
                crate::biome_params::checkerboard_biome_at_quart(ids.clone(), 0, [0, 0, 0]),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got)) if got == named
            ), "wrapper ids {ids:?}");
        }
        // Empty list: construction itself refuses
        // EmptyBiomes (Horizon would defer it to every
        // sample), at any in-range scale and through the
        // wrapper —
        // never a default biome, and no source whose
        // possible-lists are empty yet sampleable-looking.
        for scale in [0, 2, 62] {
            assert!(matches!(
                BedrockBiomeSource::checkerboard(vec![], scale),
                Err(BiomeSourceLaneError::Checkerboard(
                    CheckerboardError::EmptyBiomes
                ))
            ), "scale {scale}");
        }
        assert!(matches!(
            crate::biome_params::checkerboard_biome_at_quart(vec![], 0, [0, 0, 0]),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        // Scale outside the codec range 0..=62: refused at
        // entry naming the scale, through both entry
        // points — Horizon's runtime would mask the shift
        // modulo 32 and silently sample instead. The
        // boundaries 0 and 62 are accepted.
        for scale in [-1, 63, i32::MAX, i32::MIN] {
            assert!(matches!(
                BedrockBiomeSource::checkerboard(
                    vec![BIOME_PLAINS, BIOME_DESERT],
                    scale
                ),
                Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                    if got == scale
            ), "scale {scale}");
            assert!(matches!(
                crate::biome_params::checkerboard_biome_at_quart(
                    vec![BIOME_PLAINS, BIOME_DESERT],
                    scale,
                    [0, 0, 0]
                ),
                Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                    if got == scale
            ), "wrapper scale {scale}");
        }
        for scale in [0, 62] {
            assert!(
                BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS], scale)
                    .is_ok(),
                "scale {scale}"
            );
        }
        // Scale is validated first at entry: it outranks
        // both the empty-list and unknown-id refusals, so a
        // config carrying two errors reports the scale.
        assert!(matches!(
            BedrockBiomeSource::checkerboard(vec![], -1),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(-1))
        ));
        assert!(matches!(
            BedrockBiomeSource::checkerboard(vec![9999], 63),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
        // Single-entry board is a valid degenerate selection:
        // that id at every quart, extremes included.
        let mut single =
            BedrockBiomeSource::checkerboard(vec![BIOME_DESERT], 5).unwrap();
        assert_eq!(single.possible_bedrock_ids(), vec![BIOME_DESERT]);
        for quart in [[0, 0, 0], [i32::MAX, 0, i32::MIN], [i32::MIN, 0, i32::MAX]] {
            assert_eq!(
                single
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                BIOME_DESERT,
                "quart {quart:?}"
            );
        }
    }

    #[test]
    fn end_thresholds_and_bedrock_collapse() {
        // Far outside the central circle (chunk x = 75 > 64).
        let far = [300, 16, 0];
        assert_eq!(end_at(0.3, far), EndBiome::Highlands);
        assert_eq!(end_at(0.25, far), EndBiome::Midlands); // not > 0.25
        assert_eq!(end_at(-0.0625, far), EndBiome::Midlands); // >= bound
        assert_eq!(end_at(-0.1, far), EndBiome::Barrens);
        assert_eq!(end_at(-0.21875, far), EndBiome::Barrens); // not < bound
        assert_eq!(end_at(-0.3, far), EndBiome::Islands);
        // Centre bypasses erosion entirely, even a value that
        // would be islands outside.
        assert_eq!(end_at(-1.0, [0, 16, 0]), EndBiome::Center);
        // Five Java names, one Bedrock id: no invented ids.
        let names: Vec<&str> = EndBiome::ALL.iter().map(|b| b.java_name()).collect();
        assert_eq!(names.len(), 5);
        assert!(EndBiome::ALL.iter().all(|b| b.bedrock_id() == 9));
        let mut end = BedrockBiomeSource::end();
        assert_eq!(end.possible_bedrock_ids(), vec![9]);
        assert_eq!(end.possible_java_names().len(), 5);
        // Missing erosion outside the centre is an error, inside
        // it is not needed.
        assert!(matches!(
            end.end_biome_quart(far, &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingErosion)
        ));
        assert_eq!(
            end.end_biome_quart([0, 16, 0], &mut SampleInputs::none())
                .unwrap(),
            EndBiome::Center
        );
        // Display is the variant-prefixed descriptive wiring
        // refusal (see `wiring_refusals_display_the_fix` and
        // `display_names_every_variant_and_its_cause`, which
        // pin the `MissingErosion: ` prefix for every lane
        // variant), not the bare Debug variant name this
        // assert originally pinned.
        assert_eq!(
            end.sample_quart([300, 16, 0], &mut SampleInputs::none())
                .unwrap_err()
                .to_string(),
            "MissingErosion: End sample outside the central \
             circle needs an erosion sampler; none was \
             supplied and no erosion value was fabricated"
        );
    }

    #[test]
    fn end_biome_id_is_pinned_across_every_table_and_entry() {
        // Literal wire pin: every other End test compares
        // against `BIOME_THE_END` or a sampled 9, so a drift
        // in the constant itself (with `bedrock_id()` still
        // returning it) would move the whole lane together.
        // Bedrock 1.21.50 `the_end` is id 9, distinct from
        // the nether ids it sits beside in the tables.
        assert_eq!(BIOME_THE_END, 9);
        assert_ne!(BIOME_THE_END, BIOME_HELL);
        assert_ne!(BIOME_THE_END, BIOME_SOULSAND_VALLEY);

        // Exact five Java names in `ALL` order, each pinned
        // to the same literal id — no invented Bedrock ids
        // for the four Java-only variants, in any order.
        let expected = [
            (EndBiome::Center, "minecraft:the_end"),
            (EndBiome::Highlands, "minecraft:end_highlands"),
            (EndBiome::Midlands, "minecraft:end_midlands"),
            (EndBiome::Islands, "minecraft:small_end_islands"),
            (EndBiome::Barrens, "minecraft:end_barrens"),
        ];
        assert_eq!(EndBiome::ALL.len(), expected.len());
        for (biome, (expected_biome, expected_name)) in
            EndBiome::ALL.into_iter().zip(expected)
        {
            assert_eq!(biome, expected_biome);
            assert_eq!(biome.java_name(), expected_name);
            assert_eq!(biome.bedrock_id(), 9, "{expected_name}");
            assert_eq!(biome.bedrock_id(), BIOME_THE_END);
            // Resolved-definition entry collapses all five.
            assert_eq!(
                bedrock_id_for_resolved_name(expected_name).unwrap(),
                9,
                "{expected_name}"
            );
        }

        // Direct name entry is stricter: only the real
        // Bedrock name resolves; the Java-only four stay
        // unknown there, never silently collapsed to 9.
        assert_eq!(bedrock_id_for_name("minecraft:the_end").unwrap(), 9);
        for name in [
            "minecraft:end_highlands",
            "minecraft:end_midlands",
            "minecraft:small_end_islands",
            "minecraft:end_barrens",
        ] {
            assert!(
                matches!(
                    bedrock_id_for_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got.as_str() == name
                ),
                "{name}"
            );
        }

        // Table identity: the full Bedrock table carries
        // exactly one id-9 row, named `the_end`, and no row
        // for any Java-only End name; the overworld table
        // carries neither id 9 nor `the_end` at all.
        let full_end_rows: Vec<_> = BIOME_NAMES
            .iter()
            .filter(|(id, _)| *id == 9)
            .collect();
        assert_eq!(full_end_rows.len(), 1);
        assert_eq!(full_end_rows[0].1, "the_end");
        for bare in [
            "end_highlands",
            "end_midlands",
            "small_end_islands",
            "end_barrens",
        ] {
            assert!(
                BIOME_NAMES.iter().all(|(_, name)| *name != bare),
                "{bare}"
            );
        }
        assert!(BEDROCK_BIOME_NAMES
            .iter()
            .all(|(id, name)| *id != 9 && *name != "the_end"));

        // Reverse and raw-id entries agree on the same id.
        assert_eq!(
            java_name_for_id(9).as_deref(),
            Some("minecraft:the_end")
        );
        assert_eq!(validate_bedrock_id(9).unwrap(), BIOME_THE_END);
        let fixed = BedrockBiomeSource::fixed(9).unwrap();
        assert_eq!(fixed.possible_bedrock_ids(), vec![9]);
        assert_eq!(
            fixed.possible_java_names(),
            vec!["minecraft:the_end".to_owned()]
        );
    }

    #[test]
    fn end_thresholds_flip_one_ulp_past_each_bound() {
        // The exact-bound pins above cannot distinguish the
        // strict/non-strict comparisons from a comparison
        // against a slightly shifted constant (e.g. >= 0.2501
        // would still answer Midlands at exactly 0.25). One
        // representable f32 step (1 ULP, via sign-magnitude
        // bit steps) past each bound must flip the variant,
        // and one step back inside must not. Far quart is
        // outside the centre circle, so erosion decides.
        let far = [300, 16, 0];
        let up = |v: f32| f32::from_bits(v.to_bits() + 1);
        let down = |v: f32| f32::from_bits(v.to_bits() - 1);
        // Highlands iff erosion > 0.25.
        assert_eq!(end_at(up(0.25), far), EndBiome::Highlands);
        assert_eq!(end_at(down(0.25), far), EndBiome::Midlands);
        // Midlands iff erosion >= -0.0625 (for negative v,
        // bits+1 is one step more negative, bits-1 toward 0).
        assert_eq!(end_at(up(-0.0625), far), EndBiome::Barrens);
        assert_eq!(end_at(down(-0.0625), far), EndBiome::Midlands);
        // Barrens iff erosion >= -0.21875, else Islands.
        assert_eq!(end_at(up(-0.21875), far), EndBiome::Islands);
        assert_eq!(end_at(down(-0.21875), far), EndBiome::Barrens);
    }

    #[test]
    fn sample_report_distinguishes_all_five_end_variants_at_id_9() {
        // The discard this pins: sample_quart/possible ids
        // answer 9/[9] for every variant, so centre-only or
        // id-only reporting cannot tell them apart. The
        // additive report must carry each variant while the
        // Bedrock id stays 9 and sample_quart is unchanged.
        let far = [300, 16, 0];
        let cases = [
            (-1.0, [0, 16, 0], EndBiome::Center),
            (0.3, far, EndBiome::Highlands),
            (0.0, far, EndBiome::Midlands),
            (-0.3, far, EndBiome::Islands),
            (-0.1, far, EndBiome::Barrens),
        ];
        let mut seen = Vec::new();
        for (erosion, quart, expected) in cases {
            let sampler = horizon_core::density::ConstantSampler(erosion);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            let report = BedrockBiomeSource::end()
                .sample_quart_report(quart, &mut inputs)
                .unwrap();
            assert_eq!(report.bedrock_id, 9, "{expected:?}");
            assert_eq!(report.end_variant, Some(expected));
            seen.push(expected);
            // Legacy result unchanged for the same sample.
            let sampler = horizon_core::density::ConstantSampler(erosion);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            assert_eq!(
                BedrockBiomeSource::end()
                    .sample_quart(quart, &mut inputs)
                    .unwrap(),
                report.bedrock_id
            );
        }
        assert_eq!(seen, EndBiome::ALL.to_vec());
        // Possible-variant report: five typed variants where
        // the id report can only say [9].
        let end = BedrockBiomeSource::end();
        assert_eq!(end.possible_end_variants(), EndBiome::ALL.to_vec());
        assert_eq!(end.possible_bedrock_ids(), vec![9]);
        // Non-End: no variant is fabricated.
        let mut fixed = BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap();
        let report = fixed
            .sample_quart_report([0, 16, 0], &mut SampleInputs::none())
            .unwrap();
        assert_eq!(report.bedrock_id, BIOME_PLAINS);
        assert_eq!(report.end_variant, None);
        assert!(fixed.possible_end_variants().is_empty());
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn overworld_arm_matches_biome_searcher_and_cave_filter() {
        // Same fresh-searcher answer as calling BiomeSearcher
        // directly: the wrapper adds no second point list.
        let climate5 = [0.1, 0.0, 0.3, 0.2, 0.0];
        let mut source = BedrockBiomeSource::overworld();
        let via_wrapper = source.sample_climate(climate5, 0.0);
        let direct = BiomeSearcher::overworld()
            .find_climate(climate_target(climate5, 0.0));
        assert_eq!(via_wrapper, direct);
        // Cave filter: result is None or a cave biome, never a
        // surface biome leaking through. Pin it as an exact
        // filter of the unfiltered winner (fresh sources, so
        // previous-winner tie state cannot differ), not merely
        // `if let Some`: an always-`None` or always-`Some`
        // regression must fail here.
        let winner = BedrockBiomeSource::overworld().sample_climate(climate5, 1.1);
        let mut cave = BedrockBiomeSource::overworld();
        assert_eq!(
            cave.sample_cave_climate(climate5, 1.1),
            is_cave_biome(winner).then_some(winner)
        );
        // And the filter is not vacuous: somewhere on a coarse
        // temperature/humidity/erosion grid at cave depth a
        // cave biome actually wins, and every winner the
        // filter passes is a cave biome.
        let mut cave = BedrockBiomeSource::overworld();
        let mut cave_wins = 0;
        // Known cave-winning climates at cave depth (lush /
        // dripstone primes), so the non-vacuity assert below
        // does not depend on the coarse grid hitting a span.
        for prime in [[0.0, 0.85, 0.1, 0.2, -0.1], [0.0, 0.0, 0.9, 0.2, -0.1]] {
            let biome = cave
                .sample_cave_climate(prime, 0.55)
                .expect("cave prime must pass the cave filter");
            assert!(is_cave_biome(biome), "prime {prime:?}");
            cave_wins += 1;
        }
        for temperature in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            for humidity in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                for erosion in [-1.0, -0.5, 0.0] {
                    let grid_climate = [temperature, humidity, 0.0, erosion, 0.0];
                    if let Some(biome) = cave.sample_cave_climate(grid_climate, 1.1) {
                        assert!(is_cave_biome(biome), "climate {grid_climate:?}");
                        cave_wins += 1;
                    }
                }
            }
        }
        assert!(cave_wins > 0, "cave filter never passed a winner");
        // Missing climate is an error, not a default biome.
        let mut source = BedrockBiomeSource::overworld();
        assert!(matches!(
            source.sample_quart([0, 0, 0], &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        // Offsets stay honestly untranscribed.
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn centre_gate_and_seeded_erosion_sampler() {
        // Pin the duplicated centre gate against Horizon: with
        // no erosion supplied, every chunk inside the circle
        // must answer Center (a stale gate would sample the
        // constant 0.0 and answer Midlands), and chunks just
        // outside must error MissingErosion, never fabricate.
        let mut end = BedrockBiomeSource::end();
        for (cx, cz) in [(0, 0), (64, 0), (-64, 0), (0, 64), (45, 45), (-45, -45)] {
            // quart cell of chunk (cx, cz): block = chunk*16, quart = block/4.
            let quart = [cx * 4, 16, cz * 4];
            assert_eq!(
                end.end_biome_quart(quart, &mut SampleInputs::none()).unwrap(),
                EndBiome::Center,
                "chunk {cx},{cz}"
            );
        }
        for (cx, cz) in [(65, 0), (0, -65), (46, 46)] {
            let quart = [cx * 4, 16, cz * 4];
            assert!(matches!(
                end.end_biome_quart(quart, &mut SampleInputs::none()),
                Err(BiomeSourceLaneError::MissingErosion)
            ), "chunk {cx},{cz}");
        }
        // Seeded Horizon end-island sampler answers outside the
        // circle (no MissingErosion) and is deterministic.
        let sampler = end_erosion_sampler(42);
        let mut context = SamplerContext::default();
        let far = [300, 16, 0];
        let mut inputs = SampleInputs {
            erosion: Some((&sampler, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let first = end.end_biome_quart(far, &mut inputs).unwrap();
        let sampler2 = end_erosion_sampler(42);
        let mut context2 = SamplerContext::default();
        let mut inputs2 = SampleInputs {
            erosion: Some((&sampler2, &mut context2)),
            climate5: None,
            depth: 0.0,
        };
        assert_eq!(end.end_biome_quart(far, &mut inputs2).unwrap(), first);
        assert_ne!(first, EndBiome::Center);
    }

    #[test]
    fn centre_gate_uses_floor_chunk_at_quart_boundaries() {
        // The centre test above samples only each boundary
        // chunk's first quart (chunk * 4). The gate converts
        // quart -> block -> chunk with arithmetic shifts, i.e.
        // chunk = floor(quart / 4): a boundary chunk's LAST
        // quart is still centre on the positive side (259 is
        // chunk 64), while one quart past the negative edge
        // already floors into the next chunk (-257 is chunk
        // -65, not -64 as truncation toward zero would give).
        // With no erosion supplied, inside must answer Center
        // (proving this gate still agrees with Horizon's own,
        // which would sample the never-sampler otherwise) and
        // outside must refuse MissingErosion, never fabricate.
        let mut end = BedrockBiomeSource::end();
        for quart in [
            [259, 16, 0],
            [0, 16, 259],
            [-256, 16, 0],
            [0, 16, -256],
            // Last quart of diagonal chunk (45, 45), and first
            // quart of (-45, -45): both 45^2 + 45^2 <= 4096.
            [183, 16, 183],
            [-180, 16, -180],
        ] {
            assert_eq!(
                end.end_biome_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                EndBiome::Center,
                "quart {quart:?}"
            );
        }
        for quart in [
            [260, 16, 0],
            [-257, 16, 0],
            [0, 16, 260],
            [0, 16, -257],
            // Chunk (46, 46) and, by flooring, (-46, -46):
            // 46^2 + 46^2 > 4096 either way.
            [184, 16, 184],
            [-181, 16, -181],
        ] {
            assert!(
                matches!(
                    end.end_biome_quart(quart, &mut SampleInputs::none()),
                    Err(BiomeSourceLaneError::MissingErosion)
                ),
                "quart {quart:?}"
            );
        }
    }

    #[test]
    fn centre_gate_exact_circle_mixed_axes_and_y_ignored() {
        // Regression: the centre pins above use axis chunks
        // and equal diagonals, so a gate approximating the
        // circle (e.g. |cx| + |cz| <= 90, or each axis
        // checked independently against a looser bound) would
        // pass them while misclassifying mixed-axis chunks:
        // (64, 1) is one step off the axis endpoint and must
        // be outside (64^2 + 1 > 4096), while (63, 11) and
        // (60, 22) sit just inside (4090 and 4084) and their
        // one-step neighbours (63, 12) / (60, 23) just
        // outside. Quart Y must not enter the gate at all:
        // extreme Y neither pushes a centre quart out nor
        // pulls an outer quart in. No erosion supplied, so
        // inside answers Center and outside refuses
        // MissingErosion rather than fabricating.
        let mut end = BedrockBiomeSource::end();
        for quart in [
            // Last quart of inside chunk (63, 11).
            [255, 16, 47],
            [252, i32::MAX, 44],
            // First quart of inside chunk (60, 22), and its
            // negative mirror.
            [240, i32::MIN, 88],
            [-240, 16, -88],
        ] {
            assert_eq!(
                end.end_biome_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                EndBiome::Center,
                "quart {quart:?}"
            );
        }
        for quart in [
            // Chunk (64, 1) in every sign combination, at
            // extreme Y as well as ordinary Y.
            [256, 16, 4],
            [256, i32::MIN, 4],
            [4, 16, 256],
            [-256, 16, 4],
            [256, 16, -4],
            // One step past the just-inside mixed chunks.
            [252, 16, 48],
            [240, 16, 92],
        ] {
            assert!(
                matches!(
                    end.end_biome_quart(quart, &mut SampleInputs::none()),
                    Err(BiomeSourceLaneError::MissingErosion)
                ),
                "quart {quart:?}"
            );
        }
    }

    #[test]
    fn erosion_identity_contract_forms() {
        // Value contract: end_outer_islands reached through
        // cache wrappers and holder references only. A cache
        // or reference around anything else, final density
        // and the overworld erosion field all fail — they are
        // different fields, not spellings.
        let direct = EndErosionForm::Direct(END_EROSION_FUNCTION);
        assert!(direct.satisfies_value_contract());
        // Spellings Horizon's decoder normalises to the same
        // function satisfy; another namespace does not.
        for name in ["end_outer_islands", ":end_outer_islands"] {
            assert!(
                EndErosionForm::Direct(name).satisfies_value_contract(),
                "{name}"
            );
        }
        assert!(
            !EndErosionForm::Direct("velors:end_outer_islands")
                .satisfies_value_contract()
        );
        let cached = EndErosionForm::CacheWrapped(&direct);
        assert!(cached.satisfies_value_contract());
        // Nested cache, and cache/reference interleaved in
        // either order, stay value-preserving.
        assert!(EndErosionForm::CacheWrapped(&cached).satisfies_value_contract());
        let holder = EndErosionForm::Reference {
            holder: "minecraft:end/erosion",
            resolved: &cached,
        };
        assert!(holder.satisfies_value_contract());
        assert!(EndErosionForm::CacheWrapped(&holder).satisfies_value_contract());
        // The holder name proves nothing: the same plausible
        // name resolving to final density fails, as does a
        // reference to a direct non-end-island function.
        let impostor = EndErosionForm::Other("minecraft:end/final_density");
        assert!(!EndErosionForm::Reference {
            holder: "minecraft:end/erosion",
            resolved: &impostor,
        }
        .satisfies_value_contract());
        let noise = EndErosionForm::Direct("minecraft:end/base_3d_noise");
        for form in [
            EndErosionForm::CacheWrapped(&noise),
            EndErosionForm::Reference {
                holder: "minecraft:end/erosion",
                resolved: &noise,
            },
            EndErosionForm::Direct("velors:density/erosion"),
            EndErosionForm::Other("velors:end/final_density"),
            // Even the right name under an Other wrapper
            // (interpolated/clamped/...) is not this field.
            EndErosionForm::Other(END_EROSION_FUNCTION),
        ] {
            assert!(!form.satisfies_value_contract(), "{form:?}");
        }
        // Vanilla identity stays unproven for every form until
        // a pinned noise_settings/end lands in-repo; flipping
        // the const must be a deliberate, evidenced change
        // that also updates this test.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(
            !EndErosionForm::Direct(END_EROSION_FUNCTION).vanilla_identity_proven()
        );
        assert_eq!(END_EROSION_ROUTER_FIELD, "erosion");
        assert_eq!(END_EROSION_CACHE_WRAPPER, "minecraft:cache");
    }

    #[test]
    fn erosion_identity_near_misses_and_honest_flags() {
        // Near-miss spellings are different functions, not
        // normalisation variants: only the three spellings in
        // `is_end_erosion_function` satisfy the value contract.
        // In particular the cache wrapper named directly is
        // not the erosion field — `CacheWrapped` is the only
        // way a cache may appear in a satisfying form.
        for name in [
            "MINECRAFT:end_outer_islands",
            "minecraft:End_Outer_Islands",
            " minecraft:end_outer_islands",
            "minecraft:end_outer_islands ",
            "minecraft:end_outer_islands/",
            "minecraft:/end_outer_islands",
            "minecraft::end_outer_islands",
            "minecraft:end-outer-islands",
            "minecraft:end_outer_island",
            "minecraft:end_outer_islands2",
            END_EROSION_CACHE_WRAPPER,
            "cache",
            ":cache",
            "",
        ] {
            let form = EndErosionForm::Direct(name);
            assert!(!form.satisfies_value_contract(), "{name:?}");
            assert!(!form.vanilla_identity_proven(), "{name:?}");
        }
        // The holder name is provenance only, in both
        // directions: an empty or foreign holder resolving to
        // the field satisfies the value contract, while a
        // plausible holder resolving elsewhere (pinned above)
        // does not. Neither direction proves vanilla identity.
        let direct = EndErosionForm::Direct(END_EROSION_FUNCTION);
        let cached = EndErosionForm::CacheWrapped(&direct);
        let foreign_holder = EndErosionForm::Reference {
            holder: "velors:unrelated",
            resolved: &direct,
        };
        let empty_holder = EndErosionForm::Reference {
            holder: "",
            resolved: &cached,
        };
        let cached_holder = EndErosionForm::CacheWrapped(&foreign_holder);
        for form in [
            direct,
            cached,
            foreign_holder,
            empty_holder,
            cached_holder,
        ] {
            assert!(form.satisfies_value_contract(), "{form:?}");
            // Honest flag: value identity with Horizon's field
            // is not vanilla-slot identity. Every satisfying
            // form stays unproven until a pinned vanilla
            // `noise_settings/end` document lands in-repo;
            // flipping the flag must update this test with
            // that evidence, not merely flip the constant.
            assert!(!form.vanilla_identity_proven(), "{form:?}");
        }
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert_eq!(END_EROSION_ROUTER_FIELD, "erosion");
        assert_eq!(END_EROSION_FUNCTION, "minecraft:end_outer_islands");
        assert_eq!(END_EROSION_CACHE_WRAPPER, "minecraft:cache");
        // Exact field range, with every outer-biome threshold
        // strictly inside it (see `end_biome_for_erosion`): a
        // range edit that stranded a biome would fail here.
        assert_eq!(
            END_EROSION_VALUE_RANGE.0.to_bits(),
            (-0.84375_f32).to_bits()
        );
        assert_eq!(END_EROSION_VALUE_RANGE.1.to_bits(), 0.5625_f32.to_bits());
        for threshold in [-0.21875_f32, -0.0625, 0.25] {
            assert!(
                END_EROSION_VALUE_RANGE.0 < threshold
                    && threshold < END_EROSION_VALUE_RANGE.1,
                "threshold {threshold}"
            );
        }
    }

    #[test]
    fn erosion_direct_graph_and_cache_forms_are_bitwise_identical() {
        // Every spelling of the contract's satisfying forms
        // must return identical bits at the positions Horizon
        // actually samples (chunk centres, input Y): direct
        // construction, graph-compiled end_outer_islands,
        // cache(end_outer_islands), nested cache, a holder
        // reference (the router shape, bare type names), and
        // cache around that reference. Both legacy modes: the
        // end-island seed path must not depend on the noise
        // algorithm (Horizon pins this too), and get_sampler's
        // Y-slice optimisation is in the graph path, so its
        // value-preservation is proven here, not assumed.
        let densities = BTreeMap::from([
            (
                "velors:end/erosion".to_string(),
                format!("{{\"type\":\"{END_EROSION_FUNCTION}\"}}"),
            ),
            (
                "velors:end/erosion_cached".to_string(),
                format!(
                    "{{\"type\":\"{END_EROSION_CACHE_WRAPPER}\",\
                     \"input\":{{\"type\":\"{END_EROSION_FUNCTION}\"}}}}"
                ),
            ),
            (
                "velors:end/erosion_nested_cache".to_string(),
                format!(
                    "{{\"type\":\"{END_EROSION_CACHE_WRAPPER}\",\"input\":\
                     {{\"type\":\"{END_EROSION_CACHE_WRAPPER}\",\
                     \"input\":{{\"type\":\"{END_EROSION_FUNCTION}\"}}}}}}"
                ),
            ),
            // Bare type names: the decoder must normalise
            // both to the minecraft: namespace.
            (
                "minecraft:end/erosion".to_string(),
                "{\"type\":\"cache\",\"input\":\
                 {\"type\":\"end_outer_islands\"}}"
                    .to_string(),
            ),
            (
                "velors:end/erosion_ref_cached".to_string(),
                format!(
                    "{{\"type\":\"{END_EROSION_CACHE_WRAPPER}\",\
                     \"input\":\"minecraft:end/erosion\"}}"
                ),
            ),
        ]);
        for seed in [42_i64, -7, 0] {
            let direct = end_erosion_sampler(seed);
            let manual_cache = horizon_core::density::CachingDensitySampler::new(
                0,
                Arc::new(end_erosion_sampler(seed)),
            )
            .unwrap();
            let mut registry =
                horizon_world::worldgen::density::DensityRegistry::from_json(
                    &BTreeMap::new(),
                    &densities,
                )
                .unwrap();
            // Router-shaped roots: string references to the
            // holder, namespaced and bare (both normalise to
            // the same registered holder).
            let reference_roots = registry
                .decode_functions(&["\"minecraft:end/erosion\"", "\"end/erosion\""])
                .unwrap();
            assert_eq!(
                reference_roots[0],
                registry.reference("minecraft:end/erosion").unwrap()
            );
            assert_eq!(reference_roots[0], reference_roots[1]);
            let mut root_ids: Vec<_> = [
                "velors:end/erosion",
                "velors:end/erosion_cached",
                "velors:end/erosion_nested_cache",
                "minecraft:end/erosion",
                "velors:end/erosion_ref_cached",
            ]
            .iter()
            .map(|name| registry.value(name).unwrap())
            .collect();
            root_ids.extend(reference_roots);
            let graph = registry.into_graph();
            let mut graph_samplers = Vec::new();
            for legacy in [true, false] {
                let mut compiler =
                    horizon_core::density::graph::DensityCompiler::new_seeded(
                        graph.clone(),
                        seed,
                        legacy,
                    );
                for id in &root_ids {
                    graph_samplers.push(compiler.get_sampler(*id).unwrap());
                }
            }
            for (cx, cz) in [(75, 0), (-100, 40), (46, 46), (200, -137)] {
                // Y-independence is part of the identity: the
                // same chunk centre at any input Y is one
                // value (domain axes X|Z in Horizon's graph).
                let mut column_value: Option<f32> = None;
                for quart_y in [-16, 0, 16, 63] {
                    let position =
                        end_erosion_sample_position([cx * 4, quart_y, cz * 4]);
                    let expected = direct
                        .sample_value(&mut SamplerContext::default(), position)
                        .unwrap();
                    assert!(
                        (END_EROSION_VALUE_RANGE.0..=END_EROSION_VALUE_RANGE.1)
                            .contains(&expected),
                        "seed {seed} position {position:?} value {expected}"
                    );
                    match column_value {
                        None => column_value = Some(expected),
                        Some(first) => assert_eq!(expected.to_bits(), first.to_bits()),
                    }
                    for sampler in &graph_samplers {
                        let value = sampler
                            .sample_value(&mut SamplerContext::default(), position)
                            .unwrap();
                        assert_eq!(
                            value.to_bits(),
                            expected.to_bits(),
                            "seed {seed} position {position:?}"
                        );
                        // Memoised context (fresh per sampler:
                        // cache ids are per-compiler, so sharing
                        // one context across compilers would
                        // alias cells), sampled twice so the
                        // second read is the memo hit through
                        // however many cache/reference layers.
                        let mut cached_context = SamplerContext::cached();
                        for _ in 0..2 {
                            let value = sampler
                                .sample_value(&mut cached_context, position)
                                .unwrap();
                            assert_eq!(
                                value.to_bits(),
                                expected.to_bits(),
                                "seed {seed} position {position:?}"
                            );
                        }
                    }
                    // Manual cache: memoised context (sample
                    // twice, second is the memo hit) and plain
                    // context (cache bypass) both preserve bits.
                    let mut cached_context = SamplerContext::cached();
                    for _ in 0..2 {
                        let value = manual_cache
                            .sample_value(&mut cached_context, position)
                            .unwrap();
                        assert_eq!(value.to_bits(), expected.to_bits());
                    }
                    let value = manual_cache
                        .sample_value(&mut SamplerContext::default(), position)
                        .unwrap();
                    assert_eq!(value.to_bits(), expected.to_bits());
                }
            }
        }
        // Seed actually keys the field: neighbouring seeds
        // disagree somewhere on an outer chunk row (a constant
        // or seedless field would fail the contract silently).
        let (a, b) = (end_erosion_sampler(42), end_erosion_sampler(43));
        let differs = (65..165).any(|cx| {
            let position = end_erosion_sample_position([cx * 4, 16, 0]);
            a.sample_value(&mut SamplerContext::default(), position)
                .unwrap()
                .to_bits()
                != b.sample_value(&mut SamplerContext::default(), position)
                    .unwrap()
                    .to_bits()
        });
        assert!(differs);
    }

    #[derive(Debug, Default)]
    struct RecordingSampler {
        positions: std::sync::Mutex<Vec<[i32; 3]>>,
    }
    impl DensitySampler for RecordingSampler {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            position: [i32; 3],
        ) -> Result<f32, SampleError> {
            self.positions.lock().unwrap().push(position);
            Ok(0.3)
        }
    }

    #[test]
    fn erosion_sample_position_and_chunk_invariance() {
        // Horizon samples erosion exactly once per outer
        // quart, at end_erosion_sample_position(quart) — the
        // mirror cannot drift from the real call.
        let recording = RecordingSampler::default();
        let mut end = BedrockBiomeSource::end();
        for quart in [[300, 16, 0], [301, -3, 2], [-404, 63, 161], [184, 0, 184]] {
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&recording, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            assert_eq!(
                end.end_biome_quart(quart, &mut inputs).unwrap(),
                EndBiome::Highlands
            );
            assert_eq!(
                recording.positions.lock().unwrap().last(),
                Some(&end_erosion_sample_position(quart)),
                "quart {quart:?}"
            );
        }
        // Centre: Horizon never samples, even when a sampler
        // is supplied.
        let before = recording.positions.lock().unwrap().len();
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&recording, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert_eq!(
            end.end_biome_quart([0, 16, 0], &mut inputs).unwrap(),
            EndBiome::Center
        );
        assert_eq!(recording.positions.lock().unwrap().len(), before);
        // One value per chunk: every quart cell of an outer
        // chunk answers the biome of the chunk-centre sample,
        // which is what makes the integrator's per-chunk hoist
        // sound.
        let sampler = end_erosion_sampler(42);
        let centre_value = sampler
            .sample_value(
                &mut SamplerContext::default(),
                end_erosion_sample_position([300, 16, 0]),
            )
            .unwrap();
        let expected = end_biome_for_erosion(centre_value);
        for qx in 300..304 {
            for qz in 0..4 {
                let mut context = SamplerContext::default();
                let mut inputs = SampleInputs {
                    erosion: Some((&sampler, &mut context)),
                    climate5: None,
                    depth: 0.0,
                };
                assert_eq!(
                    end.end_biome_quart([qx, 16, qz], &mut inputs).unwrap(),
                    expected,
                    "quart {qx},{qz}"
                );
            }
        }
    }

    #[test]
    fn erosion_negative_chunk_position_uses_floor_not_truncation() {
        // Regression: the chunk-invariance pin above covers a
        // positive chunk only, and the recording pin compares
        // against `end_erosion_sample_position` itself, so a
        // refactor to truncating division (`block / 16`)
        // would pass both while sampling the wrong chunk
        // centre for every negative outer quart. Pin explicit
        // coordinates: quart -301 is block -1204, which lies
        // in chunk -76 (floor), not chunk -75 (truncation),
        // so its centre is block -1208, not -1192. Likewise
        // quart -1 is block -4 in chunk -1, centre -8, not
        // chunk 0, centre 8.
        assert_eq!(
            end_erosion_sample_position([-304, 16, -4]),
            [-1208, 64, -8]
        );
        assert_eq!(
            end_erosion_sample_position([-301, 16, -1]),
            [-1208, 64, -8]
        );
        // Input Y is carried through as block Y, sign included.
        assert_eq!(
            end_erosion_sample_position([-301, -3, -1]),
            [-1208, -12, -8]
        );
        // The first quart of the next chunk east/north moves
        // the centre by exactly one chunk.
        assert_eq!(
            end_erosion_sample_position([-300, 16, 0]),
            [-1192, 64, 8]
        );
        assert_eq!(
            end_erosion_sample_position([-404, 63, 161]),
            [-1608, 252, 648]
        );
        // Behaviour through the real call, not just the
        // mirror: every quart cell of negative chunk
        // (-76, -1) samples that one centre position exactly
        // once, which is what makes the integrator's
        // per-chunk hoist sound on the negative side too.
        let recording = RecordingSampler::default();
        let mut end = BedrockBiomeSource::end();
        for qx in -304..=-301 {
            for qz in -4..=-1 {
                let mut context = SamplerContext::default();
                let mut inputs = SampleInputs {
                    erosion: Some((&recording, &mut context)),
                    climate5: None,
                    depth: 0.0,
                };
                assert_eq!(
                    end.end_biome_quart([qx, 16, qz], &mut inputs).unwrap(),
                    EndBiome::Highlands,
                    "quart {qx},{qz}"
                );
            }
        }
        let positions = recording.positions.lock().unwrap();
        assert_eq!(positions.len(), 16);
        assert!(
            positions.iter().all(|p| *p == [-1208, 64, -8]),
            "positions {positions:?}"
        );
    }

    #[test]
    fn erosion_sample_position_wraps_at_i32_extremes() {
        // Regression: the position pins above use ordinary
        // quarts, so replacing Horizon's wrapping quart->block
        // shift (and wrapping centre arithmetic) with plain
        // shifts/multiplies — or widening to i64 and clamping —
        // would pass them while panicking in debug builds or
        // sampling a different chunk at extreme quarts. Pin
        // the wrapped answers explicitly, mirror and real
        // call alike (vendored `EndBiomeSource::noise_biome`
        // uses the same wrapping arithmetic).
        // i32::MAX << 2 wraps to block -4 (chunk -1, centre
        // -8); i32::MIN << 2 wraps to block 0 (chunk 0,
        // centre 8); Y wraps the same way.
        assert_eq!(
            end_erosion_sample_position([i32::MAX, i32::MAX, i32::MIN]),
            [-8, -4, 8]
        );
        assert_eq!(
            end_erosion_sample_position([i32::MIN, i32::MIN, i32::MAX]),
            [8, 0, -8]
        );
        // Just inside the wrap: the largest quart whose block
        // X still fits keeps its true far-east centre, and
        // one quart further wraps to the far-west centre —
        // the same centre the mirrored negative quart gives,
        // so the two alias exactly as Horizon's arithmetic
        // aliases them.
        assert_eq!(
            end_erosion_sample_position([(1 << 29) - 1, 16, 0]),
            [i32::MAX - 7, 64, 8]
        );
        assert_eq!(
            end_erosion_sample_position([1 << 29, 16, 0]),
            [i32::MIN + 8, 64, 8]
        );
        assert_eq!(
            end_erosion_sample_position([-(1 << 29), 16, 0]),
            [i32::MIN + 8, 64, 8]
        );
        // Through the real call: the wrapped far-west quart
        // is outside the centre circle and samples exactly
        // that wrapped centre once.
        let recording = RecordingSampler::default();
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&recording, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert_eq!(
            BedrockBiomeSource::end()
                .end_biome_quart([1 << 29, 16, 0], &mut inputs)
                .unwrap(),
            EndBiome::Highlands
        );
        assert_eq!(
            *recording.positions.lock().unwrap(),
            vec![[i32::MIN + 8, 64, 8]]
        );
        // And the wrapped i32::MAX quart lands in chunk -1,
        // inside the centre circle: Center, no sample, even
        // with a sampler supplied — the centre gate wraps
        // with the same arithmetic, it does not see a far
        // outer quart.
        let recording = RecordingSampler::default();
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&recording, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert_eq!(
            BedrockBiomeSource::end()
                .end_biome_quart([i32::MAX, 16, 0], &mut inputs)
                .unwrap(),
            EndBiome::Center
        );
        assert!(recording.positions.lock().unwrap().is_empty());
    }

    #[test]
    fn erosion_threshold_mirror_matches_horizon() {
        // end_biome_for_erosion is a mirror; pin it against
        // Horizon's own EndBiomeSource across boundaries,
        // extremes and NaN so it cannot drift.
        let far = [300, 16, 0];
        for value in [
            f32::INFINITY,
            0.5625,
            0.250_001,
            0.25,
            0.0,
            -0.0625,
            -0.062_501,
            -0.21875,
            -0.218_751,
            -0.84375,
            f32::NEG_INFINITY,
            f32::NAN,
        ] {
            assert_eq!(end_biome_for_erosion(value), end_at(value, far), "{value}");
            assert_ne!(end_biome_for_erosion(value), EndBiome::Center);
        }
    }

    #[test]
    fn end_diagnostic_preserves_nonfinite_and_signed_zero_erosion_bits() {
        // Regression: the threshold pin above classifies
        // NaN/infinities through the mirror and the real
        // source, and the diagnostic pin below checks exact
        // bits only for an ordinary finite value. A capture
        // path that normalised the consumed sample (NaN to
        // 0.0, -0.0 to 0.0, infinities clamped into the
        // field range) would pass both while the diagnostic
        // stopped reporting what Horizon actually consumed.
        // Pin the diagnostic itself, bit for bit: a NaN with
        // a payload fails every threshold comparison and
        // lands in barrens, -0.0 is midlands, and the
        // infinities take the outer arms — none is an error
        // and none is rewritten.
        let far = [300, 16, 0];
        for (value, expected) in [
            (f32::from_bits(0x7fc0_0001), EndBiome::Barrens),
            (-0.0_f32, EndBiome::Midlands),
            (f32::INFINITY, EndBiome::Highlands),
            (f32::NEG_INFINITY, EndBiome::Islands),
        ] {
            let sampler = horizon_core::density::ConstantSampler(value);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            let diag = BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(far, &mut inputs)
                .unwrap();
            assert_eq!(diag.biome, expected, "value bits {:#x}", value.to_bits());
            assert_eq!(diag.quart, far);
            assert_eq!(
                diag.erosion.map(f32::to_bits),
                Some(value.to_bits()),
                "value bits {:#x}",
                value.to_bits()
            );
            // Explicit centre coordinates, not the mirror:
            // quart 300 is chunk 75, centre block 1208.
            assert_eq!(diag.erosion_position, Some([1208, 64, 8]));
            assert_eq!(diag.erosion_samples, 1);
            assert_eq!(diag.bedrock_id(), 9);
        }
    }

    #[test]
    fn end_diagnostic_preserves_variant_and_exact_erosion() {
        // Stateful sampler: first (deciding) sample is
        // highlands, any resample would say islands. The
        // diagnostic must report the consumed value and the
        // sampler must be called exactly once — obtaining
        // the erosion must not resample.
        // Atomic, not `Cell`: `DensitySampler` requires
        // `Debug + Send + Sync`; `fetch_add` returns the
        // previous count, preserving first-call semantics.
        #[derive(Debug)]
        struct StatefulErosion {
            calls: std::sync::atomic::AtomicUsize,
        }
        impl DensitySampler for StatefulErosion {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                let call = self
                    .calls
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok(if call == 0 { 0.3 } else { -1.0 })
            }
        }
        let far = [300, 16, 0];
        let sampler = StatefulErosion {
            calls: std::sync::atomic::AtomicUsize::new(0),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&sampler, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let diag = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart(far, &mut inputs)
            .unwrap();
        assert_eq!(diag.biome, EndBiome::Highlands);
        assert_eq!(diag.erosion.map(f32::to_bits), Some(0.3f32.to_bits()));
        assert_eq!(diag.erosion_position, Some(end_erosion_sample_position(far)));
        assert_eq!(diag.erosion_samples, 1);
        assert_eq!(
            sampler
                .calls
                .load(std::sync::atomic::Ordering::Relaxed),
            1
        );
        assert_eq!(diag.bedrock_id(), 9);
        assert_eq!(diag.biome.java_name(), "minecraft:end_highlands");
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        // Variant survives the id collapse: barrens and
        // highlands share id 9 but are different diagnostics.
        let barrens_sampler = horizon_core::density::ConstantSampler(-0.1);
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&barrens_sampler, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let barrens = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart(far, &mut inputs)
            .unwrap();
        assert_eq!(barrens.biome, EndBiome::Barrens);
        assert_eq!(barrens.bedrock_id(), diag.bedrock_id());
        assert_ne!(barrens, diag);
        // Centre: erosion never sampled, reported as None
        // (not a fabricated 0.0), with or without a sampler.
        let recording = RecordingSampler::default();
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&recording, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let centre = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart([0, 16, 0], &mut inputs)
            .unwrap();
        assert_eq!(centre.biome, EndBiome::Center);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_position, None);
        assert_eq!(centre.erosion_samples, 0);
        assert!(recording.positions.lock().unwrap().is_empty());
        let centre_no_sampler = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart([0, 16, 0], &mut SampleInputs::none())
            .unwrap();
        assert_eq!(centre_no_sampler, centre);
        // Outside centre without erosion: error, no default.
        assert!(matches!(
            BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(far, &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingErosion)
        ));
        // Non-End source: no fabricated diagnostic.
        assert!(matches!(
            BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap()
                .end_biome_diagnostic_quart(far, &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::NotEndSource)
        ));
        // Seeded entry: erosion present, in candidate range,
        // and the variant is that value's threshold answer;
        // centre seeded answer carries no erosion.
        let seeded = end_biome_diagnostic_for_seed(42, far).unwrap();
        let value = seeded.erosion.expect("outer seeded erosion");
        assert!((END_EROSION_VALUE_RANGE.0..=END_EROSION_VALUE_RANGE.1).contains(&value));
        assert_eq!(seeded.biome, end_biome_for_erosion(value));
        assert_eq!(seeded.erosion_samples, 1);
        assert_eq!(seeded, end_biome_diagnostic_for_seed(42, far).unwrap());
        let seeded_centre = end_biome_diagnostic_for_seed(42, [0, 16, 0]).unwrap();
        assert_eq!(seeded_centre.biome, EndBiome::Center);
        assert_eq!(seeded_centre.erosion, None);
        assert_eq!(seeded_centre.erosion_samples, 0);
    }

    #[test]
    fn end_diagnostic_failing_erosion_errors_never_fabricates() {
        // Regression: the diagnostic/report paths wrap the
        // caller's sampler in CapturingErosion. If that
        // sampler fails outside the centre, the failure must
        // surface as the lane's Sample variant — not be
        // relabelled MissingErosion (a sampler WAS supplied;
        // the live dimensions caller distinguishes the two
        // only by error), and not be swallowed into a
        // fabricated variant/id. The sampled flag proves
        // the supplied sampler really was consulted.
        let far = [300, 16, 0];
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&failing, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert!(matches!(
            BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(far, &mut inputs),
            Err(BiomeSourceLaneError::Sample(
                SampleError::SurfaceSearchOverflow
            ))
        ));
        assert!(failing
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
        // Same contract through the report form, which must
        // not turn the failure into id 9 with no variant.
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&failing, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert!(matches!(
            BedrockBiomeSource::end().sample_quart_report(far, &mut inputs),
            Err(BiomeSourceLaneError::Sample(
                SampleError::SurfaceSearchOverflow
            ))
        ));
        // Centre with the same failing sampler supplied:
        // Horizon bypasses erosion there, so the call
        // succeeds as Center and the sampler is never
        // touched — a centre chunk must not error just
        // because a broken sampler was handed in.
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&failing, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        let centre = BedrockBiomeSource::end()
            .end_biome_diagnostic_quart([0, 16, 0], &mut inputs)
            .unwrap();
        assert_eq!(centre.biome, EndBiome::Center);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_samples, 0);
        assert!(!failing
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn resolved_definitions_cross_the_bedrock_boundary() {
        let presets = BTreeMap::new();
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();

        let fixed = resolve_definition(
            &BiomeSourceDefinition::Fixed("minecraft:desert".into()),
            &presets,
            42,
        )
        .unwrap();
        assert_eq!(
            sample_resolved(&fixed, &climate, &erosion, &mut context, [5, 5, 5])
                .unwrap(),
            BIOME_DESERT
        );

        // Horizon's End definition resolves to the five Java
        // names; on Bedrock every sample is id 9.
        let end = resolve_definition(&BiomeSourceDefinition::End, &presets, 42).unwrap();
        assert_eq!(end.possible_biomes().len(), 5);
        assert_eq!(
            sample_resolved(&end, &climate, &erosion, &mut context, [300, 16, 0])
                .unwrap(),
            9
        );
        assert_eq!(
            sample_resolved(&end, &climate, &erosion, &mut context, [0, 16, 0])
                .unwrap(),
            9
        );

        // Overworld preset without a caller table resolves
        // from the bundled single-owner overworld_points
        // table (offsets unverified, flag stays false) and
        // samples across the Bedrock boundary; a preset
        // with no bundled table (nether) still errors
        // MissingPresetTable naming it, never faked.
        let preset = BiomeSourceDefinition::Preset {
            name: "minecraft:overworld".into(),
            inline: false,
        };
        let resolved_preset =
            resolve_definition(&preset, &presets, 42).unwrap();
        let preset_sample = sample_resolved(
            &resolved_preset,
            &climate,
            &erosion,
            &mut context,
            [0, 0, 0],
        )
        .unwrap();
        assert!(
            possible_bedrock_ids_resolved(&resolved_preset)
                .unwrap()
                .contains(&preset_sample),
            "bundled preset sample {preset_sample} in possible ids"
        );
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        let nether_preset = BiomeSourceDefinition::Preset {
            name: "minecraft:nether".into(),
            inline: false,
        };
        assert!(matches!(
            resolve_definition(&nether_preset, &presets, 42),
            Err(BiomeSourceLaneError::MissingPresetTable(ref name))
                if name == "minecraft:nether"
        ));
    }

    #[test]
    fn possible_lists_are_sets_not_multisets() {
        // Pass8: a checkerboard repeating entries (bare and
        // namespaced spellings of the same biome included)
        // reports each id/name once, first occurrence wins —
        // Horizon's possible_biomes is a set, and sampling
        // still uses the full repeating list, so the sample
        // answers are unchanged by the reporting dedup.
        let mut board = checkerboard_java_names(
            &[
                "minecraft:plains",
                "plains",
                "minecraft:desert",
                "minecraft:nether_wastes",
                "soul_sand_valley",
                "minecraft:desert",
            ],
            0,
        )
        .unwrap();
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![BIOME_PLAINS, BIOME_DESERT, BIOME_HELL, BIOME_SOULSAND_VALLEY]
        );
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:plains",
                "minecraft:desert",
                "minecraft:nether_wastes",
                "minecraft:soul_sand_valley",
            ]
        );
        // Sampling still sees all six entries (scale 0 cell
        // index walks the repeating list, duplicates and
        // all): cells 0..6 in quart steps of 4.
        let row: Vec<i32> = (0..6)
            .map(|qx| {
                board
                    .sample_quart([qx * 4, 0, 0], &mut SampleInputs::none())
                    .unwrap()
            })
            .collect();
        assert_eq!(
            row,
            vec![
                BIOME_PLAINS,
                BIOME_PLAINS,
                BIOME_DESERT,
                BIOME_HELL,
                BIOME_SOULSAND_VALLEY,
                BIOME_DESERT,
            ]
        );
        // Every other arm is already a set, and stays one:
        // fixed single, End [9] with five distinct Java
        // names, overworld ids/names pairwise unique and
        // the same length (one name per table id).
        let fixed = BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap();
        assert_eq!(fixed.possible_bedrock_ids(), vec![BIOME_PLAINS]);
        assert_eq!(fixed.possible_java_names(), vec!["minecraft:plains"]);
        let end = BedrockBiomeSource::end();
        assert_eq!(end.possible_bedrock_ids(), vec![BIOME_THE_END]);
        let end_names = end.possible_java_names();
        assert_eq!(
            end_names.len(),
            end_names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        );
        let overworld = BedrockBiomeSource::overworld();
        let ids = overworld.possible_bedrock_ids();
        let names = overworld.possible_java_names();
        assert_eq!(ids.len(), names.len());
        assert_eq!(
            ids.len(),
            ids.iter().collect::<std::collections::BTreeSet<_>>().len()
        );
        assert_eq!(
            names.len(),
            names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        );
        // The dedup helper itself: order is first-occurrence,
        // never sorted, and empty stays empty.
        assert_eq!(dedup_first_occurrence(vec![3, 1, 3, 1, 2]), vec![3, 1, 2]);
        assert!(dedup_first_occurrence(Vec::<i32>::new()).is_empty());
    }

    #[test]
    fn possible_end_variants_follow_the_arm_not_id_9() {
        // Regression: the variant report is pinned for the
        // End source (all five) and a fixed plains source
        // (empty), but neither can tell an arm-based report
        // from one derived from the possible ids. A fixed or
        // checkerboard source can return Bedrock id 9
        // (`the_end`) without ever deciding a Java End
        // variant, so deriving variants from "ids contain
        // 9" would fabricate all five for sources whose
        // samples carry no variant at all. Pin both, plus
        // the overworld arm, against the real End source.
        let mut fixed_end = BedrockBiomeSource::fixed(BIOME_THE_END).unwrap();
        assert_eq!(fixed_end.possible_bedrock_ids(), vec![BIOME_THE_END]);
        assert_eq!(
            fixed_end.possible_java_names(),
            vec!["minecraft:the_end"]
        );
        assert!(fixed_end.possible_end_variants().is_empty());
        let report = fixed_end
            .sample_quart_report([300, 16, 0], &mut SampleInputs::none())
            .unwrap();
        assert_eq!(report.bedrock_id, BIOME_THE_END);
        assert_eq!(report.end_variant, None);

        let mut board =
            checkerboard_java_names(&["minecraft:the_end", "minecraft:plains"], 0)
                .unwrap();
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![BIOME_THE_END, BIOME_PLAINS]
        );
        assert!(board.possible_end_variants().is_empty());
        // Scale-0 cells walk the list in quart steps of 4:
        // the id-9 cell still reports no variant.
        for (quart, expected_id) in
            [([0, 0, 0], BIOME_THE_END), ([4, 0, 0], BIOME_PLAINS)]
        {
            let report = board
                .sample_quart_report(quart, &mut SampleInputs::none())
                .unwrap();
            assert_eq!(report.bedrock_id, expected_id, "quart {quart:?}");
            assert_eq!(report.end_variant, None, "quart {quart:?}");
        }

        assert!(BedrockBiomeSource::overworld()
            .possible_end_variants()
            .is_empty());
        // Contrast: only the End arm itself reports variants,
        // even though its possible ids are the same [9] as
        // the fixed source above.
        let end = BedrockBiomeSource::end();
        assert_eq!(
            end.possible_bedrock_ids(),
            fixed_end.possible_bedrock_ids()
        );
        assert_eq!(end.possible_end_variants(), EndBiome::ALL.to_vec());
    }

    #[test]
    fn identifier_spellings_resolve_the_same_at_every_entry() {
        // Pass9: bare, empty-namespace and namespaced spellings
        // are one identifier in Horizon's decoder, so every
        // entry point here must agree on them; a foreign
        // namespace is a different biome and stays refused.
        for name in ["plains", ":plains", "minecraft:plains"] {
            let mut src = fixed_java_name(name).unwrap();
            assert_eq!(
                src.sample_quart([0, 0, 0], &mut SampleInputs::none()).unwrap(),
                BIOME_PLAINS,
                "{name}"
            );
        }
        for name in ["nether_wastes", ":nether_wastes", "minecraft:nether_wastes"] {
            let mut src = fixed_java_name(name).unwrap();
            assert_eq!(
                src.sample_quart([0, 0, 0], &mut SampleInputs::none()).unwrap(),
                BIOME_HELL,
                "{name}"
            );
        }
        // Pass10: the two Bedrock spellings in the decoded
        // biome_definitions (`hell`, `soulsand_valley`) alias
        // to the same ids as their Java names in every
        // identifier spelling, and possible_java_names still
        // reports the canonical Java name, never the alias.
        for (alias, id, canonical) in [
            ("hell", BIOME_HELL, "minecraft:nether_wastes"),
            (
                "soulsand_valley",
                BIOME_SOULSAND_VALLEY,
                "minecraft:soul_sand_valley",
            ),
        ] {
            for name in [
                alias.to_owned(),
                format!(":{alias}"),
                format!("minecraft:{alias}"),
            ] {
                let mut src = fixed_java_name(&name).unwrap();
                assert_eq!(
                    src.sample_quart([0, 0, 0], &mut SampleInputs::none())
                        .unwrap(),
                    id,
                    "{name}"
                );
                assert_eq!(src.possible_java_names(), vec![canonical], "{name}");
            }
            // A foreign namespace does not gain the alias.
            assert!(
                matches!(
                    fixed_java_name(&format!("velors:{alias}")),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(_))
                ),
                "{alias}"
            );
        }
        let board = checkerboard_java_names(
            &[":plains", "minecraft:desert"],
            0,
        )
        .unwrap();
        assert_eq!(
            board.possible_bedrock_ids(),
            vec![BIOME_PLAINS, BIOME_DESERT]
        );
        // Foreign namespaces never resolve, however familiar
        // the path, and the error keeps the name as written.
        for name in ["velors:plains", "velors:nether_wastes", "velors:the_end"] {
            assert!(
                matches!(
                    fixed_java_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got.as_str() == name
                ),
                "{name}"
            );
        }
        // End names: every spelling maps back, foreign does not.
        for biome in EndBiome::ALL {
            let namespaced = biome.java_name();
            let bare = namespaced.strip_prefix("minecraft:").unwrap();
            assert_eq!(EndBiome::from_java_name(namespaced), Some(biome));
            assert_eq!(EndBiome::from_java_name(bare), Some(biome));
            assert_eq!(
                EndBiome::from_java_name(&format!(":{bare}")),
                Some(biome)
            );
            assert_eq!(
                EndBiome::from_java_name(&format!("velors:{bare}")),
                None
            );
        }
        // Direct fixed construction still refuses the four
        // Java-only End names in every spelling (no invented
        // id); a resolved definition naming one still
        // collapses to 9, now in every spelling too.
        for name in ["end_highlands", ":end_highlands", "minecraft:end_highlands"] {
            assert!(
                matches!(
                    fixed_java_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(_))
                ),
                "{name}"
            );
            let presets = BTreeMap::new();
            let climate = constant_climate([0.0; 6]);
            let erosion = horizon_core::density::ConstantSampler(0.3);
            let mut context = SamplerContext::default();
            let fixed = resolve_definition(
                &BiomeSourceDefinition::Fixed(name.into()),
                &presets,
                42,
            )
            .unwrap();
            assert_eq!(
                sample_resolved(&fixed, &climate, &erosion, &mut context, [0, 0, 0])
                    .unwrap(),
                BIOME_THE_END,
                "{name}"
            );
        }
        // A resolved foreign-namespace End lookalike is an
        // error, not a collapse to 9.
        let presets = BTreeMap::new();
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();
        let foreign = resolve_definition(
            &BiomeSourceDefinition::Fixed("velors:end_highlands".into()),
            &presets,
            42,
        )
        .unwrap();
        assert!(matches!(
            sample_resolved(&foreign, &climate, &erosion, &mut context, [0, 0, 0]),
            Err(BiomeSourceLaneError::UnknownJavaBiome(_))
        ));
        // Pass11: a second `:` in the path is malformed
        // (Horizon's identifier decoder rejects it), not a
        // spelling to strip twice. Overworld, nether and
        // End names must all refuse it alike — previously
        // `minecraft:minecraft:plains` resolved through the
        // double prefix strip while the nether/End arms
        // refused their double-namespaced forms. The error
        // keeps the name as written.
        for name in [
            "minecraft:minecraft:plains",
            ":minecraft:plains",
            "minecraft:minecraft:nether_wastes",
            "minecraft:minecraft:the_end",
            "minecraft::plains",
        ] {
            assert!(
                matches!(
                    fixed_java_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got.as_str() == name
                ),
                "{name}"
            );
        }
        assert!(matches!(
            checkerboard_java_names(
                &["minecraft:minecraft:plains"],
                0,
            ),
            Err(BiomeSourceLaneError::UnknownJavaBiome(_))
        ));
        assert_eq!(
            EndBiome::from_java_name("minecraft:minecraft:the_end"),
            None
        );
        // A resolved definition naming the malformed form
        // errors at the boundary too, never collapses or
        // double-strips into a real id.
        let presets = BTreeMap::new();
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();
        let malformed = resolve_definition(
            &BiomeSourceDefinition::Fixed("minecraft:minecraft:plains".into()),
            &presets,
            42,
        )
        .unwrap();
        assert!(matches!(
            sample_resolved(
                &malformed,
                &climate,
                &erosion,
                &mut context,
                [0, 0, 0]
            ),
            Err(BiomeSourceLaneError::UnknownJavaBiome(_))
        ));
        // Empty path is malformed the same way, in every
        // spelling that can carry one.
        for name in ["", ":", "minecraft:"] {
            assert!(
                matches!(
                    fixed_java_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(_))
                ),
                "{name:?}"
            );
            assert_eq!(EndBiome::from_java_name(name), None, "{name:?}");
        }
        // The helper itself: only the three spellings pass.
        assert_eq!(bare_minecraft_name("plains"), Some("plains"));
        assert_eq!(bare_minecraft_name(":plains"), Some("plains"));
        assert_eq!(bare_minecraft_name("minecraft:plains"), Some("plains"));
        assert_eq!(bare_minecraft_name("velors:plains"), None);
        assert_eq!(bare_minecraft_name("minecraft:minecraft:plains"), None);
        assert_eq!(bare_minecraft_name("minecraft:"), None);
        assert_eq!(bare_minecraft_name(""), None);
        // No case-folding or trimming at any entry: Horizon's
        // identifier grammar is lowercase-only, so a
        // capitalised or padded spelling is a different
        // (unknown) identifier, never silently normalised
        // into the real biome. The error keeps it as written.
        for name in [
            "Minecraft:plains",
            "minecraft:Plains",
            "Plains",
            ":Plains",
            " plains",
            "plains ",
            "minecraft: plains",
            "minecraft:plains ",
        ] {
            assert!(
                matches!(
                    fixed_java_name(name),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got.as_str() == name
                ),
                "{name:?}"
            );
            assert!(
                matches!(
                    checkerboard_java_names(&[name], 0),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(_))
                ),
                "checkerboard {name:?}"
            );
        }
        assert_eq!(EndBiome::from_java_name("minecraft:The_End"), None);
        assert_eq!(EndBiome::from_java_name(" the_end"), None);
    }

    #[test]
    fn resolved_errors_use_the_same_lane_variants_as_direct() {
        // Pass12: the same Horizon failure must carry the
        // same lane variant from a resolved definition as
        // from the direct source — previously the resolved
        // path wrapped both of these in `Resolved(..)`, so a
        // caller matching `Checkerboard` / `Sample` (as the
        // biome_params entry tests do) missed it.
        use horizon_world::worldgen::biome_source::BiomeSet;

        let presets = BTreeMap::new();
        let climate = constant_climate([0.0; 6]);
        let mut context = SamplerContext::default();

        // Empty checkerboard: direct and definition-driven
        // both refuse EmptyBiomes up front, same variant.
        assert!(matches!(
            BedrockBiomeSource::checkerboard(vec![], 2),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        assert!(matches!(
            resolve_definition(
                &BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![]),
                    scale: 2,
                },
                &presets,
                42,
            ),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));

        // Failing erosion sampler outside the centre: direct
        // End and the resolved End definition. NeverErosion
        // always errors when actually sampled.
        let far = [300, 16, 0];
        let failing = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut direct_context = SamplerContext::default();
        let mut direct_inputs = SampleInputs {
            erosion: Some((&failing, &mut direct_context)),
            climate5: None,
            depth: 0.0,
        };
        assert!(matches!(
            BedrockBiomeSource::end().sample_quart(far, &mut direct_inputs),
            Err(BiomeSourceLaneError::Sample(
                SampleError::SurfaceSearchOverflow
            ))
        ));
        let resolved_end =
            resolve_definition(&BiomeSourceDefinition::End, &presets, 42).unwrap();
        assert!(matches!(
            sample_resolved(&resolved_end, &climate, &failing, &mut context, far),
            Err(BiomeSourceLaneError::Sample(
                SampleError::SurfaceSearchOverflow
            ))
        ));

        // The conversion itself, and its boundary: failures
        // with no lane variant stay `Resolved`, unwrapped
        // ones never do.
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            )),
            BiomeSourceLaneError::Checkerboard(CheckerboardError::EmptyBiomes)
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::Sample(
                SampleError::SurfaceSearchOverflow
            )),
            BiomeSourceLaneError::Sample(SampleError::SurfaceSearchOverflow)
        ));
        assert!(matches!(
            BiomeSourceLaneError::from(BiomeSourceError::MissingPreset),
            BiomeSourceLaneError::Resolved(BiomeSourceError::MissingPreset)
        ));
    }

    #[test]
    fn reset_previous_clears_overworld_tie_state() {
        // Pass13: the lush/dripstone overlap on the real
        // point list (humidity and continentalness both
        // inside the cave spans at cave depth, both points
        // fitness 0 — the same tie biome_params pins) is
        // decided by the previous winner, so it exposes the
        // wrapper's tie state directly. Climate order is
        // (temperature, humidity, continentalness, erosion,
        // weirdness) with depth separate, as sample_climate
        // takes them.
        let overlap = [0.0, 0.85, 0.9, 0.2, -0.1];
        let depth = 0.55;
        let fresh = BedrockBiomeSource::overworld().sample_climate(overlap, depth);
        assert!(
            fresh == BIOME_LUSH_CAVES || fresh == BIOME_DRIPSTONE_CAVES,
            "fresh overlap winner {fresh} is not a tied biome"
        );
        // Prime either way: the primed biome holds the tie,
        // after reset the same query answers exactly as a
        // fresh source, and the reset source is reusable —
        // priming it again re-arms the tie state. At least
        // one priming direction must differ from the fresh
        // answer, or the reset half would be vacuous.
        let mut primed_winners = Vec::new();
        for (prime, primed) in [
            ([0.0, 0.85, 0.1, 0.2, -0.1], BIOME_LUSH_CAVES),
            ([0.0, 0.0, 0.9, 0.2, -0.1], BIOME_DRIPSTONE_CAVES),
        ] {
            let mut source = BedrockBiomeSource::overworld();
            // Reset is idempotent and safe before any sample:
            // walk-boundary callers may reset defensively, so
            // resetting a fresh source (twice) must neither
            // poison priming nor change the fresh answer.
            source.reset_previous();
            source.reset_previous();
            assert_eq!(source.sample_climate(prime, depth), primed);
            assert_eq!(source.sample_climate(overlap, depth), primed);
            primed_winners.push(primed);
            // Consecutive resets with no sample between them
            // likewise stay cleared, not toggle/re-arm state.
            source.reset_previous();
            source.reset_previous();
            assert_eq!(
                source.sample_climate(overlap, depth),
                fresh,
                "reset after priming {primed} kept tie state"
            );
            assert_eq!(source.sample_climate(prime, depth), primed);
            assert_eq!(source.sample_climate(overlap, depth), primed);
        }
        assert!(
            primed_winners.iter().any(|&winner| winner != fresh),
            "both primed winners equal the fresh winner {fresh}; \
             reset would be unobservable"
        );
        // Cave samples share the one searcher: a cave prime
        // holds the same tie and the same reset clears it.
        // Prime with whichever tied biome the fresh source
        // does not pick, so the clear is observable here
        // too, not just in the surface half above.
        let (cave_prime, cave_primed) = if fresh == BIOME_LUSH_CAVES {
            ([0.0, 0.0, 0.9, 0.2, -0.1], BIOME_DRIPSTONE_CAVES)
        } else {
            ([0.0, 0.85, 0.1, 0.2, -0.1], BIOME_LUSH_CAVES)
        };
        let mut cave = BedrockBiomeSource::overworld();
        assert_eq!(
            cave.sample_cave_climate(cave_prime, depth),
            Some(cave_primed)
        );
        assert_eq!(
            cave.sample_cave_climate(overlap, depth),
            Some(cave_primed)
        );
        cave.reset_previous();
        assert_eq!(cave.sample_cave_climate(overlap, depth), Some(fresh));
        // Stateless arms: reset is a no-op and answers are
        // walk-order independent before and after it.
        let mut fixed = BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap();
        fixed.reset_previous();
        assert_eq!(
            fixed.sample_quart([9, 9, 9], &mut SampleInputs::none()).unwrap(),
            BIOME_PLAINS
        );
        let mut board =
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, BIOME_DESERT], 0).unwrap();
        assert_eq!(
            board.sample_quart([4, 0, 0], &mut SampleInputs::none()).unwrap(),
            BIOME_DESERT
        );
        board.reset_previous();
        assert_eq!(
            board.sample_quart([4, 0, 0], &mut SampleInputs::none()).unwrap(),
            BIOME_DESERT
        );
        let mut end = BedrockBiomeSource::end();
        end.reset_previous();
        assert_eq!(
            end.end_biome_quart([0, 16, 0], &mut SampleInputs::none()).unwrap(),
            EndBiome::Center
        );
    }

    #[test]
    fn preset_spellings_resolve_the_same_table() {
        // Pass14: preset lookup was the one entry point where
        // the three identifier spellings were not one
        // identifier — Horizon's exact-string map lookup
        // missed whenever the definition and the table key
        // used different spellings. A one-entry quantized
        // table (Horizon's import format, full-range
        // coordinates, offset 0) makes the winner observable
        // as the sampled biome; no vanilla table is claimed.
        fn table(biome: &str) -> String {
            format!(
                "[{{\"coordinates\":[[-10000,10000],[-10000,10000],\
                 [-10000,10000],[-10000,10000],[-10000,10000],\
                 [-10000,10000]],\"offset\":0,\"biome\":\"{biome}\"}}]"
            )
        }
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();
        let sampled = |name: &str,
                       presets: &BTreeMap<String, String>,
                       context: &mut SamplerContext|
         -> Result<i32, BiomeSourceLaneError> {
            let definition = BiomeSourceDefinition::Preset {
                name: name.to_owned(),
                inline: false,
            };
            let resolved = resolve_definition(&definition, presets, 42)?;
            sample_resolved(&resolved, &climate, &erosion, context, [0, 0, 0])
        };

        // Every definition spelling finds every key spelling.
        for key in ["overworld", ":overworld", "minecraft:overworld"] {
            let presets =
                BTreeMap::from([(key.to_owned(), table("minecraft:plains"))]);
            for name in ["overworld", ":overworld", "minecraft:overworld"] {
                assert_eq!(
                    sampled(name, &presets, &mut context).unwrap(),
                    BIOME_PLAINS,
                    "definition {name} key {key}"
                );
            }
        }
        // Conflicting tables under two spellings: the
        // canonical spelling wins for every definition
        // spelling, as Horizon's normalisation would pick.
        let conflicting = BTreeMap::from([
            ("overworld".to_owned(), table("minecraft:desert")),
            (
                "minecraft:overworld".to_owned(),
                table("minecraft:plains"),
            ),
        ]);
        for name in ["overworld", ":overworld", "minecraft:overworld"] {
            assert_eq!(
                sampled(name, &conflicting, &mut context).unwrap(),
                BIOME_PLAINS,
                "definition {name}"
            );
        }
        // A foreign namespace is a different preset: it keeps
        // its own table and never satisfies (or is satisfied
        // by) the minecraft: preset of the same path.
        let foreign = BTreeMap::from([
            ("velors:overworld".to_owned(), table("minecraft:desert")),
            (
                "minecraft:overworld".to_owned(),
                table("minecraft:plains"),
            ),
        ]);
        assert_eq!(
            sampled("velors:overworld", &foreign, &mut context).unwrap(),
            BIOME_DESERT
        );
        assert_eq!(
            sampled("overworld", &foreign, &mut context).unwrap(),
            BIOME_PLAINS
        );
        let only_foreign =
            BTreeMap::from([("velors:overworld".to_owned(), table("minecraft:desert"))]);
        // The foreign table never satisfies minecraft:, so
        // the bundled overworld table answers instead --
        // identical sample to no table at all, and not the
        // foreign desert table.
        let bundled_sample =
            sampled("minecraft:overworld", &BTreeMap::new(), &mut context)
                .unwrap();
        assert_eq!(
            sampled("minecraft:overworld", &only_foreign, &mut context)
                .unwrap(),
            bundled_sample
        );
        assert_ne!(bundled_sample, BIOME_DESERT);
        // Malformed spellings gain no aliases in either
        // direction: a double-namespaced definition misses a
        // canonical table, and a double-namespaced key does
        // not satisfy a canonical definition.
        let canonical =
            BTreeMap::from([("minecraft:overworld".to_owned(), table("minecraft:plains"))]);
        assert!(matches!(
            sampled("minecraft:minecraft:overworld", &canonical, &mut context),
            Err(BiomeSourceLaneError::MissingPresetTable(ref name))
                if name == "minecraft:minecraft:overworld"
        ));
        let malformed_key = BTreeMap::from([(
            "minecraft:minecraft:overworld".to_owned(),
            table("minecraft:plains"),
        )]);
        // A malformed key satisfies nothing; the bundled
        // table answers the canonical definition instead.
        assert_eq!(
            sampled("minecraft:overworld", &malformed_key, &mut context)
                .unwrap(),
            bundled_sample
        );
        // No table at all: every spelling resolves through
        // the bundled overworld table, same sample.
        for name in ["overworld", ":overworld", "minecraft:overworld"] {
            assert_eq!(
                sampled(name, &BTreeMap::new(), &mut context).unwrap(),
                bundled_sample,
                "definition {name} bundled"
            );
        }
        // Bare vs empty-namespace conflict (no canonical key):
        // bare wins for every definition spelling, the middle
        // rung of canonical > bare > empty-namespace.
        let bare_vs_empty = BTreeMap::from([
            (":overworld".to_owned(), table("minecraft:plains")),
            ("overworld".to_owned(), table("minecraft:desert")),
        ]);
        for name in ["overworld", ":overworld", "minecraft:overworld"] {
            assert_eq!(
                sampled(name, &bare_vs_empty, &mut context).unwrap(),
                BIOME_DESERT,
                "definition {name}"
            );
        }
        // No case-folding/trimming for presets either: an
        // uppercase or padded definition misses the canonical
        // table, and an uppercase key satisfies nothing.
        for name in ["Overworld", "minecraft:Overworld", " overworld"] {
            assert!(
                matches!(
                    sampled(name, &canonical, &mut context),
                    Err(BiomeSourceLaneError::MissingPresetTable(_))
                ),
                "{name:?}"
            );
        }
        let uppercase_key = BTreeMap::from([(
            "minecraft:Overworld".to_owned(),
            table("minecraft:plains"),
        )]);
        // Uppercase key satisfies nothing (no case-folding);
        // bundled table answers, so the sample is the
        // bundled one, not the uppercase plains table
        // unless bundled itself samples plains here --
        // equality with bundled_sample is the exact pin.
        assert_eq!(
            sampled("overworld", &uppercase_key, &mut context).unwrap(),
            bundled_sample
        );
    }

    #[test]
    fn resolved_sampler_retains_tie_state_until_reset() {
        // Pass15: a resolved multi-noise walk needs one
        // retained resolver behind the Bedrock mapping.
        // Two entries split only on temperature (quantized
        // spans, other axes full-range, offset 0) tie at
        // fitness 0 where temperature is exactly 0; the
        // climate sampler reads temperature off the block X
        // sign (quart -1/0/+1 -> block -4/0/+4 -> -0.5/0/+0.5),
        // so each side primes uniquely and the middle is the
        // exact tie Horizon's previous leaf decides.
        use horizon_world::worldgen::climate::{Parameter, ParameterPoint};

        #[derive(Debug)]
        struct TemperatureByX;
        impl DensitySampler for TemperatureByX {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                position: [i32; 3],
            ) -> Result<f32, SampleError> {
                Ok(match position[0].cmp(&0) {
                    std::cmp::Ordering::Less => -0.5,
                    std::cmp::Ordering::Equal => 0.0,
                    std::cmp::Ordering::Greater => 0.5,
                })
            }
        }
        let climate = ClimateSampler::new([
            Arc::new(TemperatureByX) as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
        ]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let point = |temperature: Parameter| ParameterPoint {
            coordinates: [
                temperature,
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
            ],
            offset: 0,
        };
        let definition = BiomeSourceDefinition::MultiNoise(vec![
            (
                point(Parameter::new(-10_000, 0)),
                "minecraft:plains".into(),
            ),
            (
                point(Parameter::new(0, 10_000)),
                "minecraft:desert".into(),
            ),
        ]);
        let resolved = resolve_definition(&definition, &BTreeMap::new(), 42).unwrap();
        let mut context = SamplerContext::default();
        let (cold, tie, hot) = ([-1, 0, 0], [0, 0, 0], [1, 0, 0]);

        // Fresh tie winner, whichever leaf the tree orders
        // first; prime with the other biome so retaining the
        // tie is observable, not vacuous.
        let fresh =
            sample_resolved(&resolved, &climate, &erosion, &mut context, tie).unwrap();
        assert!(
            fresh == BIOME_PLAINS || fresh == BIOME_DESERT,
            "fresh tie winner {fresh} is not a tied biome"
        );
        let (prime_quart, primed) = if fresh == BIOME_PLAINS {
            (hot, BIOME_DESERT)
        } else {
            (cold, BIOME_PLAINS)
        };

        // The one-shot form resets tie state per call: priming
        // through it cannot move the tie answer.
        assert_eq!(
            sample_resolved(&resolved, &climate, &erosion, &mut context, prime_quart)
                .unwrap(),
            primed
        );
        assert_eq!(
            sample_resolved(&resolved, &climate, &erosion, &mut context, tie).unwrap(),
            fresh
        );

        // The retained sampler holds the primed winner at the
        // tie, reset returns it to the fresh answer, and it
        // stays reusable afterwards.
        let mut sampler = ResolvedBiomeSampler::new(&resolved, &climate, &erosion);
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), fresh);
        assert_eq!(sampler.sample(&mut context, prime_quart).unwrap(), primed);
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), primed);
        sampler.reset_previous();
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), fresh);
        assert_eq!(sampler.sample(&mut context, prime_quart).unwrap(), primed);
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), primed);

        // Reset is idempotent and preparation is tie-neutral:
        // a double reset still answers the fresh winner, and
        // preparing a volume neither primes nor clears the
        // retained previous leaf — the primed winner still
        // decides the prepared tie, until reset clears it
        // for prepared and scalar queries alike.
        sampler.reset_previous();
        sampler.reset_previous();
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), fresh);
        assert_eq!(sampler.sample(&mut context, prime_quart).unwrap(), primed);
        let volume = sampler
            .prepare_volume(&mut context, [-1, 0, 0], [3, 1, 1])
            .unwrap()
            .expect("multi-noise prepares a climate volume");
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), tie)
                .unwrap(),
            primed,
            "preparing a volume must not clear the primed tie"
        );
        sampler.reset_previous();
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), tie)
                .unwrap(),
            fresh,
            "reset clears the tie for prepared queries"
        );
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            fresh,
            "reset clears the tie for scalar queries"
        );

        // Resolved possible order is tie-state/reset invariant:
        // the definition writes plains before desert, but the
        // possible reports sort by canonical name (desert,
        // plains) -- never winner-first, definition order, or
        // id order -- and reading them neither primes nor
        // clears the retained previous leaf. Prime the tie,
        // read both reports, and the primed winner still
        // decides; reset, read them again in the same order,
        // and the fresh winner decides.
        let expected_possible_ids = vec![BIOME_DESERT, BIOME_PLAINS];
        let expected_possible_names = vec![
            "minecraft:desert".to_owned(),
            "minecraft:plains".to_owned(),
        ];
        assert_eq!(
            sampler.sample(&mut context, prime_quart).unwrap(),
            primed
        );
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved).unwrap(),
            expected_possible_ids,
            "possible ids while tie is primed to {primed}"
        );
        assert_eq!(
            possible_java_names_resolved(&resolved).unwrap(),
            expected_possible_names,
            "possible names while tie is primed to {primed}"
        );
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            primed,
            "reading resolved possible lists must not reset the tie"
        );
        sampler.reset_previous();
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved).unwrap(),
            expected_possible_ids,
            "possible ids after reset"
        );
        assert_eq!(
            possible_java_names_resolved(&resolved).unwrap(),
            expected_possible_names,
            "possible names after reset"
        );
        assert_eq!(
            sampler.sample(&mut context, tie).unwrap(),
            fresh,
            "reset still clears the tie after possible-list reads"
        );

        // Stateless resolved arms through the same sampler:
        // mapping (End collapse) and pass12 error variants
        // are unchanged, and reset is a no-op in effect.
        let end = resolve_definition(&BiomeSourceDefinition::End, &BTreeMap::new(), 42)
            .unwrap();
        let mut end_sampler = ResolvedBiomeSampler::new(&end, &climate, &erosion);
        assert_eq!(end_sampler.sample(&mut context, [300, 16, 0]).unwrap(), 9);
        end_sampler.reset_previous();
        assert_eq!(end_sampler.sample(&mut context, [0, 16, 0]).unwrap(), 9);

        use horizon_world::worldgen::biome_source::BiomeSet;
        // Re-pinned 2026-12-17: an empty checkerboard used
        // to resolve by bypassing this lane (Horizon
        // directly) and only error/report empty at
        // sample/report time, but
        // `CheckerboardBiomeSource::new` now intentionally
        // refuses it at construction (fail-closed, pinned
        // by its own test in
        // crates/horizon-world/src/worldgen/biome_source.rs),
        // so no resolved empty source exists to sample or
        // report. The refusal itself is the pin: resolve
        // errors `EmptyBiomes`, never a substituted biome
        // or an empty report.
        assert!(matches!(
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![]),
                scale: 2,
            }
            .resolve(&BTreeMap::new(), 42),
            Err(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
    }

    #[test]
    fn resolved_possible_lists_are_bedrock_sets() {
        // Pass16: Horizon's possible_biomes() is a set of
        // Java names as written, so spellings/aliases of one
        // biome and the End's five names overcount on the
        // Bedrock side. The lane reports must collapse to
        // what sampling can actually return, and refuse —
        // not drop — a name sampling would error on.
        // Pass25 canonicalisation in resolve_definition now
        // collapses the spellings before Horizon sees them,
        // so possible_biomes() itself is already the
        // canonical 4-name set below (it was 7 written
        // names when this test was written); the lane
        // reports must still agree with it exactly.
        use horizon_world::worldgen::biome_source::BiomeSet;

        let presets = BTreeMap::new();

        // Checkerboard repeating one biome in all three
        // spellings, a Bedrock alias beside its Java name,
        // and two more biomes: seven written names, four
        // Bedrock ids / canonical names after pass25
        // canonicalisation at resolve.
        let board = resolve_definition(
            &BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:plains".into(),
                    "plains".into(),
                    ":plains".into(),
                    "hell".into(),
                    "minecraft:nether_wastes".into(),
                    "minecraft:desert".into(),
                    "soulsand_valley".into(),
                ]),
                scale: 0,
            },
            &presets,
            42,
        )
        .unwrap();
        assert_eq!(board.possible_biomes().len(), 4);
        let ids = possible_bedrock_ids_resolved(&board).unwrap();
        assert_eq!(ids.len(), 4);
        for id in [
            BIOME_PLAINS,
            BIOME_DESERT,
            BIOME_HELL,
            BIOME_SOULSAND_VALLEY,
        ] {
            assert!(ids.contains(&id), "missing id {id} in {ids:?}");
        }
        let names = possible_java_names_resolved(&board).unwrap();
        assert_eq!(names.len(), 4);
        for name in [
            "minecraft:plains",
            "minecraft:desert",
            "minecraft:nether_wastes",
            "minecraft:soul_sand_valley",
        ] {
            assert!(names.iter().any(|n| n == name), "missing {name}");
        }

        // End: five Java names, one Bedrock id — not five
        // copies of 9, and the names keep the five-way split.
        let end = resolve_definition(&BiomeSourceDefinition::End, &presets, 42).unwrap();
        assert_eq!(possible_bedrock_ids_resolved(&end).unwrap(), vec![9]);
        let end_names = possible_java_names_resolved(&end).unwrap();
        assert_eq!(end_names.len(), 5);
        for biome in EndBiome::ALL {
            assert!(
                end_names.iter().any(|n| n == biome.java_name()),
                "missing {}",
                biome.java_name()
            );
        }

        // A name with no Bedrock id errors in both reports,
        // naming it as written — foreign namespace and
        // unknown minecraft: biome alike — instead of being
        // dropped from a report that would then look safe.
        for bad in ["velors:plains", "minecraft:not_a_biome"] {
            let fixed = resolve_definition(
                &BiomeSourceDefinition::Fixed(bad.into()),
                &presets,
                42,
            )
            .unwrap();
            assert!(matches!(
                possible_bedrock_ids_resolved(&fixed),
                Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                    if got.as_str() == bad
            ));
            assert!(matches!(
                possible_java_names_resolved(&fixed),
                Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                    if got.as_str() == bad
            ));
        }

        // Re-pinned 2026-12-17: an empty checkerboard used
        // to resolve by bypassing this lane (Horizon
        // directly) and only error/report empty at
        // sample/report time, but
        // `CheckerboardBiomeSource::new` now intentionally
        // refuses it at construction (fail-closed, pinned
        // by its own test in
        // crates/horizon-world/src/worldgen/biome_source.rs),
        // so no resolved empty source exists to sample or
        // report. The refusal itself is the pin: resolve
        // errors `EmptyBiomes`, never a substituted biome
        // or an empty report.
        assert!(matches!(
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![]),
                scale: 2,
            }
            .resolve(&presets, 42),
            Err(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
    }

    #[test]
    fn resolved_end_diagnostic_preserves_variant_and_erosion() {
        // Pass17: a resolved End definition sampled through
        // the lane previously returned only id 9; the
        // diagnostic form must preserve what the direct End
        // source preserves — variant, exact erosion
        // value/position, sample count.
        let presets = BTreeMap::new();
        let climate = constant_climate([0.0; 6]);
        let mut context = SamplerContext::default();
        let end = resolve_definition(&BiomeSourceDefinition::End, &presets, 42).unwrap();

        // Outside the centre: erosion 0.3 is highlands, one
        // sample at the containing chunk's centre, and the
        // diagnostic agrees with the id-only sample and the
        // direct source at the same quart.
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut sampler = ResolvedBiomeSampler::new(&end, &climate, &erosion);
        let quart = [300, 16, 0];
        let diagnostic = sampler.end_biome_diagnostic(&mut context, quart).unwrap();
        assert_eq!(diagnostic.biome, EndBiome::Highlands);
        assert_eq!(diagnostic.quart, quart);
        assert_eq!(diagnostic.erosion, Some(0.3));
        assert_eq!(
            diagnostic.erosion_position,
            Some(end_erosion_sample_position(quart))
        );
        assert_eq!(diagnostic.erosion_samples, 1);
        assert_eq!(diagnostic.bedrock_id(), 9);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert_eq!(sampler.sample(&mut context, quart).unwrap(), 9);
        let mut direct = BedrockBiomeSource::end();
        let mut inputs = SampleInputs {
            erosion: Some((&erosion, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert_eq!(
            direct.end_biome_diagnostic_quart(quart, &mut inputs).unwrap(),
            diagnostic
        );

        // Centre: erosion is never sampled, so even a
        // failing sampler cannot break the centre answer,
        // and no value is fabricated.
        #[derive(Debug)]
        struct FailingErosion;
        impl DensitySampler for FailingErosion {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                _: [i32; 3],
            ) -> Result<f32, SampleError> {
                Err(SampleError::SurfaceSearchOverflow)
            }
        }
        let failing = FailingErosion;
        let mut sampler = ResolvedBiomeSampler::new(&end, &climate, &failing);
        let centre = sampler
            .end_biome_diagnostic(&mut context, [0, 16, 0])
            .unwrap();
        assert_eq!(centre.biome, EndBiome::Center);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_position, None);
        assert_eq!(centre.erosion_samples, 0);
        // Outside the centre the same failing sampler is
        // Sample(..), never a default biome.
        assert!(matches!(
            sampler.end_biome_diagnostic(&mut context, quart),
            Err(BiomeSourceLaneError::Sample(_))
        ));

        // Non-End source: no End answer is fabricated.
        let fixed = resolve_definition(
            &BiomeSourceDefinition::Fixed("minecraft:plains".into()),
            &presets,
            42,
        )
        .unwrap();
        let mut sampler = ResolvedBiomeSampler::new(&fixed, &climate, &erosion);
        assert!(matches!(
            sampler.end_biome_diagnostic(&mut context, quart),
            Err(BiomeSourceLaneError::NotEndSource)
        ));

        // Hand-built End source carrying a non-End name:
        // refused by name, never collapsed to a variant.
        let hand_built = ResolvedBiomeSource::End(EndBiomeSource {
            center: "minecraft:plains".into(),
            highlands: "minecraft:end_highlands".into(),
            midlands: "minecraft:end_midlands".into(),
            islands: "minecraft:small_end_islands".into(),
            barrens: "minecraft:end_barrens".into(),
        });
        let mut sampler = ResolvedBiomeSampler::new(&hand_built, &climate, &erosion);
        assert!(matches!(
            sampler.end_biome_diagnostic(&mut context, [0, 16, 0]),
            Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                if got.as_str() == "minecraft:plains"
        ));
    }

    #[test]
    fn seeded_end_diagnostic_cache_is_value_identical() {
        // Pass18: the seeded entry caches one erosion
        // sampler per thread instead of reconstructing it
        // (17,292 legacy random steps) per outer chunk.
        // The cache must be invisible in the values: every
        // diagnostic equals the direct source over a freshly
        // constructed sampler for that seed, across repeated
        // same-seed calls, interleaved seeds (each evicting
        // the other), and a centre call under a third seed
        // in between (which must neither construct nor
        // poison the cache).
        let direct = |seed: i64, quart: [i32; 3]| {
            let sampler = end_erosion_sampler(seed);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(quart, &mut inputs)
                .unwrap()
        };
        let quarts = [[300, 16, 0], [301, 16, -40], [-260, 16, 130]];
        for seed in [42_i64, -7, 42, -7] {
            for quart in quarts {
                assert_eq!(
                    end_biome_diagnostic_for_seed(seed, quart).unwrap(),
                    direct(seed, quart),
                    "seed {seed} quart {quart:?}"
                );
            }
            // Centre under an unrelated seed: no sampler,
            // no eviction side effect on the next outer call.
            let centre = end_biome_diagnostic_for_seed(999, [0, 16, 0]).unwrap();
            assert_eq!(centre.biome, EndBiome::Center);
            assert_eq!(centre.erosion, None);
            assert_eq!(centre.erosion_samples, 0);
            assert_eq!(
                end_biome_diagnostic_for_seed(seed, quarts[0]).unwrap(),
                direct(seed, quarts[0]),
                "seed {seed} after centre call"
            );
        }
    }

    #[test]
    fn resolved_sampler_prepares_volume_and_shares_tie_state() {
        // Pass19: the definition-driven lane had no bulk
        // path — Horizon's prepare_volume/sample_prepared
        // were unreachable behind the Bedrock mapping, so a
        // chunk walk resampled six climate fields per quart
        // cell or bypassed the mapping. Pin: preparation
        // samples each extent cell once and prepared queries
        // sample nothing more, prepared answers equal the
        // scalar answers, tie state is shared scalar<->prepared
        // and cleared by reset, outside-extent errors instead
        // of aliasing, and stateless arms prepare `None` yet
        // still answer (and error) through sample_prepared.
        use horizon_world::worldgen::biome::BiomeError;
        use horizon_world::worldgen::climate::{Parameter, ParameterPoint};
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Debug)]
        struct CountingTemperatureByX(Arc<AtomicUsize>);
        impl DensitySampler for CountingTemperatureByX {
            fn sample_value(
                &self,
                _: &mut SamplerContext,
                position: [i32; 3],
            ) -> Result<f32, SampleError> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(match position[0].cmp(&0) {
                    std::cmp::Ordering::Less => -0.5,
                    std::cmp::Ordering::Equal => 0.0,
                    std::cmp::Ordering::Greater => 0.5,
                })
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let climate = ClimateSampler::new([
            Arc::new(CountingTemperatureByX(calls.clone())) as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
            Arc::new(horizon_core::density::ConstantSampler(0.0))
                as Arc<dyn DensitySampler>,
        ]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let point = |temperature: Parameter| ParameterPoint {
            coordinates: [
                temperature,
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
            ],
            offset: 0,
        };
        let definition = BiomeSourceDefinition::MultiNoise(vec![
            (
                point(Parameter::new(-10_000, 0)),
                "minecraft:plains".into(),
            ),
            (
                point(Parameter::new(0, 10_000)),
                "minecraft:desert".into(),
            ),
        ]);
        let resolved = resolve_definition(&definition, &BTreeMap::new(), 42).unwrap();
        let mut context = SamplerContext::default();
        let (cold, tie, hot) = ([-1, 0, 0], [0, 0, 0], [1, 0, 0]);

        // Fresh scalar tie winner; prime with the other biome.
        let fresh =
            sample_resolved(&resolved, &climate, &erosion, &mut context, tie).unwrap();
        let (prime_quart, primed) = if fresh == BIOME_PLAINS {
            (hot, BIOME_DESERT)
        } else {
            (cold, BIOME_PLAINS)
        };

        let mut sampler = ResolvedBiomeSampler::new(&resolved, &climate, &erosion);
        calls.store(0, Ordering::Relaxed);
        let volume = sampler
            .prepare_volume(&mut context, [-1, 0, 0], [3, 1, 1])
            .unwrap()
            .expect("multi-noise prepares a climate volume");
        assert_eq!(
            calls.load(Ordering::Relaxed),
            3,
            "preparation samples the temperature field once per extent cell"
        );
        // Prepared answers equal scalar answers and resample
        // nothing; the tie follows the primed winner.
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), cold)
                .unwrap(),
            BIOME_PLAINS
        );
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), hot)
                .unwrap(),
            BIOME_DESERT
        );
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), prime_quart)
                .unwrap(),
            primed
        );
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), tie)
                .unwrap(),
            primed,
            "prepared tie keeps the prepared prime"
        );
        // The four prepared queries above resampled nothing.
        assert_eq!(
            calls.load(Ordering::Relaxed),
            3,
            "prepared queries never resample the climate fields"
        );
        // Scalar query on the same sampler sees the same tie
        // state (shared resolver), and reset clears it for
        // prepared queries too. The scalar query itself
        // samples the temperature field once — that is the
        // one extra call in the count from here on, not a
        // prepared resample (this assert originally forgot
        // it and expected 3 after the scalar query).
        assert_eq!(sampler.sample(&mut context, tie).unwrap(), primed);
        sampler.reset_previous();
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), tie)
                .unwrap(),
            fresh
        );
        assert_eq!(
            calls.load(Ordering::Relaxed),
            4,
            "prepared queries never resample the climate fields; \
             only the scalar query sampled once"
        );
        // Outside the extent: Horizon's error, no aliasing.
        assert!(matches!(
            sampler.sample_prepared(&mut context, Some(&volume), [2, 0, 0]),
            Err(BiomeSourceLaneError::Resolved(BiomeSourceError::Biome(
                BiomeError::OutsideVolume
            )))
        ));
        // Missing volume: Horizon's runtime would silently
        // scalar-resample climate here. The lane refuses
        // before sampling — no field is read and the tie
        // state (fresh, after the reset above) is untouched,
        // so priming via the refused query cannot leak into
        // the next prepared answer.
        assert!(matches!(
            sampler.sample_prepared(&mut context, None, prime_quart),
            Err(BiomeSourceLaneError::MissingVolume)
        ));
        assert_eq!(
            calls.load(Ordering::Relaxed),
            4,
            "a refused missing-volume query resamples nothing \
             (3 preparation + 1 scalar, as above)"
        );
        assert_eq!(
            sampler
                .sample_prepared(&mut context, Some(&volume), tie)
                .unwrap(),
            fresh,
            "a refused missing-volume query does not prime the tie"
        );

        // Stateless arms: prepare `None`, answer through
        // sample_prepared with the same mapping/errors.
        let end = resolve_definition(&BiomeSourceDefinition::End, &BTreeMap::new(), 42)
            .unwrap();
        let mut end_sampler = ResolvedBiomeSampler::new(&end, &climate, &erosion);
        assert!(end_sampler
            .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
            .unwrap()
            .is_none());
        assert_eq!(
            end_sampler
                .sample_prepared(&mut context, None, [300, 16, 0])
                .unwrap(),
            9
        );
        // Unexpected volume: Horizon's runtime ignores a
        // volume handed to a stateless arm — even one whose
        // extent contains the query, so this is not an
        // OutsideVolume alias. The lane refuses it instead
        // of silently discarding a volume prepared for
        // another source/extent.
        assert!(matches!(
            end_sampler.sample_prepared(&mut context, Some(&volume), [0, 0, 0]),
            Err(BiomeSourceLaneError::UnexpectedVolume)
        ));
        use horizon_world::worldgen::biome_source::BiomeSet;
        // Re-pinned 2026-12-17: an empty checkerboard used
        // to resolve by bypassing this lane (Horizon
        // directly) and only error/report empty at
        // sample/report time, but
        // `CheckerboardBiomeSource::new` now intentionally
        // refuses it at construction (fail-closed, pinned
        // by its own test in
        // crates/horizon-world/src/worldgen/biome_source.rs),
        // so no resolved empty source exists to sample or
        // report. The refusal itself is the pin: resolve
        // errors `EmptyBiomes`, never a substituted biome
        // or an empty report.
        assert!(matches!(
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![]),
                scale: 2,
            }
            .resolve(&BTreeMap::new(), 42),
            Err(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        // The volume-pairing precedence the empty board
        // used to pin is kept on a non-empty stateless
        // checkerboard: it prepares `None`, answers through
        // `sample_prepared` with `None`, and handed a
        // volume reports the pairing mismatch, not a
        // sampled answer.
        let board = resolve_definition(
            &BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec!["minecraft:plains".into()]),
                scale: 2,
            },
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut board_sampler = ResolvedBiomeSampler::new(&board, &climate, &erosion);
        assert!(board_sampler
            .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
            .unwrap()
            .is_none());
        assert_eq!(
            board_sampler
                .sample_prepared(&mut context, None, [0, 0, 0])
                .unwrap(),
            BIOME_PLAINS
        );
        assert!(matches!(
            board_sampler.sample_prepared(&mut context, Some(&volume), [0, 0, 0]),
            Err(BiomeSourceLaneError::UnexpectedVolume)
        ));
    }

    #[test]
    fn prepared_volume_refuses_cross_sampler_mismatch() {
        // Horizon's ClimateVolume carries no provenance: a
        // volume prepared from a cold climate was silently
        // accepted by a hot-climate sampler (and by another
        // resolved source) and answered plains where the
        // sampling sampler's own fields say desert. The
        // lane stamps volumes at prepare_volume and refuses
        // both mismatches; the same source+climate through
        // a fresh sampler instance still shares soundly.
        use horizon_world::worldgen::climate::{Parameter, ParameterPoint};
        let point = |temperature: Parameter| ParameterPoint {
            coordinates: [
                temperature,
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
            ],
            offset: 0,
        };
        let definition = BiomeSourceDefinition::MultiNoise(vec![
            (point(Parameter::new(-10_000, 0)), "minecraft:plains".into()),
            (point(Parameter::new(0, 10_000)), "minecraft:desert".into()),
        ]);
        let resolved = resolve_definition(&definition, &BTreeMap::new(), 42).unwrap();
        let other_resolved =
            resolve_definition(&definition, &BTreeMap::new(), 42).unwrap();
        let cold = constant_climate([-0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let hot = constant_climate([0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let erosion = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();

        let cold_sampler = ResolvedBiomeSampler::new(&resolved, &cold, &erosion);
        let volume = cold_sampler
            .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
            .unwrap()
            .expect("multi-noise prepares a climate volume");

        // Different climate, same source: refused, not the
        // cold volume's plains.
        let mut hot_sampler = ResolvedBiomeSampler::new(&resolved, &hot, &erosion);
        assert!(matches!(
            hot_sampler.sample_prepared(&mut context, Some(&volume), [0, 0, 0]),
            Err(BiomeSourceLaneError::MismatchedVolume)
        ));
        // Its own volume answers desert, proving the refused
        // query would have returned the wrong biome.
        let hot_volume = hot_sampler
            .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
            .unwrap()
            .expect("multi-noise prepares a climate volume");
        assert_eq!(
            hot_sampler
                .sample_prepared(&mut context, Some(&hot_volume), [0, 0, 0])
                .unwrap(),
            BIOME_DESERT
        );

        // Same climate, different resolved source: refused.
        let mut other_sampler =
            ResolvedBiomeSampler::new(&other_resolved, &cold, &erosion);
        assert!(matches!(
            other_sampler.sample_prepared(&mut context, Some(&volume), [0, 0, 0]),
            Err(BiomeSourceLaneError::MismatchedVolume)
        ));

        // Same source+climate, fresh instance: accepted.
        let mut sharing_sampler =
            ResolvedBiomeSampler::new(&resolved, &cold, &erosion);
        assert_eq!(
            sharing_sampler
                .sample_prepared(&mut context, Some(&volume), [0, 0, 0])
                .unwrap(),
            BIOME_PLAINS
        );
    }

    #[test]
    fn pass20_json_definition_entry_decodes_resolves_and_samples() {
        // Fixed: the configurable-flat-biome document the
        // production caller cannot express today (it passes
        // only plains) decodes, resolves and samples desert.
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();
        let fixed = resolve_definition_json(
            r#"{"type":"minecraft:fixed","biome":"minecraft:desert"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut sampler = ResolvedBiomeSampler::new(&fixed, &climate, &erosion);
        assert_eq!(sampler.sample(&mut context, [7, 16, -3]).unwrap(), BIOME_DESERT);
        assert_eq!(
            possible_bedrock_ids_resolved(&fixed).unwrap(),
            vec![BIOME_DESERT]
        );

        // Checkerboard JSON (codec scale 0..=62) reaches the
        // same Horizon sample as the direct source.
        let board = resolve_definition_json(
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains","minecraft:desert"],"scale":0}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut board_sampler = ResolvedBiomeSampler::new(&board, &climate, &erosion);
        let mut direct =
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, BIOME_DESERT], 0).unwrap();
        for quart in [[0, 0, 0], [4, 0, 0], [0, 0, 8], [-4, 0, -4]] {
            assert_eq!(
                board_sampler.sample(&mut context, quart).unwrap(),
                direct
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                "quart {quart:?}"
            );
        }

        // the_end decodes only because the catalog carries
        // all five Java End names; wire id stays 9 and the
        // diagnostic variant survives.
        let end = resolve_definition_json(
            r#"{"type":"minecraft:the_end"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut end_sampler = ResolvedBiomeSampler::new(&end, &climate, &erosion);
        assert_eq!(end_sampler.sample(&mut context, [0, 16, 0]).unwrap(), 9);
        assert_eq!(
            end_sampler
                .end_biome_diagnostic(&mut context, [0, 16, 0])
                .unwrap()
                .biome,
            EndBiome::Center
        );

        // Bedrock alias spelling decodes and maps to the
        // real nether id, canonicalising on report.
        let hell = resolve_definition_json(
            r#"{"type":"minecraft:fixed","biome":"minecraft:hell"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        assert_eq!(
            possible_java_names_resolved(&hell).unwrap(),
            vec!["minecraft:nether_wastes".to_owned()]
        );

        // Refusals stay refusals: unknown biome, foreign
        // namespace, out-of-range scale, malformed JSON.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:nope"}"#,
            r#"{"type":"minecraft:fixed","biome":"velors:plains"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":63}"#,
            r#"{"type":"minecraft:fixed"}"#,
            "not json",
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }

        // Preset holder decodes (registered holder) and
        // `minecraft:overworld` resolves from the bundled
        // single-owner points table; neither honesty flag
        // flips (offsets unverified, erosion unproven).
        let preset = decode_definition(
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
        )
        .unwrap();
        assert!(
            resolve_definition(&preset, &BTreeMap::new(), 42)
                .is_ok()
        );
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);

        // Encode round-trips through Horizon's codec.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:desert"}"#,
            r#"{"type":"minecraft:the_end"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains","minecraft:desert"],"scale":0}"#,
        ] {
            let definition = decode_definition(json).unwrap();
            let encoded = encode_definition(&definition).unwrap();
            assert_eq!(decode_definition(&encoded).unwrap(), definition);
        }
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Fixed(
                "minecraft:nope".into()
            )),
            Err(BiomeSourceLaneError::Decode(_))
        ));
    }

    #[test]
    fn json_validation_refuses_empty_invalid_inline_and_null() {
        // Supervisor pass: Horizon's codec silently
        // substituted in three places — empty checkerboard
        // accepted (deferred to sampling), invalid inline
        // multi-noise falling back to `preset`, and `null`
        // treated as absent. All three refuse loudly now,
        // while the valid forms beside them still decode.
        use horizon_world::worldgen::biome_source::BiomeSet;

        // Empty checkerboard: plain list, holder-set object
        // resolving to no members, the one-call JSON entry,
        // a hand-built empty tag on resolve, and encode.
        for json in [
            r#"{"type":"minecraft:checkerboard","biomes":[]}"#,
            r#"{"type":"minecraft:checkerboard","biomes":[],"scale":0}"#,
            r#"{"type":"checkerboard","biomes":{"type":"neoforge:or","values":[]}}"#,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Checkerboard(
                        CheckerboardError::EmptyBiomes
                    ))
                ),
                "json {json}"
            );
            assert!(
                matches!(
                    resolve_definition_json(json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::Checkerboard(
                        CheckerboardError::EmptyBiomes
                    ))
                ),
                "json {json}"
            );
        }
        let empty_tag = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:empty".into(),
                members: vec![],
            },
            scale: 2,
        };
        assert!(matches!(
            resolve_definition(&empty_tag, &BTreeMap::new(), 42),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![]),
                scale: 2,
            }),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));

        // Invalid inline beside a valid preset: empty list,
        // unknown biome, malformed parameters, and the
        // checkerboard list shape all refuse instead of
        // silently decoding as the preset.
        let point = r#"{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":0.0}"#;
        for biomes in [
            "[]".to_owned(),
            format!(r#"[{{"parameters":{point},"biome":"minecraft:nope"}}]"#),
            r#"[{"parameters":{"temperature":0.0},"biome":"minecraft:plains"}]"#
                .to_owned(),
            r#"["minecraft:plains"]"#.to_owned(),
        ] {
            for kind in ["minecraft:multi_noise", "multi_noise"] {
                let json = format!(
                    r#"{{"type":"{kind}","biomes":{biomes},"preset":"minecraft:overworld"}}"#
                );
                assert!(
                    matches!(
                        decode_definition(&json),
                        Err(BiomeSourceLaneError::Decode(_))
                    ),
                    "json {json}"
                );
            }
        }
        // A valid inline list still wins over the preset
        // (Horizon's documented preference), and decodes
        // alone; the preset alone still decodes as preset.
        let valid_inline = format!(
            r#"[{{"parameters":{point},"biome":"minecraft:plains"}}]"#
        );
        for json in [
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":{valid_inline},"preset":"minecraft:overworld"}}"#
            ),
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":{valid_inline}}}"#
            ),
        ] {
            assert!(
                matches!(
                    decode_definition(&json),
                    Ok(BiomeSourceDefinition::MultiNoise(_))
                ),
                "json {json}"
            );
        }
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#
            ),
            Ok(BiomeSourceDefinition::Preset { .. })
        ));

        // Null is not absent: scale (would default to 2),
        // biomes beside a preset (would select the preset),
        // preset beside a valid inline list (would be
        // ignored), nested preset, fixed biome, type, a
        // checkerboard entry, and an inline offset.
        for json in [
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":null}"#.to_owned(),
            r#"{"type":"minecraft:multi_noise","biomes":null,"preset":"minecraft:overworld"}"#.to_owned(),
            format!(
                r#"{{"type":"minecraft:multi_noise","biomes":{valid_inline},"preset":null}}"#
            ),
            r#"{"type":"minecraft:multi_noise","preset":{"preset":null}}"#.to_owned(),
            r#"{"type":"minecraft:fixed","biome":null}"#.to_owned(),
            r#"{"type":null,"biome":"minecraft:plains"}"#.to_owned(),
            r#"{"type":"minecraft:checkerboard","biomes":[null]}"#.to_owned(),
            r#"{"type":"minecraft:multi_noise","biomes":[{"parameters":{"temperature":0.0,"humidity":0.0,"continentalness":0.0,"erosion":0.0,"depth":0.0,"weirdness":0.0,"offset":null},"biome":"minecraft:plains"}],"preset":"minecraft:overworld"}"#.to_owned(),
        ] {
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
        // Absent is still absent: no scale defaults to 2.
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"]}"#
            ),
            Ok(BiomeSourceDefinition::Checkerboard { scale: 2, .. })
        ));
    }

    #[test]
    fn pass21_try_sample_climate_refuses_non_overworld() {
        // Every non-overworld arm refuses fallibly instead
        // of panicking or fabricating an id.
        let climate5 = [0.0; 5];
        for mut source in [
            BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap(),
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS], 0).unwrap(),
            BedrockBiomeSource::end(),
        ] {
            assert!(matches!(
                source.try_sample_climate(climate5, 0.0),
                Err(BiomeSourceLaneError::NotOverworldSource)
            ));
            assert!(matches!(
                source.try_sample_cave_climate(climate5, 0.0),
                Err(BiomeSourceLaneError::NotOverworldSource)
            ));
        }

        // The overworld arm answers identically through the
        // fallible and panicking forms (tie state reset
        // between walks so the comparison is walk-order
        // independent), and the cave form is exactly the
        // cave filter over that same winner.
        let mut source = BedrockBiomeSource::overworld();
        let via_try = source.try_sample_climate(climate5, 0.0).unwrap();
        source.reset_previous();
        assert_eq!(source.sample_climate(climate5, 0.0), via_try);
        source.reset_previous();
        let cave = source.try_sample_cave_climate(climate5, 0.0).unwrap();
        assert_eq!(
            cave,
            if is_cave_biome(via_try) {
                Some(via_try)
            } else {
                None
            }
        );
        source.reset_previous();
        assert_eq!(source.sample_cave_climate(climate5, 0.0), cave);
    }

    #[test]
    fn block_columns_convert_through_quart_from_block() {
        // The block-position pub wrappers were deleted as
        // zero-caller; the retained contract is the quart
        // forms plus `biome_params::quart_from_block`
        // (Horizon's `block >> 2`, floor for negatives —
        // block -1 is quart -1, not the truncating `/ 4`
        // cell 0). Checkerboard scale 0: cell =
        // (qx>>2) + (qz>>2), euclid mod 2 over
        // [plains, desert], so block -1 answers desert
        // where a truncating conversion would answer
        // plains.
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();
        let board = resolve_definition_json(
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains","minecraft:desert"],"scale":0}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut sampler = ResolvedBiomeSampler::new(&board, &climate, &erosion);
        for (block, expected) in [
            ([0, 0, 0], BIOME_PLAINS),
            ([3, 0, 0], BIOME_PLAINS),
            ([-1, 0, 0], BIOME_DESERT),
            ([16, 0, 0], BIOME_DESERT),
            ([-16, 0, 0], BIOME_DESERT),
            ([-17, 0, 0], BIOME_PLAINS),
            ([0, 0, -1], BIOME_DESERT),
        ] {
            assert_eq!(
                sampler
                    .sample(&mut context, block.map(quart_from_block))
                    .unwrap(),
                expected,
                "block {block:?}"
            );
        }
        // Prepared form: stateless arm prepares None and
        // still answers at the converted cell.
        assert!(sampler
            .prepare_volume(&mut context, [0, 0, 0], [1, 1, 1])
            .unwrap()
            .is_none());
        assert_eq!(
            sampler
                .sample_prepared(
                    &mut context,
                    None,
                    [-1, 0, 0].map(quart_from_block),
                )
                .unwrap(),
            BIOME_DESERT
        );
        // Non-End diagnostic refuses, and an empty
        // checkerboard refuses at resolve (below).
        assert!(matches!(
            sampler.end_biome_diagnostic(
                &mut context,
                [0, 64, 0].map(quart_from_block)
            ),
            Err(BiomeSourceLaneError::NotEndSource)
        ));
        use horizon_world::worldgen::biome_source::BiomeSet;
        // Re-pinned 2026-12-17: an empty checkerboard used
        // to resolve by bypassing this lane (Horizon
        // directly) and only error/report empty at
        // sample/report time, but
        // `CheckerboardBiomeSource::new` now intentionally
        // refuses it at construction (fail-closed, pinned
        // by its own test in
        // crates/horizon-world/src/worldgen/biome_source.rs),
        // so no resolved empty source exists to sample or
        // report. The refusal itself is the pin: resolve
        // errors `EmptyBiomes`, never a substituted biome
        // or an empty report.
        assert!(matches!(
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![]),
                scale: 2,
            }
            .resolve(&BTreeMap::new(), 42),
            Err(BiomeSourceError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));

        // End diagnostic at converted block columns:
        // centre column samples no erosion; far column
        // reports the converted quart and Horizon's
        // chunk-centre erosion sample.
        let end = resolve_definition_json(
            r#"{"type":"minecraft:the_end"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut end_sampler = ResolvedBiomeSampler::new(&end, &climate, &erosion);
        let centre = end_sampler
            .end_biome_diagnostic(&mut context, [0, 64, 0].map(quart_from_block))
            .unwrap();
        assert_eq!(centre.biome, EndBiome::Center);
        assert_eq!(centre.quart, [0, 16, 0]);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_samples, 0);
        let far = end_sampler
            .end_biome_diagnostic(
                &mut context,
                [1200, 64, 0].map(quart_from_block),
            )
            .unwrap();
        assert_eq!(far.biome, EndBiome::Highlands); // erosion 0.3 > 0.25
        assert_eq!(far.quart, [300, 16, 0]);
        assert_eq!(far.erosion, Some(0.3));
        assert_eq!(far.erosion_position, Some([1208, 64, 8]));
        assert_eq!(far.erosion_samples, 1);
        assert_eq!(far.bedrock_id(), 9);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn pass23_raw_id_validation_and_alias_canonicalisation() {
        // Unknown raw ids refuse at construction, naming
        // the id: invented, negative, and a gap in the
        // Bedrock table (50, between 49 and 129) alike.
        // Id 10 is NOT a gap: `BIOME_NAMES` carries
        // (10, "legacy_frozen_ocean"), so `fixed(10)`
        // constructs and reports that name (pinned in
        // the table-only loop below).
        for id in [9999, -1, 50] {
            assert!(matches!(
                BedrockBiomeSource::fixed(id),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got)) if got == id
            ), "fixed {id}");
            assert!(matches!(
                BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, id], 0),
                Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got)) if got == id
            ), "checkerboard {id}");
        }
        // Empty checkerboard refuses at construction
        // (Horizon would defer it to every sample).
        assert!(matches!(
            BedrockBiomeSource::checkerboard(vec![], 2),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));

        // Ids only `commands::BIOME_NAMES` carries (the
        // legacy 10, hill / deep variants) are valid,
        // sample as themselves, and report their name via
        // the `java_name_for_id` fallback — canonical
        // where one exists; 10 has none and keeps the
        // table spelling `legacy_frozen_ocean`. By id
        // and by name.
        for (id, name) in [
            (10, "minecraft:legacy_frozen_ocean"),
            (17, "minecraft:desert_hills"),
            (41, "minecraft:deep_warm_ocean"),
        ] {
            let mut by_id = BedrockBiomeSource::fixed(id).unwrap();
            assert_eq!(
                by_id.sample_quart([0, 0, 0], &mut SampleInputs::none()).unwrap(),
                id
            );
            assert_eq!(by_id.possible_bedrock_ids(), vec![id]);
            assert_eq!(by_id.possible_java_names(), vec![name.to_owned()]);
            let by_name = fixed_java_name(name).unwrap();
            assert_eq!(by_name.possible_bedrock_ids(), vec![id]);
        }
        // fixed(10) legacy truth, literal (not only via
        // the table loops above, which would shrink with
        // the table): `BIOME_NAMES` carries exactly one
        // (10, "legacy_frozen_ocean") row, and 10 is its
        // own biome -- never an alias of `frozen_ocean`
        // (46), the canonicalisation a rename pass would
        // most plausibly invent for it. Every entry point
        // keeps the two apart and reports 10 under the
        // table spelling, since it has no Java name.
        assert!(BIOME_NAMES.contains(&(10, "legacy_frozen_ocean")));
        assert_eq!(
            BIOME_NAMES.iter().filter(|(id, _)| *id == 10).count(),
            1
        );
        assert_eq!(
            BIOME_NAMES
                .iter()
                .filter(|(_, name)| *name == "legacy_frozen_ocean")
                .count(),
            1
        );
        for spelling in [
            "legacy_frozen_ocean",
            ":legacy_frozen_ocean",
            "minecraft:legacy_frozen_ocean",
        ] {
            assert_eq!(bedrock_id_for_name(spelling).unwrap(), 10, "{spelling}");
        }
        assert_eq!(bedrock_id_for_name("frozen_ocean").unwrap(), 46);
        assert_eq!(
            java_name_for_id(10).as_deref(),
            Some("minecraft:legacy_frozen_ocean")
        );
        assert_eq!(
            java_name_for_id(46).as_deref(),
            Some("minecraft:frozen_ocean")
        );
        let mut legacy = BedrockBiomeSource::fixed(10).unwrap();
        assert_eq!(legacy.try_possible_bedrock_ids().unwrap(), vec![10]);
        assert_eq!(
            legacy.try_possible_java_names().unwrap(),
            vec!["minecraft:legacy_frozen_ocean".to_owned()]
        );
        assert!(legacy.possible_end_variants().is_empty());
        assert_eq!(
            legacy.try_possible_end_variants().unwrap(),
            Vec::<EndBiome>::new()
        );
        assert_eq!(legacy.checkerboard_members(), None);
        assert_eq!(legacy.checkerboard_canonical_members().unwrap(), None);
        for quart in [[0, 0, 0], [i32::MIN, 0, i32::MAX], [7, -64, -7]] {
            assert_eq!(
                legacy.sample_quart(quart, &mut SampleInputs::none()).unwrap(),
                10,
                "quart {quart:?}"
            );
        }
        let report = legacy
            .sample_quart_report([0, 0, 0], &mut SampleInputs::none())
            .unwrap();
        assert_eq!(report.bedrock_id, 10);
        assert_eq!(report.end_variant, None);
        legacy.reset_previous();
        assert_eq!(legacy.try_reset_previous().unwrap(), ());
        assert_eq!(
            legacy.sample_quart([0, 0, 0], &mut SampleInputs::none()).unwrap(),
            10
        );
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(
                10,
                &[[0, 0, 0], [i32::MIN, 0, i32::MAX]],
            )
            .unwrap(),
            vec![10, 10]
        );
        assert_eq!(
            BedrockBiomeSource::fixed_biomes_at_quarts(10, &[]).unwrap(),
            Vec::<i32>::new()
        );
        for value in [
            "10",
            "legacy_frozen_ocean",
            ":legacy_frozen_ocean",
            " minecraft:legacy_frozen_ocean ",
        ] {
            let from_config = BedrockBiomeSource::flat_from_config(value).unwrap();
            assert_eq!(from_config.possible_bedrock_ids(), vec![10], "{value:?}");
            assert_eq!(
                from_config.possible_java_names(),
                vec!["minecraft:legacy_frozen_ocean".to_owned()],
                "{value:?}"
            );
        }
        let legacy_board =
            BedrockBiomeSource::checkerboard(vec![10, 46, 10], 0).unwrap();
        assert_eq!(legacy_board.checkerboard_members(), Some(&[10, 46, 10][..]));
        assert_eq!(legacy_board.possible_bedrock_ids(), vec![10, 46]);
        assert_eq!(
            legacy_board.possible_java_names(),
            vec![
                "minecraft:legacy_frozen_ocean".to_owned(),
                "minecraft:frozen_ocean".to_owned(),
            ]
        );
        assert_eq!(
            legacy_board.checkerboard_canonical_members().unwrap(),
            Some(vec![
                "minecraft:legacy_frozen_ocean".to_owned(),
                "minecraft:frozen_ocean".to_owned(),
                "minecraft:legacy_frozen_ocean".to_owned(),
            ])
        );
        // Definition routes keep the spelling too: decode
        // (bare and namespaced), encode, and resolve all
        // stay `legacy_frozen_ocean` / id 10, never
        // rewritten to `frozen_ocean` / 46.
        for json in [
            r#"{"type":"minecraft:fixed","biome":"legacy_frozen_ocean"}"#,
            r#"{"type":"minecraft:fixed","biome":"minecraft:legacy_frozen_ocean"}"#,
        ] {
            assert_eq!(
                decode_definition(json).unwrap(),
                BiomeSourceDefinition::Fixed(
                    "minecraft:legacy_frozen_ocean".to_owned()
                ),
                "json {json}"
            );
        }
        let encoded = encode_definition(&BiomeSourceDefinition::Fixed(
            "legacy_frozen_ocean".to_owned(),
        ))
        .unwrap();
        assert!(
            encoded.contains("\"minecraft:legacy_frozen_ocean\""),
            "encoded {encoded}"
        );
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            BiomeSourceDefinition::Fixed(
                "minecraft:legacy_frozen_ocean".to_owned()
            )
        );
        let resolved = resolve_definition(
            &BiomeSourceDefinition::Fixed(
                "minecraft:legacy_frozen_ocean".to_owned(),
            ),
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        assert_eq!(possible_bedrock_ids_resolved(&resolved).unwrap(), vec![10]);
        assert_eq!(
            possible_java_names_resolved(&resolved).unwrap(),
            vec!["minecraft:legacy_frozen_ocean".to_owned()]
        );
        // Remaining literal routes for fixed(10), pinned
        // by value so no route can quietly fold it into
        // `frozen_ocean` (46): canonicalisation, the
        // by-name constructor, the End refusal, and the
        // checkerboard / JSON definition routes.
        for spelling in [
            "legacy_frozen_ocean",
            ":legacy_frozen_ocean",
            "minecraft:legacy_frozen_ocean",
        ] {
            assert_eq!(
                canonical_biome_name(spelling),
                "minecraft:legacy_frozen_ocean",
                "{spelling}"
            );
            let mut by_name = fixed_java_name(spelling).unwrap();
            assert_eq!(
                by_name
                    .sample_quart([0, 0, 0], &mut SampleInputs::none())
                    .unwrap(),
                10,
                "{spelling}"
            );
            assert_eq!(by_name.possible_bedrock_ids(), vec![10]);
            assert_eq!(
                by_name.possible_java_names(),
                vec!["minecraft:legacy_frozen_ocean".to_owned()]
            );
        }
        assert_eq!(
            canonical_biome_name("frozen_ocean"),
            "minecraft:frozen_ocean"
        );
        assert!(matches!(
            legacy.end_biome_quart([0, 0, 0], &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::NotEndSource)
        ));
        assert!(matches!(
            legacy.end_biome_diagnostic_quart(
                [0, 0, 0],
                &mut SampleInputs::none()
            ),
            Err(BiomeSourceLaneError::NotEndSource)
        ));
        let legacy_board_def = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:legacy_frozen_ocean".to_owned(),
                "minecraft:frozen_ocean".to_owned(),
                "minecraft:legacy_frozen_ocean".to_owned(),
            ]),
            scale: 0,
        };
        assert_eq!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["legacy_frozen_ocean","minecraft:frozen_ocean",":legacy_frozen_ocean"],"scale":0}"#
            )
            .unwrap(),
            legacy_board_def
        );
        let encoded_board = encode_definition(&legacy_board_def).unwrap();
        assert_eq!(
            encoded_board.matches("minecraft:legacy_frozen_ocean").count(),
            2,
            "encoded {encoded_board}"
        );
        assert_eq!(
            encoded_board.matches("minecraft:frozen_ocean").count(),
            1,
            "encoded {encoded_board}"
        );
        assert_eq!(
            decode_definition(&encoded_board).unwrap(),
            legacy_board_def
        );
        let resolved_board =
            resolve_definition(&legacy_board_def, &BTreeMap::new(), 42)
                .unwrap();
        // Resolved reports sort by canonical name
        // (Horizon's `BTreeSet` order; definition order
        // is already lost there), unlike the direct
        // source's first-occurrence order above:
        // `frozen_ocean` (46) sorts before
        // `legacy_frozen_ocean` (10).
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved_board).unwrap(),
            vec![46, 10]
        );
        assert_eq!(
            possible_java_names_resolved(&resolved_board).unwrap(),
            vec![
                "minecraft:frozen_ocean".to_owned(),
                "minecraft:legacy_frozen_ocean".to_owned(),
            ]
        );
        let resolved_json = resolve_definition_json(
            r#"{"type":"minecraft:fixed","biome":"legacy_frozen_ocean"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved_json).unwrap(),
            vec![10]
        );
        assert_eq!(
            possible_java_names_resolved(&resolved_json).unwrap(),
            vec!["minecraft:legacy_frozen_ocean".to_owned()]
        );
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.3);
        let mut context = SamplerContext::default();
        assert_eq!(
            sample_resolved(
                &resolved_json,
                &climate,
                &erosion,
                &mut context,
                [i32::MIN, 0, i32::MAX],
            )
            .unwrap(),
            10
        );
        let board =
            BedrockBiomeSource::checkerboard(vec![17, 41, BIOME_HELL], 0).unwrap();
        assert_eq!(board.possible_bedrock_ids(), vec![17, 41, BIOME_HELL]);
        assert_eq!(
            board.possible_java_names(),
            vec![
                "minecraft:desert_hills".to_owned(),
                "minecraft:deep_warm_ocean".to_owned(),
                "minecraft:nether_wastes".to_owned(),
            ]
        );

        // Every id in the validation table constructs,
        // names, and round-trips name -> id.
        // `BIOME_NAMES` carries the Bedrock spellings
        // for 8 / 178 / 15 (`hell` / `soulsand_valley`
        // / `mushroom_island_shore`);
        // `possible_java_names` reports the canonical
        // Java names for those ids, never the
        // Bedrock aliases (pass23 exhaustive canonical
        // special-case, as in the production-arms
        // possible-reports pin).
        for (id, name) in BIOME_NAMES {
            let source = BedrockBiomeSource::fixed(*id).unwrap();
            // Canonical Java names where they differ
            // from the shipped Bedrock spelling in
            // `BIOME_NAMES` (23 ids, exact literals as
            // in the possible-reports pins).
            let expected_name = match *id {
                3 => "minecraft:windswept_hills".to_owned(),
                6 => "minecraft:swamp".to_owned(),
                8 => "minecraft:nether_wastes".to_owned(),
                12 => "minecraft:snowy_plains".to_owned(),
                13 => "minecraft:snowy_mountains".to_owned(),
                14 => "minecraft:mushroom_fields".to_owned(),
                15 => {
                    "minecraft:mushroom_field_shore".to_owned()
                }
                23 => "minecraft:sparse_jungle".to_owned(),
                25 => "minecraft:stony_shore".to_owned(),
                26 => "minecraft:snowy_beach".to_owned(),
                29 => "minecraft:dark_forest".to_owned(),
                30 => "minecraft:snowy_taiga".to_owned(),
                32 => {
                    "minecraft:old_growth_pine_taiga".to_owned()
                }
                34 => "minecraft:windswept_forest".to_owned(),
                37 => "minecraft:badlands".to_owned(),
                38 => "minecraft:wooded_badlands".to_owned(),
                131 => {
                    "minecraft:windswept_gravelly_hills"
                        .to_owned()
                }
                140 => "minecraft:ice_spikes".to_owned(),
                155 => {
                    "minecraft:old_growth_birch_forest"
                        .to_owned()
                }
                160 => {
                    "minecraft:old_growth_spruce_taiga"
                        .to_owned()
                }
                163 => "minecraft:windswept_savanna".to_owned(),
                165 => "minecraft:eroded_badlands".to_owned(),
                178 => "minecraft:soul_sand_valley".to_owned(),
                _ => format!("minecraft:{name}"),
            };
            assert_eq!(
                source.possible_java_names(),
                vec![expected_name],
                "id {id}"
            );
            assert_eq!(bedrock_id_for_name(name).unwrap(), *id, "name {name}");
        }

        // Decode canonicalises Bedrock aliases (and bare
        // spellings) in fixed and checkerboard definitions,
        // so alias and canonical documents decode equal.
        for (json, canonical) in [
            (
                r#"{"type":"minecraft:fixed","biome":"minecraft:hell"}"#,
                "minecraft:nether_wastes",
            ),
            (
                r#"{"type":"minecraft:fixed","biome":"hell"}"#,
                "minecraft:nether_wastes",
            ),
            (
                r#"{"type":"minecraft:fixed","biome":"minecraft:soulsand_valley"}"#,
                "minecraft:soul_sand_valley",
            ),
            (
                r#"{"type":"minecraft:fixed","biome":"minecraft:mushroom_island_shore"}"#,
                "minecraft:mushroom_field_shore",
            ),
            (
                r#"{"type":"minecraft:fixed","biome":"mushroom_field_shore"}"#,
                "minecraft:mushroom_field_shore",
            ),
        ] {
            assert_eq!(
                decode_definition(json).unwrap(),
                BiomeSourceDefinition::Fixed(canonical.to_owned()),
                "json {json}"
            );
        }
        assert_eq!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:hell","minecraft:soulsand_valley","minecraft:mushroom_island_shore"],"scale":0}"#
            )
            .unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:mushroom_field_shore".to_owned(),
                ]),
                scale: 0,
            }
        );

        // Encode canonicalises before encoding: a hand-built
        // definition naming either Bedrock alias (namespaced
        // or bare) encodes to the canonical name only, and
        // the encoded document re-decodes to the canonical
        // definition.
        for (alias, canonical) in [
            ("minecraft:hell", "minecraft:nether_wastes"),
            ("hell", "minecraft:nether_wastes"),
            (
                "minecraft:soulsand_valley",
                "minecraft:soul_sand_valley",
            ),
            ("soulsand_valley", "minecraft:soul_sand_valley"),
            (
                "minecraft:mushroom_island_shore",
                "minecraft:mushroom_field_shore",
            ),
            (
                "mushroom_island_shore",
                "minecraft:mushroom_field_shore",
            ),
        ] {
            let encoded = encode_definition(&BiomeSourceDefinition::Fixed(
                alias.to_owned(),
            ))
            .unwrap();
            assert!(
                encoded.contains(canonical),
                "alias {alias} encoded {encoded}"
            );
            assert!(
                !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley")
                    && !encoded.contains("mushroom_island_shore"),
                "alias {alias} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                BiomeSourceDefinition::Fixed(canonical.to_owned()),
                "alias {alias} encoded {encoded}"
            );
        }
        // Both aliases together in a checkerboard likewise
        // encode canonical and round-trip.
        let encoded = encode_definition(&BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:hell".to_owned(),
                "minecraft:soulsand_valley".to_owned(),
            ]),
            scale: 0,
        })
        .unwrap();
        assert!(
            !encoded.contains("hell")
                && !encoded.contains("soulsand_valley"),
            "checkerboard encoded {encoded}"
        );
        assert_eq!(
            decode_definition(&encoded).unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                ]),
                scale: 0,
            }
        );
        // A commands-table-only name decodes, resolves and
        // samples its real id.
        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();
        let hills = resolve_definition_json(
            r#"{"type":"minecraft:fixed","biome":"minecraft:desert_hills"}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut sampler = ResolvedBiomeSampler::new(&hills, &climate, &erosion);
        assert_eq!(sampler.sample(&mut context, [0, 16, 0]).unwrap(), 17);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn pass24_encode_canonicalises_preset_registered_mapped_aliases() {
        // Preset: bare / empty-namespace spellings encode
        // to the canonical holder, byte-identical to
        // encoding the canonical definition, in both the
        // holder and inline shapes — the same identifier
        // resolve's preset-table expansion accepts.
        for inline in [false, true] {
            let canonical = BiomeSourceDefinition::Preset {
                name: "minecraft:overworld".to_owned(),
                inline,
            };
            let canonical_encoded = encode_definition(&canonical).unwrap();
            for alias in ["overworld", ":overworld"] {
                let encoded = encode_definition(&BiomeSourceDefinition::Preset {
                    name: alias.to_owned(),
                    inline,
                })
                .unwrap();
                assert_eq!(encoded, canonical_encoded, "alias {alias}");
                assert!(
                    encoded.contains("minecraft:overworld")
                        && !encoded.contains("\"overworld\"")
                        && !encoded.contains("\":overworld\""),
                    "alias {alias} encoded {encoded}"
                );
                assert_eq!(decode_definition(&encoded).unwrap(), canonical);
            }
        }
        // A foreign preset namespace is a different preset:
        // canonicalisation leaves it, the codec refuses it.
        assert_eq!(
            canonicalise_definition(BiomeSourceDefinition::Preset {
                name: "velors:overworld".to_owned(),
                inline: false,
            }),
            BiomeSourceDefinition::Preset {
                name: "velors:overworld".to_owned(),
                inline: false,
            }
        );
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Preset {
                name: "velors:overworld".to_owned(),
                inline: false,
            }),
            Err(BiomeSourceLaneError::Decode(_))
        ));

        // Registered: bare / empty-namespace ids
        // canonicalise to `minecraft:` (Horizon's decode
        // normalisation), a foreign mod id is untouched.
        // No mod source is installed in this tree, so
        // encoding refuses — naming the canonical id,
        // never inventing a registration to succeed.
        for alias in ["chaos", ":chaos"] {
            assert_eq!(
                canonicalise_definition(BiomeSourceDefinition::Registered(
                    alias.to_owned()
                )),
                BiomeSourceDefinition::Registered(
                    "minecraft:chaos".to_owned()
                ),
                "alias {alias}"
            );
            let err = encode_definition(&BiomeSourceDefinition::Registered(
                alias.to_owned(),
            ))
            .unwrap_err();
            assert!(
                format!("{err:?}").contains("minecraft:chaos"),
                "alias {alias} err {err:?}"
            );
        }
        assert_eq!(
            canonicalise_definition(BiomeSourceDefinition::Registered(
                "modid:chaos".to_owned()
            )),
            BiomeSourceDefinition::Registered("modid:chaos".to_owned())
        );

        // Checkerboard tag names canonicalise the same
        // way (members already did); encoding still
        // refuses, as this catalog registers no tags.
        assert_eq!(
            canonicalise_definition(BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "is_overworld".to_owned(),
                    members: vec!["hell".to_owned()],
                },
                scale: 2,
            }),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_overworld".to_owned(),
                    members: vec!["minecraft:nether_wastes".to_owned()],
                },
                scale: 2,
            }
        );

        // Mapped: no mapper type is installed in this
        // tree, so a mapped definition cannot be
        // constructed or decoded here to pin its
        // nested-base flush directly — that flush is
        // `canonicalise_definition` recursing through
        // `MappedBiomeSource::map_base`, pinned where a
        // `Mapped` can be constructed by the codec test
        // `map_base_flushes_nested_aliases_preserving_mapper`
        // (both aliases, id/config/known-biomes intact),
        // composed with the alias arms pinned above. A
        // mapped document still refuses here rather than
        // resolving against an invented mapper.
        // (Installing a global mapper to test this would
        // pollute every other test.)
        assert!(matches!(
            decode_definition(
                r#"{"type":"modid:mapper","base":{"type":"minecraft:fixed","biome":"minecraft:hell"},"config":{}}"#
            ),
            Err(BiomeSourceLaneError::Decode(_))
        ));
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn encode_alias_round_trip_for_every_mapped_base_arm() {
        // Supervisor finding (pass25): a Bedrock alias
        // nested under `Mapped` was not flushed on encode
        // while the docs claimed the round-trip flushed
        // it — `canonicalise_definition` left the mapped
        // base untouched, so decode + re-encode returned
        // `minecraft:hell` verbatim. The flush is now
        // structural: `canonicalise_definition` recurses
        // through `MappedBiomeSource::map_base`, applying
        // itself to the nested base before Horizon's
        // codec encodes it. A `Mapped` still cannot be
        // constructed in this lane (private fields, no
        // mapper installed, and installing the global
        // mapper registry would pollute every other
        // test), so this pins the exact transform
        // `map_base` applies, for every biome-name-bearing
        // arm a mapped base can hold, composed with the
        // codec-side `map_base` test named above: alias
        // and canonical twins canonicalise equal, encode
        // byte-identical with no alias spelling surviving,
        // and the encoded document re-decodes to the
        // canonical definition (full round-trip).
        use horizon_world::worldgen::climate::{Parameter, ParameterPoint};

        let point = |temperature: Parameter| ParameterPoint {
            coordinates: [
                temperature,
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
                Parameter::new(-10_000, 10_000),
            ],
            offset: 0,
        };
        let pairs = [
            (
                BiomeSourceDefinition::Fixed("minecraft:hell".to_owned()),
                BiomeSourceDefinition::Fixed(
                    "minecraft:nether_wastes".to_owned(),
                ),
            ),
            (
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:hell".to_owned(),
                        "minecraft:soulsand_valley".to_owned(),
                    ]),
                    scale: 0,
                },
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:nether_wastes".to_owned(),
                        "minecraft:soul_sand_valley".to_owned(),
                    ]),
                    scale: 0,
                },
            ),
            (
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, 0)),
                        "minecraft:hell".to_owned(),
                    ),
                    (
                        point(Parameter::new(0, 10_000)),
                        "minecraft:soulsand_valley".to_owned(),
                    ),
                ]),
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, 0)),
                        "minecraft:nether_wastes".to_owned(),
                    ),
                    (
                        point(Parameter::new(0, 10_000)),
                        "minecraft:soul_sand_valley".to_owned(),
                    ),
                ]),
            ),
        ];
        for (alias, canonical) in pairs {
            // The transform `map_base` applies to a nested
            // base flushes both aliases to the canonical
            // twin, exactly as at the top level.
            assert_eq!(
                canonicalise_definition(alias.clone()),
                canonical,
                "alias {alias:?}"
            );
            let encoded = encode_definition(&alias).unwrap();
            assert_eq!(
                encoded,
                encode_definition(&canonical).unwrap(),
                "alias {alias:?} encoded {encoded}"
            );
            assert!(
                !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley"),
                "alias {alias:?} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                canonical,
                "alias {alias:?} encoded {encoded}"
            );
        }
        // The remaining arms a mapped base can hold, so
        // "every arm" is literal: bare / empty-namespace
        // biome-alias spellings flush like the namespaced
        // ones above, and the identifier-alias arms
        // (preset / registered / checkerboard tag) flush
        // through the same `map_base` transform. Preset
        // and End encode + re-decode round-trip; tag and
        // registered still refuse (no tags / mod sources
        // installed), but the refusal names the canonical
        // spelling, proving no alias leaked into encode.
        for (alias, canonical) in [
            ("hell", "minecraft:nether_wastes"),
            (":hell", "minecraft:nether_wastes"),
            ("soulsand_valley", "minecraft:soul_sand_valley"),
            (":soulsand_valley", "minecraft:soul_sand_valley"),
        ] {
            let alias = BiomeSourceDefinition::Fixed(alias.to_owned());
            let canonical =
                BiomeSourceDefinition::Fixed(canonical.to_owned());
            assert_eq!(canonicalise_definition(alias.clone()), canonical);
            let encoded = encode_definition(&alias).unwrap();
            assert_eq!(encoded, encode_definition(&canonical).unwrap());
            assert!(
                !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley"),
                "alias {alias:?} encoded {encoded}"
            );
            assert_eq!(decode_definition(&encoded).unwrap(), canonical);
        }
        for inline in [false, true] {
            let canonical = BiomeSourceDefinition::Preset {
                name: "minecraft:overworld".to_owned(),
                inline,
            };
            for alias in ["overworld", ":overworld"] {
                let alias = BiomeSourceDefinition::Preset {
                    name: alias.to_owned(),
                    inline,
                };
                assert_eq!(
                    canonicalise_definition(alias.clone()),
                    canonical
                );
                let encoded = encode_definition(&alias).unwrap();
                assert_eq!(
                    encoded,
                    encode_definition(&canonical).unwrap()
                );
                assert_eq!(decode_definition(&encoded).unwrap(), canonical);
            }
        }
        assert_eq!(
            canonicalise_definition(BiomeSourceDefinition::End),
            BiomeSourceDefinition::End
        );
        assert_eq!(
            decode_definition(
                &encode_definition(&BiomeSourceDefinition::End).unwrap()
            )
            .unwrap(),
            BiomeSourceDefinition::End
        );
        let canonical_tag = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:is_overworld".to_owned(),
                members: vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                ],
            },
            scale: 2,
        };
        for tag_name in ["is_overworld", "#is_overworld", ":is_overworld"] {
            let alias = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: tag_name.to_owned(),
                    members: vec![
                        "hell".to_owned(),
                        "minecraft:soulsand_valley".to_owned(),
                    ],
                },
                scale: 2,
            };
            assert_eq!(canonicalise_definition(alias.clone()), canonical_tag);
            assert!(
                matches!(
                    encode_definition(&alias),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_overworld"
                ),
                "tag {tag_name}"
            );
        }
        for alias in ["chaos", ":chaos"] {
            let alias =
                BiomeSourceDefinition::Registered(alias.to_owned());
            assert_eq!(
                canonicalise_definition(alias.clone()),
                BiomeSourceDefinition::Registered(
                    "minecraft:chaos".to_owned()
                )
            );
            let err = encode_definition(&alias).unwrap_err();
            assert!(
                format!("{err:?}").contains("minecraft:chaos"),
                "alias {alias:?} err {err:?}"
            );
        }
        // The third Bedrock alias
        // (`mushroom_island_shore`) and bare /
        // empty-namespace spellings inside the composite
        // arms, not only `Fixed`: every name-bearing arm
        // a mapped base can hold flushes all three
        // aliases through the same `map_base` transform,
        // encodes byte-identical to its canonical twin
        // with no alias spelling surviving, and
        // re-decodes to the canonical definition.
        let bare_pairs = [
            (
                BiomeSourceDefinition::Fixed(
                    ":mushroom_island_shore".to_owned(),
                ),
                BiomeSourceDefinition::Fixed(
                    "minecraft:mushroom_field_shore".to_owned(),
                ),
            ),
            (
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "hell".to_owned(),
                        ":soulsand_valley".to_owned(),
                        "minecraft:mushroom_island_shore".to_owned(),
                    ]),
                    scale: 0,
                },
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:nether_wastes".to_owned(),
                        "minecraft:soul_sand_valley".to_owned(),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ]),
                    scale: 0,
                },
            ),
            (
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        "hell".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        ":soulsand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        "mushroom_island_shore".to_owned(),
                    ),
                ]),
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        "minecraft:nether_wastes".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        "minecraft:soul_sand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ),
                ]),
            ),
        ];
        for (alias, canonical) in bare_pairs {
            assert_eq!(
                canonicalise_definition(alias.clone()),
                canonical,
                "alias {alias:?}"
            );
            let encoded = encode_definition(&alias).unwrap();
            assert_eq!(
                encoded,
                encode_definition(&canonical).unwrap(),
                "alias {alias:?} encoded {encoded}"
            );
            assert!(
                !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley")
                    && !encoded.contains("mushroom_island_shore"),
                "alias {alias:?} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                canonical,
                "alias {alias:?} encoded {encoded}"
            );
        }
        // Third-pair spelling rotation in the composite
        // arms: the pins above reach the third Bedrock
        // alias (`mushroom_island_shore` ->
        // `mushroom_field_shore`) as `minecraft:` in
        // Checkerboard and bare in MultiNoise, and only
        // `:`-spelled in Fixed, so a composite arm that
        // flushed that alias in just the spelling it was
        // first pinned in would pass. Rotate all three
        // aliases through all three spellings (bare /
        // `:` / `minecraft:`) in both composite arms,
        // and complete the Fixed spellings: every twin
        // canonicalises equal, encodes byte-identical
        // with no alias spelling surviving, and
        // re-decodes to the canonical definition.
        let third_pairs = [
            (
                BiomeSourceDefinition::Fixed(
                    "mushroom_island_shore".to_owned(),
                ),
                BiomeSourceDefinition::Fixed(
                    "minecraft:mushroom_field_shore".to_owned(),
                ),
            ),
            (
                BiomeSourceDefinition::Fixed(
                    "minecraft:mushroom_island_shore".to_owned(),
                ),
                BiomeSourceDefinition::Fixed(
                    "minecraft:mushroom_field_shore".to_owned(),
                ),
            ),
            (
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:hell".to_owned(),
                        "soulsand_valley".to_owned(),
                        "mushroom_island_shore".to_owned(),
                    ]),
                    scale: 0,
                },
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:nether_wastes".to_owned(),
                        "minecraft:soul_sand_valley".to_owned(),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ]),
                    scale: 0,
                },
            ),
            (
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        ":hell".to_owned(),
                        "minecraft:soulsand_valley".to_owned(),
                        ":mushroom_island_shore".to_owned(),
                    ]),
                    scale: 0,
                },
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(vec![
                        "minecraft:nether_wastes".to_owned(),
                        "minecraft:soul_sand_valley".to_owned(),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ]),
                    scale: 0,
                },
            ),
            (
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        "minecraft:hell".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        "soulsand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        ":mushroom_island_shore".to_owned(),
                    ),
                ]),
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        "minecraft:nether_wastes".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        "minecraft:soul_sand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ),
                ]),
            ),
            (
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        ":hell".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        "minecraft:soulsand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        "minecraft:mushroom_island_shore".to_owned(),
                    ),
                ]),
                BiomeSourceDefinition::MultiNoise(vec![
                    (
                        point(Parameter::new(-10_000, -3_333)),
                        "minecraft:nether_wastes".to_owned(),
                    ),
                    (
                        point(Parameter::new(-3_333, 3_333)),
                        "minecraft:soul_sand_valley".to_owned(),
                    ),
                    (
                        point(Parameter::new(3_333, 10_000)),
                        "minecraft:mushroom_field_shore".to_owned(),
                    ),
                ]),
            ),
        ];
        for (alias, canonical) in third_pairs {
            assert_eq!(
                canonicalise_definition(alias.clone()),
                canonical,
                "alias {alias:?}"
            );
            let encoded = encode_definition(&alias).unwrap();
            assert_eq!(
                encoded,
                encode_definition(&canonical).unwrap(),
                "alias {alias:?} encoded {encoded}"
            );
            assert!(
                !encoded.contains("hell")
                    && !encoded.contains("soulsand_valley")
                    && !encoded.contains("mushroom_island_shore"),
                "alias {alias:?} encoded {encoded}"
            );
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                canonical,
                "alias {alias:?} encoded {encoded}"
            );
        }
        // Tag arm, remaining tag spellings and member
        // spellings: `#minecraft:` / `#:` prefixes and
        // bare members for all three aliases flush to
        // the canonical tag; encode still refuses (no
        // tags installed) naming the canonical tag.
        let canonical_tag3 = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:is_overworld".to_owned(),
                members: vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:mushroom_field_shore".to_owned(),
                ],
            },
            scale: 2,
        };
        for tag_name in ["#minecraft:is_overworld", "#:is_overworld"] {
            let alias = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: tag_name.to_owned(),
                    members: vec![
                        ":hell".to_owned(),
                        "soulsand_valley".to_owned(),
                        "mushroom_island_shore".to_owned(),
                    ],
                },
                scale: 2,
            };
            assert_eq!(
                canonicalise_definition(alias.clone()),
                canonical_tag3,
                "tag {tag_name}"
            );
            assert!(
                matches!(
                    encode_definition(&alias),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_overworld"
                ),
                "tag {tag_name}"
            );
        }
        // Identifier arms do not cross-apply the biome
        // alias map: a preset / registered name spelled
        // like a Bedrock biome alias only gains the
        // `minecraft:` namespace, never the canonical
        // biome name, and the registered refusal names
        // that spelling.
        assert_eq!(
            canonicalise_definition(BiomeSourceDefinition::Preset {
                name: "mushroom_island_shore".to_owned(),
                inline: false,
            }),
            BiomeSourceDefinition::Preset {
                name: "minecraft:mushroom_island_shore".to_owned(),
                inline: false,
            }
        );
        let registered_alias = BiomeSourceDefinition::Registered(
            ":mushroom_island_shore".to_owned(),
        );
        assert_eq!(
            canonicalise_definition(registered_alias.clone()),
            BiomeSourceDefinition::Registered(
                "minecraft:mushroom_island_shore".to_owned()
            )
        );
        let err = encode_definition(&registered_alias).unwrap_err();
        assert!(
            format!("{err:?}")
                .contains("minecraft:mushroom_island_shore"),
            "err {err:?}"
        );
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn nested_alias_flush_recurses_through_mapped_arm() {
        // Nested alias flush, structural half: the
        // per-arm transform a mapped base receives is
        // pinned behaviourally above, but a `Mapped`
        // cannot be constructed in this lane (private
        // fields, no mapper installed), so the reach
        // into the nested base itself -- the pass25
        // bug, where the mapped arm fell through
        // untouched and `minecraft:hell` survived
        // decode + re-encode -- is pinned on source:
        // `canonicalise_definition` is exhaustive
        // (no wildcard arm a mapped base could fall
        // into), its mapped arm recurses with the
        // function itself (so a base nested under
        // two mappers flushes at both depths, not
        // one), and every definition entry point
        // (resolve / decode / encode) runs that same
        // canonicalisation exactly once, so no route
        // reaches a nested alias unflushed.
        // Needles concat!-split so this test cannot
        // self-match the source it searches.
        const SOURCE: &str = include_str!("biome_source.rs");
        let start = SOURCE
            .find(concat!("fn canonicalise_", "definition("))
            .expect("canonicalise_definition");
        let stop = SOURCE[start..]
            .find(concat!("\n/// JSON ", "validation"))
            .map(|offset| start + offset)
            .expect("validate_definition_json doc");
        let body = &SOURCE[start..stop];
        for needle in [
            "BiomeSourceDefinition::Fixed(name)",
            "BiomeSourceDefinition::Checkerboard { biomes, scale } => {",
            "BiomeSourceDefinition::MultiNoise(points)",
            "BiomeSourceDefinition::Preset { name, inline }",
            "BiomeSourceDefinition::Registered(id)",
            "BiomeSourceDefinition::End =>",
            "BiomeSourceDefinition::Mapped(source)",
            concat!(
                "Box::new(source.map_base(",
                "canonicalise_definition)),"
            ),
        ] {
            assert_eq!(
                body.matches(needle).count(),
                1,
                "{needle} must occur exactly once in \
                 canonicalise_definition"
            );
        }
        // No fall-through: a wildcard / catch-all arm
        // is exactly how the nested base once leaked
        // its alias spelling untouched.
        for forbidden in ["_ =>", "other =>"] {
            assert!(
                !body.contains(forbidden),
                "{forbidden} fall-through in \
                 canonicalise_definition"
            );
        }
        // Entry points: resolve and encode clone-
        // canonicalise the hand-built definition,
        // decode canonicalises the decoded one --
        // each exactly once in the whole file, so a
        // route dropping (or duplicating) the flush
        // fails here even if the arms above stay.
        for (needle, route) in [
            (
                concat!(
                    "let definition = canonicalise_",
                    "definition(definition.clone());"
                ),
                "resolve",
            ),
            (
                concat!(
                    "let definition = canonicalise_",
                    "definition(decoded);"
                ),
                "decode",
            ),
            (
                concat!(
                    "let canonical = canonicalise_",
                    "definition(definition.clone());"
                ),
                "encode",
            ),
        ] {
            assert_eq!(
                SOURCE.matches(needle).count(),
                1,
                "{route} canonicalise call"
            );
        }
        // Behavioural half: the flush the recursion
        // applies is one-pass complete -- applying
        // it again to its own output (the second
        // mapper depth) changes nothing, for every
        // alias spelling in a composite base -- and
        // a mapped document naming an alias in its
        // nested base still refuses at decode (no
        // mapper installed), never resolving the
        // alias against an invented mapper.
        let nested = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "hell".to_owned(),
                ":soulsand_valley".to_owned(),
                "minecraft:mushroom_island_shore".to_owned(),
            ]),
            scale: 0,
        };
        let flushed = canonicalise_definition(nested);
        assert_eq!(
            flushed,
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:nether_wastes".to_owned(),
                    "minecraft:soul_sand_valley".to_owned(),
                    "minecraft:mushroom_field_shore".to_owned(),
                ]),
                scale: 0,
            }
        );
        assert_eq!(
            canonicalise_definition(flushed.clone()),
            flushed,
            "second-depth flush must be a fixed point"
        );
        for base in [
            r#"{"type":"minecraft:fixed","biome":"minecraft:hell"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["hell","minecraft:soulsand_valley"],"scale":0}"#,
        ] {
            let json = format!(
                r#"{{"type":"modid:mapper","base":{base},"config":{{}}}}"#
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "mapped alias base must refuse: {json}"
            );
        }
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn report_errors_and_json_checkerboard_scale_boundaries() {
        // Regression edges not pinned above: the report form
        // must propagate the same missing-input errors as
        // sample_quart (never a fabricated id/variant), and
        // the JSON checkerboard scale accepts the codec
        // maximum 62 (sampling identically to the direct
        // source at that scale) while -1 refuses like 63.
        let mut overworld = BedrockBiomeSource::overworld();
        assert!(matches!(
            overworld.sample_quart_report([0, 16, 0], &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        let mut end = BedrockBiomeSource::end();
        assert!(matches!(
            end.sample_quart_report([300, 16, 0], &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingErosion)
        ));

        let climate = constant_climate([0.0; 6]);
        let erosion = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();
        let board = resolve_definition_json(
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains","minecraft:desert"],"scale":62}"#,
            &BTreeMap::new(),
            42,
        )
        .unwrap();
        let mut sampler = ResolvedBiomeSampler::new(&board, &climate, &erosion);
        let mut direct =
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, BIOME_DESERT], 62)
                .unwrap();
        for quart in [[0, 0, 0], [i32::MAX, 0, i32::MIN], [i32::MIN, 0, i32::MAX]] {
            assert_eq!(
                sampler.sample(&mut context, quart).unwrap(),
                direct
                    .sample_quart(quart, &mut SampleInputs::none())
                    .unwrap(),
                "quart {quart:?}"
            );
        }
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":-1}"#
            ),
            Err(BiomeSourceLaneError::Decode(_))
        ));
    }

    #[test]
    fn checkerboard_definition_scale_warns_not_clamps() {
        // A hand-built definition bypasses the JSON codec
        // (scale 0..=62, default 2 when absent), and
        // Horizon's runtime scale is unrestricted with a
        // modulo-32-masked shift, so resolve/encode must
        // refuse an out-of-range scale naming it — never
        // clamp it to 0/62, never default it to 2, and
        // never resolve it into a source sampling an
        // aliased cell size. The JSON routes refuse the
        // same values as codec `Decode`.
        for scale in [-1, 63, i32::MIN, i32::MAX] {
            let definition = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:plains".to_owned(),
                    "minecraft:desert".to_owned(),
                ]),
                scale,
            };
            assert!(
                matches!(
                    resolve_definition(&definition, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "resolve scale {scale}"
            );
            assert!(
                matches!(
                    encode_definition(&definition),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "encode scale {scale}"
            );
            let json = format!(
                r#"{{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":{scale}}}"#
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "decode scale {scale}"
            );
            assert!(
                matches!(
                    resolve_definition_json(&json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "resolve-json scale {scale}"
            );
        }
        // Boundaries and the default are accepted unchanged:
        // resolve succeeds, encode preserves the scale (2 is
        // the codec default and is omitted), and the encoded
        // document re-decodes to the same definition — proof
        // nothing was clamped on the way through.
        for scale in [0, 2, 62] {
            let definition = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(vec![
                    "minecraft:plains".to_owned(),
                    "minecraft:desert".to_owned(),
                ]),
                scale,
            };
            assert!(
                resolve_definition(&definition, &BTreeMap::new(), 42).is_ok(),
                "resolve scale {scale}"
            );
            let encoded = encode_definition(&definition).unwrap();
            if scale == 2 {
                assert!(!encoded.contains(r#""scale""#), "{encoded}");
            } else {
                assert!(
                    encoded.contains(&format!(r#""scale":{scale}"#)),
                    "{encoded}"
                );
            }
            assert_eq!(decode_definition(&encoded).unwrap(), definition);
        }
        // Absent scale still defaults to 2 (the only place
        // the default applies).
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"]}"#
            ),
            Ok(BiomeSourceDefinition::Checkerboard { scale: 2, .. })
        ));
        // Scale is validated first, mirroring the direct
        // constructor: it outranks the empty-biomes refusal.
        let empty_bad_scale = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![]),
            scale: 63,
        };
        assert!(matches!(
            resolve_definition(&empty_bad_scale, &BTreeMap::new(), 42),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
        assert!(matches!(
            encode_definition(&empty_bad_scale),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
    }

    #[test]
    fn checkerboard_scale_bounds_are_exact_over_full_sweep() {
        // The boundary pins above sample only 0/2/62 inside
        // and -1/63/extremes outside; a range with a hole
        // (e.g. rejecting 31, the first masked-shift alias)
        // or an off-by-one at either end would pass them.
        // Sweep the whole codec range: every scale validates
        // as itself (identity — never clamped, never
        // defaulted to 2) and constructs, and every scale in
        // the far bands on both sides (-1024..=-1 and
        // 63..=1024, past the 256/512 wrap/clamp points a
        // neighbouring-band sweep would miss), plus both
        // i32 extremes, refuses naming itself on both the
        // validator and the direct constructor.
        assert_eq!(*CHECKERBOARD_SCALE_RANGE.start(), 0);
        assert_eq!(*CHECKERBOARD_SCALE_RANGE.end(), 62);
        for scale in 0..=62 {
            assert_eq!(
                validate_checkerboard_scale(scale).unwrap(),
                scale,
                "scale {scale}"
            );
            assert!(
                BedrockBiomeSource::checkerboard(
                    vec![BIOME_PLAINS, BIOME_DESERT],
                    scale
                )
                .is_ok(),
                "scale {scale}"
            );
        }
        for scale in (-1024..=-1)
            .chain(63..=1024)
            .chain([i32::MIN, i32::MAX])
        {
            assert!(
                matches!(
                    validate_checkerboard_scale(scale),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "scale {scale}"
            );
            assert!(
                matches!(
                    BedrockBiomeSource::checkerboard(
                        vec![BIOME_PLAINS],
                        scale
                    ),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "scale {scale}"
            );
        }
    }

    #[test]
    fn checkerboard_json_scale_spellings_respect_bounds() {
        // Near-boundary exact scales decode as themselves
        // (1 and 61 are not pinned above); exponent
        // spellings of the boundary values follow the same
        // bound (6.2e1 == 62 in, 6.3e1 == 63 out, 1e2 out),
        // and a quoted or boolean scale is a codec Decode,
        // never the absent-field default 2.
        for scale in [1, 61] {
            let json = format!(
                r#"{{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":{scale}}}"#
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Ok(BiomeSourceDefinition::Checkerboard {
                        scale: got,
                        ..
                    }) if got == scale
                ),
                "json {json}"
            );
        }
        assert!(matches!(
            decode_definition(
                r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":6.2e1}"#
            ),
            Ok(BiomeSourceDefinition::Checkerboard { scale: 62, .. })
        ));
        for json in [
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":6.3e1}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":1e2}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":"62"}"#,
            r#"{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":true}"#,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
            assert!(
                matches!(
                    resolve_definition_json(json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json}"
            );
        }
    }

    #[test]
    fn checkerboard_scale_sweep_agrees_on_encode_decode_resolve() {
        // The route pins above sample only 0/2/62 inside
        // and -1/63/extremes outside, and the full sweep
        // covers only `validate_checkerboard_scale` + the
        // direct constructor. A hole or off-by-one in any
        // one definition route (encode / decode / resolve)
        // would pass those. Sweep every codec scale on all
        // three routes: each is accepted as itself (encode
        // preserves it, decode returns it, resolve
        // succeeds -- never clamped, never defaulted to 2),
        // and every scale in the neighbouring bands refuses
        // on all three: typed `InvalidCheckerboardScale`
        // naming itself on the hand-built encode/resolve
        // routes, codec `Decode` on the JSON routes.
        let definition = |scale: i32| BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ]),
            scale,
        };
        for scale in 0..=62 {
            let def = definition(scale);
            assert!(
                resolve_definition(&def, &BTreeMap::new(), 42).is_ok(),
                "resolve scale {scale}"
            );
            let encoded = encode_definition(&def).unwrap();
            if scale == 2 {
                assert!(!encoded.contains(r#""scale""#), "{encoded}");
            } else {
                assert!(
                    encoded.contains(&format!(r#""scale":{scale}"#)),
                    "encode scale {scale}: {encoded}"
                );
            }
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                def,
                "round-trip scale {scale}"
            );
            let json = format!(
                r#"{{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":{scale}}}"#
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Ok(BiomeSourceDefinition::Checkerboard {
                        scale: got,
                        ..
                    }) if got == scale
                ),
                "decode scale {scale}"
            );
            assert!(
                resolve_definition_json(&json, &BTreeMap::new(), 42).is_ok(),
                "resolve-json scale {scale}"
            );
        }
        for scale in (-64..=-1).chain(63..=128) {
            let def = definition(scale);
            assert!(
                matches!(
                    resolve_definition(&def, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "resolve scale {scale}"
            );
            assert!(
                matches!(
                    encode_definition(&def),
                    Err(BiomeSourceLaneError::InvalidCheckerboardScale(got))
                        if got == scale
                ),
                "encode scale {scale}"
            );
            let json = format!(
                r#"{{"type":"minecraft:checkerboard","biomes":["minecraft:plains"],"scale":{scale}}}"#
            );
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "decode scale {scale}"
            );
            assert!(
                matches!(
                    resolve_definition_json(&json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "resolve-json scale {scale}"
            );
        }
    }

    #[test]
    fn tag_encode_names_canonical_tag_after_scale_and_empty_checks() {
        // Regression: encode canonicalises a hand-built tag
        // name before refusing it (this catalog registers no
        // tags), so bare / empty-namespace spellings name the
        // same canonical tag as the namespaced spelling —
        // never the spelling as written. The lane's own
        // checks still run first, in constructor order: an
        // out-of-range scale outranks both the empty-members
        // and unregistered-tag refusals, and empty members
        // outrank the unregistered-tag refusal.
        for name in ["is_overworld", ":is_overworld", "minecraft:is_overworld"] {
            assert!(
                matches!(
                    encode_definition(&BiomeSourceDefinition::Checkerboard {
                        biomes: BiomeSet::Tag {
                            name: name.to_owned(),
                            members: vec!["minecraft:plains".to_owned()],
                        },
                        scale: 2,
                    }),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(ref tag))
                        if tag == "#minecraft:is_overworld"
                ),
                "tag name {name}"
            );
        }
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "is_overworld".to_owned(),
                    members: vec![],
                },
                scale: 2,
            }),
            Err(BiomeSourceLaneError::Checkerboard(
                CheckerboardError::EmptyBiomes
            ))
        ));
        assert!(matches!(
            encode_definition(&BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "is_overworld".to_owned(),
                    members: vec![],
                },
                scale: 63,
            }),
            Err(BiomeSourceLaneError::InvalidCheckerboardScale(63))
        ));
        // Members-dropped pins: Horizon's codec encodes a
        // Tag set as only `"#name"`, so no member list --
        // valid, single, repeated/reordered, alias-spelled,
        // unknown, or malformed -- may encode by dropping
        // the members (or by silently rewriting the set
        // as the Direct list of its members): every one
        // refuses with the identical tag error, and the
        // members never leak into the refusal. The Direct
        // twin of the valid members encodes and
        // round-trips beside it, so the refusal is the
        // tag form, not the members.
        for members in [
            vec!["minecraft:plains"],
            vec!["minecraft:plains", "minecraft:desert"],
            vec![
                "minecraft:desert",
                "minecraft:plains",
                "minecraft:desert",
            ],
            vec!["hell", "minecraft:soulsand_valley"],
            vec!["minecraft:nope"],
            vec!["Not A Biome"],
        ] {
            let definition =
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: "is_overworld".to_owned(),
                        members: members
                            .iter()
                            .map(|member| member.to_string())
                            .collect(),
                    },
                    scale: 2,
                };
            let err =
                encode_definition(&definition).unwrap_err();
            assert!(
                matches!(
                    &err,
                    BiomeSourceLaneError::UnregisteredBiomeTag(
                        tag
                    ) if tag == "#minecraft:is_overworld"
                ),
                "members {members:?} err {err:?}"
            );
            for member in &members {
                assert!(
                    !format!("{err:?}").contains(member),
                    "members {members:?} leaked into {err:?}"
                );
            }
        }
        // Resolve/encode asymmetry is the point: resolve
        // samples the members themselves, so the same tag
        // definition resolves, while encode -- whose
        // document cannot carry those members -- refuses
        // above instead of dropping them.
        assert!(resolve_definition(
            &BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "is_overworld".to_owned(),
                    members: vec![
                        "minecraft:plains".to_owned(),
                        "minecraft:desert".to_owned(),
                    ],
                },
                scale: 2,
            },
            &BTreeMap::new(),
            42,
        )
        .is_ok());
        let direct = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(vec![
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ]),
            scale: 2,
        };
        assert_eq!(
            decode_definition(
                &encode_definition(&direct).unwrap()
            )
            .unwrap(),
            direct
        );
        // Foreign-namespace and malformed/empty tag names:
        // encode still refuses (no tags registered at any
        // namespace), naming the tag as written after the
        // canonicalisation above -- a foreign namespace is
        // never rewritten to `minecraft:`, an empty path
        // collapses to the one empty tag `#minecraft:`
        // however it was spelled, and a malformed path
        // (uppercase, second colon) survives in the
        // refusal instead of being normalised into a
        // different, registrable-looking tag. Boundary
        // scales 0 and 62 are valid, so they reach the tag
        // refusal too, not the scale refusal.
        for (name, expected) in [
            ("modid:is_overworld", "#modid:is_overworld"),
            ("#modid:is_overworld", "#modid:is_overworld"),
            ("modid:#is_overworld", "#modid:is_overworld"),
            ("", "#minecraft:"),
            ("#", "#minecraft:"),
            (":", "#minecraft:"),
            ("minecraft:", "#minecraft:"),
            ("Is_Overworld", "#minecraft:Is_Overworld"),
            ("minecraft:Is_Overworld", "#minecraft:Is_Overworld"),
            ("a:b:c", "#a:b:c"),
        ] {
            for scale in [0, 62] {
                assert!(
                    matches!(
                        encode_definition(
                            &BiomeSourceDefinition::Checkerboard {
                                biomes: BiomeSet::Tag {
                                    name: name.to_owned(),
                                    members: vec![
                                        "minecraft:plains"
                                            .to_owned(),
                                    ],
                                },
                                scale,
                            }
                        ),
                        Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                            ref tag
                        )) if tag == expected
                    ),
                    "tag name {name:?} scale {scale}"
                );
            }
        }
    }

    #[test]
    fn tag_encode_refuses_canonical_members_not_dropped() {
        // Fully canonical tag set: canonical tag name and
        // canonical members (order and repeat included),
        // so nothing needs alias flushing and Horizon's
        // codec could write the document as only
        // `"#minecraft:is_overworld"` -- dropping every
        // member. Encode must refuse instead, with
        // exactly `UnregisteredBiomeTag` naming that
        // canonical tag: never `Ok` with the members
        // dropped, never a silent rewrite as the Direct
        // list, and never a codec `Decode` masking the
        // refusal. The input definition is left intact.
        let members = vec![
            "minecraft:plains".to_owned(),
            "minecraft:desert".to_owned(),
            "minecraft:plains".to_owned(),
        ];
        let definition = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "minecraft:is_overworld".to_owned(),
                members: members.clone(),
            },
            scale: 2,
        };
        // Already canonical: refusal is the unregistered
        // tag itself, not an alias/canonicalisation miss.
        assert_eq!(
            canonicalise_definition(definition.clone()),
            definition
        );
        let before = definition.clone();
        let err = encode_definition(&definition).unwrap_err();
        assert_eq!(
            format!("{err:?}"),
            "UnregisteredBiomeTag(\"#minecraft:is_overworld\")",
            "canonical tag encode err {err:?}"
        );
        assert_eq!(definition, before, "encode mutated its input");
        // Decode of the memberless document the codec
        // would have written refuses the same tag, so
        // encode/decode agree there is no such document.
        assert!(matches!(
            decode_definition(
                r##"{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld","scale":2}"##
            ),
            Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                ref tag
            )) if tag == "#minecraft:is_overworld"
        ));
        // Controls beside it: resolve samples the members
        // themselves, and the Direct twin carrying the
        // same canonical members encodes and round-trips
        // exactly -- the refusal is the tag form whose
        // document cannot carry members, not the members.
        assert!(resolve_definition(
            &definition,
            &BTreeMap::new(),
            42,
        )
        .is_ok());
        let direct = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(members),
            scale: 2,
        };
        assert_eq!(
            decode_definition(
                &encode_definition(&direct).unwrap()
            )
            .unwrap(),
            direct
        );
    }

    #[test]
    fn tag_encode_refusal_canonical_member_namespace() {
        // Member-namespace facet of the tag refusal:
        // members written in every spelling Horizon's
        // identifier decoder normalises to `minecraft:`
        // (bare, empty-namespace, namespaced) are one
        // canonical member list, and that canonicalisation
        // neither rescues the tag set at encode nor
        // changes its refusal -- encode still refuses
        // the one canonical tag, member-blind, instead
        // of writing the memberless `#name` document.
        // Resolve, which samples the members, reports
        // exactly that canonical list; the Direct twin
        // with the same written members encodes and
        // round-trips to it, so the refusal is the tag
        // form, not the member spellings.
        let written = vec![
            "plains".to_owned(),
            ":desert".to_owned(),
            "minecraft:plains".to_owned(),
        ];
        let canonical_members = vec![
            "minecraft:plains".to_owned(),
            "minecraft:desert".to_owned(),
            "minecraft:plains".to_owned(),
        ];
        let tag = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Tag {
                name: "is_overworld".to_owned(),
                members: written.clone(),
            },
            scale: 2,
        };
        assert_eq!(
            canonicalise_definition(tag.clone()),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_overworld".to_owned(),
                    members: canonical_members.clone(),
                },
                scale: 2,
            }
        );
        let err = encode_definition(&tag).unwrap_err();
        assert_eq!(
            format!("{err:?}"),
            "UnregisteredBiomeTag(\"#minecraft:is_overworld\")",
            "canonical-member tag encode err {err:?}"
        );
        for member in &written {
            assert!(
                !format!("{err:?}").contains(member.as_str()),
                "member {member:?} leaked into {err:?}"
            );
        }
        let resolved = resolve_definition(&tag, &BTreeMap::new(), 42)
            .expect("resolve samples canonical tag members");
        assert_eq!(
            possible_java_names_resolved(&resolved).unwrap(),
            vec![
                "minecraft:desert".to_owned(),
                "minecraft:plains".to_owned(),
            ]
        );
        assert_eq!(
            possible_bedrock_ids_resolved(&resolved).unwrap(),
            vec![BIOME_DESERT, BIOME_PLAINS]
        );
        let direct = BiomeSourceDefinition::Checkerboard {
            biomes: BiomeSet::Direct(written),
            scale: 2,
        };
        assert_eq!(
            decode_definition(&encode_definition(&direct).unwrap())
                .unwrap(),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(canonical_members),
                scale: 2,
            }
        );
        // A member in any other namespace is a different
        // biome, not a spelling of the `minecraft:` one:
        // canonicalisation leaves it untouched (never
        // rewritten into the canonical namespace), the
        // encode refusal stays byte-identical and
        // member-blind, and resolve carries it only for
        // the possible-biomes report to refuse naming it
        // exactly as written -- never collapsed to
        // `minecraft:plains` / `minecraft:desert`.
        for member in [
            "modid:plains",
            "Minecraft:desert",
            "minecraft:minecraft:plains",
        ] {
            let tag = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_overworld".to_owned(),
                    members: vec![member.to_owned()],
                },
                scale: 2,
            };
            assert_eq!(
                canonicalise_definition(tag.clone()),
                tag,
                "foreign member {member:?} canonicalised away"
            );
            let err = encode_definition(&tag).unwrap_err();
            assert_eq!(
                format!("{err:?}"),
                "UnregisteredBiomeTag(\"#minecraft:is_overworld\")",
                "foreign member {member:?} encode err {err:?}"
            );
            assert!(
                !format!("{err:?}").contains(member),
                "member {member:?} leaked into {err:?}"
            );
            let resolved =
                resolve_definition(&tag, &BTreeMap::new(), 42)
                    .expect("resolve carries foreign tag member");
            assert!(
                matches!(
                    possible_bedrock_ids_resolved(&resolved),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == member
                ),
                "foreign member {member:?} possible report"
            );
        }
    }

    #[test]
    fn tag_encode_refusal_member_blind_resolve_carries_members() {
        // Members-dropped asymmetry, stated as a
        // contrast over member lists (the pins above
        // check each list alone): Horizon's codec
        // writes a Tag set as only `"#name"`, so the
        // encode refusal cannot tell member lists
        // apart -- three different lists under the
        // one tag refuse with the byte-identical
        // error, no member leaking. Resolve is the
        // opposite: it samples the members
        // themselves, so the same three definitions
        // resolve to three different possible sets,
        // each exactly its (canonicalised) members.
        // The Direct twins prove the members are
        // encodable -- distinct documents, exact
        // round-trip -- so the refusal is the tag
        // form dropping them, never the members.
        let cases: [(Vec<&str>, Vec<&str>, Vec<i32>, Vec<&str>); 3] = [
            (
                vec!["minecraft:plains", "minecraft:desert"],
                vec!["minecraft:plains", "minecraft:desert"],
                // Possible reports sort by canonical
                // name: desert before plains.
                vec![BIOME_DESERT, BIOME_PLAINS],
                vec!["minecraft:desert", "minecraft:plains"],
            ),
            (
                vec!["minecraft:desert"],
                vec!["minecraft:desert"],
                vec![BIOME_DESERT],
                vec!["minecraft:desert"],
            ),
            (
                // Alias + repeat: resolve carries the
                // canonicalised set, encode still
                // refuses member-blind.
                vec!["hell", "minecraft:plains", "minecraft:plains"],
                vec![
                    "minecraft:nether_wastes",
                    "minecraft:plains",
                    "minecraft:plains",
                ],
                vec![8, BIOME_PLAINS],
                vec!["minecraft:nether_wastes", "minecraft:plains"],
            ),
        ];
        let mut encode_errs = Vec::new();
        let mut resolved_ids = Vec::new();
        let mut direct_docs = Vec::new();
        for (members, canonical, ids, names) in &cases {
            let owned = |list: &[&str]| {
                list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>()
            };
            let tag = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:is_overworld".to_owned(),
                    members: owned(members),
                },
                scale: 2,
            };
            let err = encode_definition(&tag).unwrap_err();
            assert_eq!(
                format!("{err:?}"),
                "UnregisteredBiomeTag(\"#minecraft:is_overworld\")",
                "members {members:?} err {err:?}"
            );
            for member in members {
                assert!(
                    !format!("{err:?}").contains(member),
                    "member {member:?} leaked into {err:?}"
                );
            }
            encode_errs.push(format!("{err:?}"));
            // Resolve carries exactly these members:
            // possible ids and names are the
            // canonicalised member set, not the
            // tag's (unregistered) membership and
            // not another case's list.
            let resolved =
                resolve_definition(&tag, &BTreeMap::new(), 42)
                    .expect("resolve samples tag members");
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                *ids,
                "members {members:?} possible ids"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                owned(names),
                "members {members:?} possible names"
            );
            resolved_ids.push(ids.clone());
            // Direct twin: same members encode to a
            // document that round-trips to the
            // canonical Direct definition.
            let direct = BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Direct(owned(members)),
                scale: 2,
            };
            let doc = encode_definition(&direct).unwrap();
            assert_eq!(
                decode_definition(&doc).unwrap(),
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Direct(owned(canonical)),
                    scale: 2,
                },
                "members {members:?} direct round-trip {doc}"
            );
            direct_docs.push(doc);
        }
        // The asymmetry itself: encode collapses all
        // three member lists to one identical refusal
        // (the document it refuses to write would
        // have dropped every member), while resolve
        // and Direct encode keep all three distinct.
        assert!(
            encode_errs.windows(2).all(|pair| pair[0] == pair[1]),
            "encode refusal must be member-blind: {encode_errs:?}"
        );
        for i in 0..cases.len() {
            for j in (i + 1)..cases.len() {
                assert_ne!(
                    resolved_ids[i], resolved_ids[j],
                    "resolve must distinguish member lists {i} {j}"
                );
                assert_ne!(
                    direct_docs[i], direct_docs[j],
                    "direct encode must distinguish lists {i} {j}"
                );
            }
        }
        // And the memberless document encode refuses
        // to write refuses at decode with that same
        // error, so no route manufactures the tag
        // set the members were dropped from.
        assert_eq!(
            format!(
                "{:?}",
                decode_definition(
                    r##"{"type":"minecraft:checkerboard","biomes":"#minecraft:is_overworld","scale":2}"##
                )
                .unwrap_err()
            ),
            encode_errs[0],
        );
    }

    #[test]
    fn tag_encode_name_is_identifier_not_biome_alias() {
        // A checkerboard tag name is an identifier, not a
        // biome name: the Bedrock biome aliases that
        // canonicalise in member position (`hell` ->
        // `minecraft:nether_wastes`, `soulsand_valley` ->
        // `minecraft:soul_sand_valley`) must NOT flush in
        // tag position, or encode would refuse naming a
        // different tag than the one written. Every
        // spelling of the alias tag names the alias tag.
        for (name, expected) in [
            ("hell", "#minecraft:hell"),
            ("#hell", "#minecraft:hell"),
            (":hell", "#minecraft:hell"),
            ("minecraft:hell", "#minecraft:hell"),
            ("soulsand_valley", "#minecraft:soulsand_valley"),
            ("#soulsand_valley", "#minecraft:soulsand_valley"),
        ] {
            assert!(
                matches!(
                    encode_definition(
                        &BiomeSourceDefinition::Checkerboard {
                            biomes: BiomeSet::Tag {
                                name: name.to_owned(),
                                // Member alias flushes as
                                // usual; it must not drag the
                                // tag name with it.
                                members: vec![
                                    "hell".to_owned(),
                                ],
                            },
                            scale: 2,
                        }
                    ),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                        ref tag
                    )) if tag == expected
                ),
                "tag name {name:?}"
            );
        }
        // The stored canonical name agrees: canonicalising
        // the alias tag leaves the alias in place while
        // its member flushes to the canonical biome.
        assert_eq!(
            canonicalise_definition(
                BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: "#hell".to_owned(),
                        members: vec!["hell".to_owned()],
                    },
                    scale: 2,
                }
            ),
            BiomeSourceDefinition::Checkerboard {
                biomes: BiomeSet::Tag {
                    name: "minecraft:hell".to_owned(),
                    members: vec![
                        "minecraft:nether_wastes".to_owned(),
                    ],
                },
                scale: 2,
            }
        );
        // Marker position: a `#` before the empty
        // namespace, after it, doubled on a bare name, or
        // on both sides of the namespace colon is still
        // the one tag -- the refusal never names `##...`,
        // `#:...`, or a bare `#is_overworld`.
        for name in [
            "#:is_overworld",
            ":#is_overworld",
            "##is_overworld",
            "##:is_overworld",
            "#minecraft:#is_overworld",
        ] {
            assert!(
                matches!(
                    encode_definition(
                        &BiomeSourceDefinition::Checkerboard {
                            biomes: BiomeSet::Tag {
                                name: name.to_owned(),
                                members: vec![
                                    "minecraft:plains"
                                        .to_owned(),
                                ],
                            },
                            scale: 2,
                        }
                    ),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                        ref tag
                    )) if tag == "#minecraft:is_overworld"
                ),
                "tag name {name:?}"
            );
        }
        // Identifier path charset and namespace case:
        // `/`, `.`, `-`, `_`, digits are path characters
        // and canonicalise bare like any tag path, while
        // an uppercase namespace is not the `minecraft:`
        // alias and survives verbatim (never lowercased
        // into a registrable-looking tag), and stray
        // whitespace is part of the written name.
        for (name, expected) in [
            (
                "worldgen/is_overworld",
                "#minecraft:worldgen/is_overworld",
            ),
            (
                "#worldgen/is_overworld",
                "#minecraft:worldgen/is_overworld",
            ),
            (":a.b-c_d0", "#minecraft:a.b-c_d0"),
            (
                "Minecraft:is_overworld",
                "#Minecraft:is_overworld",
            ),
            ("MODID:is_overworld", "#MODID:is_overworld"),
            (" is_overworld", "#minecraft: is_overworld"),
            (
                "minecraft:is_overworld ",
                "#minecraft:is_overworld ",
            ),
        ] {
            assert!(
                matches!(
                    encode_definition(
                        &BiomeSourceDefinition::Checkerboard {
                            biomes: BiomeSet::Tag {
                                name: name.to_owned(),
                                members: vec![
                                    "minecraft:plains"
                                        .to_owned(),
                                ],
                            },
                            scale: 2,
                        }
                    ),
                    Err(BiomeSourceLaneError::UnregisteredBiomeTag(
                        ref tag
                    )) if tag == expected
                ),
                "tag name {name:?}"
            );
        }
    }

    #[test]
    fn tag_encode_whitespace_name_is_never_trimmed() {
        // Whitespace in a hand-built tag name is part of
        // the written name, never trimmed or collapsed:
        // canonicalisation strips only the `#` marker and
        // the bare-identifier charset rejects whitespace,
        // so no spelling below may refuse naming the clean
        // `#minecraft:is_overworld` it would trim to (or
        // encode at all). Leading/trailing/internal,
        // tab/CR/LF, whitespace-only, around the namespace
        // colon, and on either side of the `#` marker all
        // survive verbatim in the refusal; only the marker
        // itself and the implied `minecraft:` namespace for
        // a bare/empty-namespace spelling are supplied.
        // Unicode whitespace is likewise preserved, not
        // treated as ASCII padding to strip.
        for (name, expected) in [
            ("\tis_overworld", "#minecraft:\tis_overworld"),
            ("is_overworld\n", "#minecraft:is_overworld\n"),
            ("is overworld", "#minecraft:is overworld"),
            ("is_overworld\t ", "#minecraft:is_overworld\t "),
            (" ", "#minecraft: "),
            ("\t\r\n", "#minecraft:\t\r\n"),
            ("# is_overworld", "#minecraft: is_overworld"),
            (" #is_overworld", "#minecraft: #is_overworld"),
            ("#\tis_overworld", "#minecraft:\tis_overworld"),
            ("## is_overworld", "#minecraft: is_overworld"),
            (
                " minecraft:is_overworld",
                "# minecraft:is_overworld",
            ),
            (
                "minecraft :is_overworld",
                "#minecraft :is_overworld",
            ),
            (
                "minecraft: is_overworld",
                "#minecraft: is_overworld",
            ),
            (": is_overworld", "#minecraft: is_overworld"),
            (" :is_overworld", "# :is_overworld"),
            (
                "minecraft:\tis_overworld",
                "#minecraft:\tis_overworld",
            ),
            ("modid: is_overworld", "#modid: is_overworld"),
            (" modid:is_overworld ", "# modid:is_overworld "),
            (
                "# minecraft:is_overworld",
                "# minecraft:is_overworld",
            ),
            (
                "minecraft:# is_overworld",
                "#minecraft: is_overworld",
            ),
            (
                "minecraft: #is_overworld",
                "#minecraft: #is_overworld",
            ),
            (
                "\u{00a0}is_overworld",
                "#minecraft:\u{00a0}is_overworld",
            ),
            (
                "is_overworld\u{2003}",
                "#minecraft:is_overworld\u{2003}",
            ),
            ("\u{3000}", "#minecraft:\u{3000}"),
            (
                "#\u{00a0}minecraft:is_overworld",
                "#\u{00a0}minecraft:is_overworld",
            ),
        ] {
            assert_ne!(expected, "#minecraft:is_overworld");
            let err = encode_definition(
                &BiomeSourceDefinition::Checkerboard {
                    biomes: BiomeSet::Tag {
                        name: name.to_owned(),
                        members: vec![
                            "minecraft:plains".to_owned(),
                        ],
                    },
                    scale: 2,
                },
            )
            .unwrap_err();
            assert!(
                matches!(
                    &err,
                    BiomeSourceLaneError::UnregisteredBiomeTag(
                        tag
                    ) if tag.as_str() == expected
                ),
                "tag name {name:?} err {err:?}"
            );
        }
    }

    #[test]
    fn resolved_climate_arm_refuses_corrupt_climate_like_overworld() {
        // The resolved (registered/mapped) arm was the one
        // climate-reading route pass21's corrupt-sample
        // refusal missed: `sample_resolved` narrowed the
        // lanes to f32 and handed them to Horizon as
        // constant samplers unchecked, so NaN quantized
        // to 0 and an out-of-bound lane saturated -- a
        // silently fabricated centre-ish answer through
        // `sample_quart`, where the overworld/climate arms
        // refuse the same sample as `MissingClimate`.
        // A climate-reading resolved source (the bundled
        // overworld preset, offsets still unverified)
        // must refuse identically; a stateless resolved
        // source never reads climate, so a uniformly
        // supplied corrupt sample stays ignored there,
        // as on the fixed/checkerboard arms.
        let wrap = |json: &str| {
            let resolved = resolve_definition_json(
                json,
                &BTreeMap::new(),
                42,
            )
            .unwrap();
            BedrockBiomeSource {
                inner: BedrockBiomeSourceInner::Resolved {
                    resolved: Box::new(resolved),
                    possible_ids: Vec::new(),
                    possible_names: Vec::new(),
                },
            }
        };
        let corrupt: [([f64; 5], f64); 5] = [
            ([f64::NAN, 0.0, 0.0, 0.0, 0.0], 0.0),
            ([0.0, 0.0, 0.0, 0.0, f64::INFINITY], 0.0),
            ([50_000.1, 0.0, 0.0, 0.0, 0.0], 0.0),
            ([0.0; 5], f64::NAN),
            ([0.0; 5], -50_000.1),
        ];
        for (climate5, depth) in corrupt {
            let mut source = wrap(
                r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
            );
            let mut inputs = SampleInputs {
                erosion: None,
                climate5: Some(climate5),
                depth,
            };
            assert!(
                matches!(
                    source.sample_quart([0, 16, 0], &mut inputs),
                    Err(BiomeSourceLaneError::MissingClimate)
                ),
                "climate5 {climate5:?} depth {depth}"
            );
            // Stateless control: same corrupt sample,
            // fixed resolved source still answers.
            let mut stateless = wrap(
                r#"{"type":"minecraft:fixed","biome":"minecraft:plains"}"#,
            );
            let mut inputs = SampleInputs {
                erosion: None,
                climate5: Some(climate5),
                depth,
            };
            assert_eq!(
                stateless
                    .sample_quart([0, 16, 0], &mut inputs)
                    .unwrap(),
                BIOME_PLAINS,
                "climate5 {climate5:?} depth {depth}"
            );
        }
        // Usable control: a finite in-bound sample (and
        // the bound itself) still samples, so the guard
        // refuses corruption, not the arm.
        let mut source = wrap(
            r#"{"type":"minecraft:multi_noise","preset":"minecraft:overworld"}"#,
        );
        for climate5 in [[0.0; 5], [50_000.0, 0.0, 0.0, 0.0, 0.0]] {
            let mut inputs = SampleInputs {
                erosion: None,
                climate5: Some(climate5),
                depth: 0.0,
            };
            assert!(
                source.sample_quart([0, 16, 0], &mut inputs).is_ok(),
                "climate5 {climate5:?}"
            );
        }
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn wrong_arm_refusal_outranks_corrupt_climate() {
        // Error precedence not pinned by pass21 (which used
        // a usable climate): on a non-overworld arm the
        // refusal is NotOverworldSource even when the
        // climate/depth sample is also corrupt — the arm
        // check runs before climate validation, so a caller
        // debugging a wiring mistake is told the source kind
        // is wrong, not sent chasing a phantom bad sample.
        // Mirror: end_biome_quart on a non-End arm is
        // NotEndSource even with no erosion sampler at an
        // outer quart (where a real End source would say
        // MissingErosion). The overworld control proves the
        // same corrupt samples really are MissingClimate
        // there, so the precedence assertions cannot pass
        // vacuously.
        let corrupt: [([f64; 5], f64); 4] = [
            ([f64::NAN, 0.0, 0.0, 0.0, 0.0], 0.0),
            ([0.0, 0.0, 0.0, 0.0, f64::INFINITY], 0.0),
            ([50_000.1, 0.0, 0.0, 0.0, 0.0], 0.0),
            ([0.0; 5], f64::NAN),
        ];
        for (climate5, depth) in corrupt {
            let mut overworld = BedrockBiomeSource::overworld();
            assert!(matches!(
                overworld.try_sample_climate(climate5, depth),
                Err(BiomeSourceLaneError::MissingClimate)
            ));
            assert!(matches!(
                overworld.try_sample_cave_climate(climate5, depth),
                Err(BiomeSourceLaneError::MissingClimate)
            ));
            for mut source in [
                BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap(),
                BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS], 0)
                    .unwrap(),
                BedrockBiomeSource::end(),
            ] {
                assert!(matches!(
                    source.try_sample_climate(climate5, depth),
                    Err(BiomeSourceLaneError::NotOverworldSource)
                ));
                assert!(matches!(
                    source.try_sample_cave_climate(climate5, depth),
                    Err(BiomeSourceLaneError::NotOverworldSource)
                ));
            }
        }
        // Non-End arms at an outer quart with no erosion:
        // NotEndSource, never MissingErosion.
        for mut source in [
            BedrockBiomeSource::fixed(BIOME_PLAINS).unwrap(),
            BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS], 0).unwrap(),
            BedrockBiomeSource::overworld(),
        ] {
            assert!(matches!(
                source.end_biome_quart([300, 16, 0], &mut SampleInputs::none()),
                Err(BiomeSourceLaneError::NotEndSource)
            ));
            assert!(matches!(
                source.end_biome_diagnostic_quart(
                    [300, 16, 0],
                    &mut SampleInputs::none()
                ),
                Err(BiomeSourceLaneError::NotEndSource)
            ));
        }
        // Control: the real End arm at the same quart with
        // no erosion really is MissingErosion.
        let mut end = BedrockBiomeSource::end();
        assert!(matches!(
            end.end_biome_quart([300, 16, 0], &mut SampleInputs::none()),
            Err(BiomeSourceLaneError::MissingErosion)
        ));
    }

    #[test]
    fn report_path_shares_overworld_tie_state_and_errors_keep_it() {
        // The report form promises the same sampling as
        // sample_quart, so on the overworld arm it must run
        // on the one searcher: a prime through the report
        // path holds the lush/dripstone exact tie (the
        // overlap reset_previous_clears_overworld_tie_state
        // pins), and a refused report — absent or corrupt
        // climate — must not reset or advance that state.
        // A report path that sampled on a fresh searcher,
        // or cleared state on error, would flip one of the
        // two priming directions below.
        let overlap = [0.0, 0.85, 0.9, 0.2, -0.1];
        let depth = 0.55;
        let inputs = |climate5: Option<[f64; 5]>| SampleInputs {
            erosion: None,
            climate5,
            depth,
        };
        for (prime, primed) in [
            ([0.0, 0.85, 0.1, 0.2, -0.1], BIOME_LUSH_CAVES),
            ([0.0, 0.0, 0.9, 0.2, -0.1], BIOME_DRIPSTONE_CAVES),
        ] {
            let mut source = BedrockBiomeSource::overworld();
            let report = source
                .sample_quart_report([0, 0, 0], &mut inputs(Some(prime)))
                .unwrap();
            assert_eq!(report.bedrock_id, primed);
            assert_eq!(report.end_variant, None);
            // Tie held through the report path...
            let report = source
                .sample_quart_report([0, 0, 0], &mut inputs(Some(overlap)))
                .unwrap();
            assert_eq!(report.bedrock_id, primed);
            assert_eq!(report.end_variant, None);
            // ...and through the plain path on the same
            // source (one shared searcher, not two).
            assert_eq!(
                source
                    .sample_quart([0, 0, 0], &mut inputs(Some(overlap)))
                    .unwrap(),
                primed
            );
            // Refused reports leave the primed tie intact.
            assert!(matches!(
                source.sample_quart_report([0, 0, 0], &mut inputs(None)),
                Err(BiomeSourceLaneError::MissingClimate)
            ));
            assert!(matches!(
                source.sample_quart_report(
                    [0, 0, 0],
                    &mut inputs(Some([f64::NAN, 0.85, 0.9, 0.2, -0.1]))
                ),
                Err(BiomeSourceLaneError::MissingClimate)
            ));
            let report = source
                .sample_quart_report([0, 0, 0], &mut inputs(Some(overlap)))
                .unwrap();
            assert_eq!(
                report.bedrock_id, primed,
                "refused report disturbed tie primed to {primed}"
            );
        }
    }

    #[test]
    fn report_form_ignores_unused_inputs_on_fixed_and_checkerboard() {
        // The unused-input pins above exercise the plain
        // form on these arms (and the report form on
        // overworld/End); the report dispatch is separate
        // code, so a report path that validated climate or
        // sampled erosion before delegating would turn a
        // uniform-input caller's fixed/checkerboard answer
        // into MissingClimate/Sample while sample_quart
        // stayed correct. Pin the report form itself, with
        // a failing erosion sampler plus NaN climate/depth,
        // and agreement with the plain form at the same
        // quarts (extremes included).
        for quart in [[0, 0, 0], [4, 0, 0], [-1, 99, 1], [i32::MAX, 0, i32::MIN]] {
            let never = NeverErosion {
                sampled: std::sync::atomic::AtomicBool::new(false),
            };
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&never, &mut context)),
                climate5: Some([f64::NAN; 5]),
                depth: f64::NAN,
            };
            let report = BedrockBiomeSource::fixed(BIOME_THE_END)
                .unwrap()
                .sample_quart_report(quart, &mut inputs)
                .unwrap();
            // Id 9 by request, not by End sampling: no
            // variant is fabricated for the fixed arm.
            assert_eq!(report.bedrock_id, BIOME_THE_END, "quart {quart:?}");
            assert_eq!(report.end_variant, None, "quart {quart:?}");
            assert!(!never
                .sampled
                .load(std::sync::atomic::Ordering::Relaxed));

            let never = NeverErosion {
                sampled: std::sync::atomic::AtomicBool::new(false),
            };
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&never, &mut context)),
                climate5: Some([f64::NAN; 5]),
                depth: f64::NAN,
            };
            let mut board =
                BedrockBiomeSource::checkerboard(vec![BIOME_PLAINS, BIOME_DESERT], 0)
                    .unwrap();
            let report = board.sample_quart_report(quart, &mut inputs).unwrap();
            assert_eq!(report.end_variant, None, "quart {quart:?}");
            assert_eq!(
                report.bedrock_id,
                board.sample_quart(quart, &mut SampleInputs::none()).unwrap(),
                "quart {quart:?}"
            );
            assert!(!never
                .sampled
                .load(std::sync::atomic::Ordering::Relaxed));
        }
    }

    #[test]
    fn plain_overworld_sample_ignores_failing_erosion_and_quart() {
        // The report form's unused-erosion pin above does
        // not cover the plain form on the overworld arm:
        // sample_quart dispatch is separate code, and a
        // uniform-input caller handing it a failing erosion
        // sampler must still get the climate answer (the
        // quart itself is not an input to this arm — the
        // caller-supplied climate/depth are), while absent
        // climate must refuse as MissingClimate, never as
        // the erosion sampler's Sample error.
        let climate5 = [0.1, 0.0, 0.3, 0.2, 0.0];
        let expected = BedrockBiomeSource::overworld().sample_climate(climate5, 0.0);
        for quart in [[0, 16, 0], [i32::MAX, i32::MIN, i32::MAX]] {
            let never = NeverErosion {
                sampled: std::sync::atomic::AtomicBool::new(false),
            };
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&never, &mut context)),
                climate5: Some(climate5),
                depth: 0.0,
            };
            assert_eq!(
                BedrockBiomeSource::overworld()
                    .sample_quart(quart, &mut inputs)
                    .unwrap(),
                expected,
                "quart {quart:?}"
            );
            assert!(!never
                .sampled
                .load(std::sync::atomic::Ordering::Relaxed));
        }
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: None,
            depth: 0.0,
        };
        assert!(matches!(
            BedrockBiomeSource::overworld()
                .sample_quart([0, 16, 0], &mut inputs),
            Err(BiomeSourceLaneError::MissingClimate)
        ));
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn plain_end_sample_ignores_unused_climate_and_centre_erosion() {
        // The report-form pins above do not cover the plain
        // form on the End arm: sample_quart dispatch is
        // separate code, so a plain path that sampled erosion
        // before the centre gate, or validated the uniformly
        // supplied climate/depth, would turn a centre answer
        // into Sample/MissingClimate while the report form
        // stayed correct. Centre: failing erosion plus NaN
        // climate/depth still answer id 9, sampler untouched.
        let never = NeverErosion {
            sampled: std::sync::atomic::AtomicBool::new(false),
        };
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&never, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        assert_eq!(
            BedrockBiomeSource::end()
                .sample_quart([0, 16, 0], &mut inputs)
                .unwrap(),
            BIOME_THE_END
        );
        assert!(!never
            .sampled
            .load(std::sync::atomic::Ordering::Relaxed));
        // Outer: erosion is the arm's only input, so NaN
        // climate/depth neither block the answer nor mask
        // the missing-erosion refusal in the plain form.
        let sampler = horizon_core::density::ConstantSampler(0.0);
        let mut context = SamplerContext::default();
        let mut inputs = SampleInputs {
            erosion: Some((&sampler, &mut context)),
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        assert_eq!(
            BedrockBiomeSource::end()
                .sample_quart([300, 16, 0], &mut inputs)
                .unwrap(),
            BIOME_THE_END
        );
        let mut inputs = SampleInputs {
            erosion: None,
            climate5: Some([f64::NAN; 5]),
            depth: f64::NAN,
        };
        assert!(matches!(
            BedrockBiomeSource::end().sample_quart([300, 16, 0], &mut inputs),
            Err(BiomeSourceLaneError::MissingErosion)
        ));
    }

    #[test]
    fn flat_from_config_numeric_spellings_never_wrap_or_clamp() {
        // The flat-config pins above cover canonical ids
        // ("2", " 1 ") and in-range unknown ids, but not
        // the numeric-spelling edges a hand-edited config
        // can carry: signed/leading-zero spellings parse
        // as the same whole-string decimal id, while a
        // digit string outside i32 must refuse naming the
        // trimmed value — never wrap or clamp onto a real
        // biome id (2147483648 wrapping to a negative, or
        // clamping to the largest valid id, would silently
        // rewrite the flat world's biome). Internal
        // whitespace is not a number either.
        for value in ["+1", "01", " +01\t"] {
            assert_eq!(
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![BIOME_PLAINS],
                "flat config {value:?}"
            );
        }
        for value in [
            "2147483648",
            "-2147483649",
            "99999999999999999999",
            // Signed / leading-zero overflow is the same
            // refusal: the numeric path decides alone and
            // never falls through to the name lookup (or
            // to plains) when the id does not fit `i32`.
            "+2147483648",
            "-99999999999999999999",
            "0002147483648",
            " 2147483648\t",
            // Signed leading-zero spellings one past
            // either end refuse identically: leading
            // zeros do not widen the `i32` window.
            "+0002147483648",
            "-0002147483649",
            // Wrap-to-valid: modulo-2^32 truncation of
            // these would land on a small registered id
            // (1, 0, 1, 1 respectively), so a narrowing
            // cast -- unlike `2147483648`, which wraps
            // to an unknown negative -- would silently
            // accept a real biome. Typed refusal naming
            // the text is the only accepted outcome.
            "4294967297",
            "4294967296",
            "-4294967295",
            "8589934593",
            // `i64` boundaries refuse the same way: a
            // widened parse followed by a narrowing cast
            // must not resurrect them (`...5808` would
            // truncate to 0). The parse width is `i32`.
            "9223372036854775807",
            "9223372036854775808",
            "-9223372036854775808",
            "-9223372036854775809",
            // Far past any machine integer: still the
            // typed refusal, never a panic or clamp.
            "9999999999999999999999999999999999999999999999999999999999999999",
            "-9999999999999999999999999999999999999999999999999999999999999999",
            "1 2",
            "+ 1",
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got == value.trim()
                ),
                "flat config {value:?}"
            );
        }
        // Wrap-to-valid at the `i64` edges, typed from
        // the boundaries themselves rather than spelled
        // literals: each value below truncates (`as i32`,
        // proved in-loop via an `i128` parse) onto a
        // registered biome id, so a widened `i64` parse
        // followed by a narrowing cast -- or a wrapping
        // parse one past either `i64` end -- would
        // silently accept that biome. Flat config must
        // refuse every one as the typed
        // `UnknownJavaBiome` naming the trimmed text:
        // never the wrapped biome, never plains, never
        // the typed unknown-id error (that is reserved
        // for values that actually fit `i32`, below).
        for (value, wrapped) in [
            (i64::MIN.to_string(), 0),
            ((i64::MIN + 1).to_string(), BIOME_PLAINS),
            ((i64::MIN + 2).to_string(), 2),
            (
                (i64::MAX - i64::from(u32::MAX)).to_string(),
                0,
            ),
            (
                (i64::MAX - i64::from(u32::MAX) + 1)
                    .to_string(),
                BIOME_PLAINS,
            ),
            // One past `i64::MAX`: wrapping `i64` parse
            // lands on `i64::MIN`, truncating to id 0.
            ((i64::MAX as i128 + 1).to_string(), 0),
            // Below `i64::MIN` by `u32::MAX`: truncates
            // to plains, not to an unknown negative.
            (
                (i64::MIN as i128
                    - i64::from(u32::MAX) as i128)
                    .to_string(),
                BIOME_PLAINS,
            ),
            // Signed / leading-zero / padded spellings of
            // the same edges refuse identically; the echo
            // is the trimmed text, sign and zeros kept.
            (
                format!("  +000{}\t", i64::MAX as i128 + 2),
                BIOME_PLAINS,
            ),
            (
                format!(
                    "  -000{}\t",
                    (i64::MIN as i128).unsigned_abs() - 1
                ),
                BIOME_PLAINS,
            ),
        ] {
            // Precondition: the wrapped id really is a
            // valid flat biome, so acceptance would be
            // observable, not an unknown-id refusal.
            assert_eq!(
                value
                    .trim()
                    .parse::<i128>()
                    .expect("typed i64-edge value")
                    as i32,
                wrapped,
                "flat config {value:?} wrap precondition"
            );
            assert_eq!(
                BedrockBiomeSource::fixed(wrapped)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![wrapped],
                "wrapped id {wrapped} is registered"
            );
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(&value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value.trim()
                ),
                "flat config {value:?} must refuse typed, \
                 not wrap to biome {wrapped}"
            );
        }
        // flat_u32_u64_wrap: wrap-to-valid at the `u32`
        // and `u64` widths, onto non-plains biomes too.
        // The cases above wrap to 0/1/2 at the `i32`/`i64`
        // edges; a parse widened to `u32`/`u64` (or a
        // wrapping accumulator) followed by `as i32`
        // would instead land these on desert/hell/plains
        // (precondition proved in-loop via an `i128`
        // parse), silently accepting that biome. Signed,
        // leading-zero, and padded spellings of a wrap
        // refuse identically, echoing the trimmed text.
        for (value, wrapped) in [
            ("4294967298", BIOME_DESERT),
            ("4294967304", BIOME_HELL),
            ("-4294967294", BIOME_DESERT),
            ("-4294967288", BIOME_HELL),
            ("  +0004294967298\t", BIOME_DESERT),
            ("-0004294967288", BIOME_HELL),
            ("18446744073709551616", 0),
            ("18446744073709551617", BIOME_PLAINS),
            ("18446744073709551618", BIOME_DESERT),
            ("18446744073709551624", BIOME_HELL),
            ("-18446744073709551615", BIOME_PLAINS),
            ("-18446744073709551614", BIOME_DESERT),
            ("  +00018446744073709551618\t", BIOME_DESERT),
        ] {
            assert_eq!(
                value
                    .trim()
                    .parse::<i128>()
                    .expect("typed u32/u64 wrap value") as i32,
                wrapped,
                "flat config {value:?} wrap precondition"
            );
            assert_eq!(
                BedrockBiomeSource::fixed(wrapped)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![wrapped],
                "wrapped id {wrapped} is registered"
            );
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value.trim()
                ),
                "flat config {value:?} must refuse typed, \
                 not wrap to biome {wrapped}"
            );
        }
        // Wrap-to-valid for EVERY registered id, not only
        // the sampled 0/1/2/hell above, at every width a
        // widened or wrapping parse could use: one whole
        // 2^32 / 2^64 turn either way, +2^96, one past
        // the `i128` end (2^127), and one whole 2^128
        // turn either way all truncate (`as i32`) back
        // onto that same registered id -- proved per
        // value by folding the decimal digits modulo
        // 2^32, which needs no machine integer wide
        // enough to hold the value. Acceptance would
        // silently configure that biome, so every
        // spelling must refuse typed `UnknownJavaBiome`
        // echoing the trimmed text: never `Ok(wrapped)`,
        // never `UnknownBedrockBiomeId(wrapped)` (that
        // variant is only for ids that fit `i32`).
        for &(wrapped, _name) in BIOME_NAMES {
            assert_eq!(
                BedrockBiomeSource::fixed(wrapped)
                    .unwrap()
                    .possible_bedrock_ids(),
                vec![wrapped],
                "wrapped id {wrapped} is registered"
            );
            for value in [
                (i128::from(wrapped) + (1i128 << 32))
                    .to_string(),
                (i128::from(wrapped) - (1i128 << 32))
                    .to_string(),
                (i128::from(wrapped) + (1i128 << 64))
                    .to_string(),
                (i128::from(wrapped) - (1i128 << 64))
                    .to_string(),
                (i128::from(wrapped) + (1i128 << 96))
                    .to_string(),
                // 2^127 + id: one past `i128::MAX` by
                // id + 1, spelled out (no `i128` holds
                // it); last group 728 + id stays three
                // digits for every registered id.
                format!(
                    "170141183460469231731687303715884105{}",
                    728 + wrapped
                ),
                // 2^128 + id / -(2^128 - id): one whole
                // `u128` turn either way, same spelling
                // trick on the 456 tail.
                format!(
                    "340282366920938463463374607431768211{}",
                    456 + wrapped
                ),
                format!(
                    "-340282366920938463463374607431768211{}",
                    456 - wrapped
                ),
                // Signed / leading-zero / padded wrap
                // refuses identically, echo trimmed.
                format!(
                    "  +000{}\t",
                    i128::from(wrapped) + (1i128 << 64)
                ),
            ] {
                let trimmed = value.trim();
                let (negative, digits) =
                    match trimmed.strip_prefix('-') {
                        Some(rest) => (true, rest),
                        None => (
                            false,
                            trimmed
                                .strip_prefix('+')
                                .unwrap_or(trimmed),
                        ),
                    };
                let mut residue: u64 = 0;
                for byte in digits.bytes() {
                    assert!(
                        byte.is_ascii_digit(),
                        "flat config {value:?} digits"
                    );
                    residue = (residue * 10
                        + u64::from(byte - b'0'))
                        % (1u64 << 32);
                }
                let truncated = (if negative && residue != 0 {
                    (1u64 << 32) - residue
                } else {
                    residue
                }) as u32 as i32;
                assert_eq!(
                    truncated, wrapped,
                    "flat config {value:?} wrap precondition"
                );
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &value
                        ),
                        Err(
                            BiomeSourceLaneError::UnknownJavaBiome(
                                ref got
                            )
                        ) if got == trimmed
                    ),
                    "flat config {value:?} must refuse \
                     typed, not wrap to biome {wrapped}"
                );
            }
        }
        // Remaining widths, EVERY registered id: the
        // loop above pins whole 2^32/2^64/2^128 turns,
        // +2^96 and +2^127, but a parse or cast at any
        // other width would slip between them. Narrow
        // turns (2^8/2^16/2^24) still fit `i32`, so
        // they must take the raw-id path and refuse as
        // the typed unknown-id error naming the exact
        // untruncated value -- a narrowing cast at
        // that width would instead accept `wrapped`.
        // Wide byte-multiple turns (2^40..2^120, plus
        // the missing -2^96 and -2^127 directions) do
        // not fit `i32` and must refuse typed
        // `UnknownJavaBiome` echoing the trimmed text:
        // never `Ok(wrapped)`, never the unknown-id
        // variant (reserved for values fitting `i32`).
        for &(wrapped, _name) in BIOME_NAMES {
            for shift in [8u32, 16, 24] {
                for turn in [1i32 << shift, -(1i32 << shift)] {
                    let value = wrapped + turn;
                    assert_eq!(
                        value.rem_euclid(1i32 << shift),
                        wrapped,
                        "flat narrow wrap precondition \
                         id {wrapped} shift {shift}"
                    );
                    assert!(
                        !BIOME_NAMES
                            .iter()
                            .any(|&(id, _)| id == value),
                        "flat narrow wrap value {value} \
                         must be unregistered"
                    );
                    assert!(
                        matches!(
                            BedrockBiomeSource::flat_from_config(
                                &value.to_string()
                            ),
                            Err(
                                BiomeSourceLaneError::UnknownBedrockBiomeId(
                                    got
                                )
                            ) if got == value
                        ),
                        "flat config {value} must refuse \
                         exact, not narrow-wrap to {wrapped}"
                    );
                }
            }
            // Padded leading-zero narrow wrap refuses
            // with the same exact id, not the echo and
            // not the wrapped biome.
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(
                        &format!("  +000{}\t", wrapped + 256)
                    ),
                    Err(
                        BiomeSourceLaneError::UnknownBedrockBiomeId(
                            got
                        )
                    ) if got == wrapped + 256
                ),
                "flat padded narrow wrap id {wrapped}"
            );
            for shift in
                [40u32, 48, 56, 72, 80, 88, 104, 112, 120]
            {
                for turn in [1i128 << shift, -(1i128 << shift)]
                {
                    let value = i128::from(wrapped) + turn;
                    assert_eq!(
                        value as i32, wrapped,
                        "flat wide wrap precondition \
                         id {wrapped} shift {shift}"
                    );
                    let text = value.to_string();
                    assert!(
                        matches!(
                            BedrockBiomeSource::flat_from_config(
                                &text
                            ),
                            Err(
                                BiomeSourceLaneError::UnknownJavaBiome(
                                    ref got
                                )
                            ) if got == &text
                        ),
                        "flat config {text} must refuse \
                         typed, not wrap to biome {wrapped}"
                    );
                }
            }
            // The -2^96 direction the loop above omits,
            // and a padded leading-zero negative 2^64
            // turn (echo is the trimmed text, sign and
            // zeros kept).
            for text in [
                (i128::from(wrapped) - (1i128 << 96))
                    .to_string(),
                format!(
                    "  -000{}\t",
                    (1i128 << 64) - i128::from(wrapped)
                ),
            ] {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &text
                        ),
                        Err(
                            BiomeSourceLaneError::UnknownJavaBiome(
                                ref got
                            )
                        ) if got == text.trim()
                    ),
                    "flat config {text:?} must refuse \
                     typed, not wrap to biome {wrapped}"
                );
            }
            // -(2^127) + id, spelled out (no `i128`
            // holds it); the 728 tail stays three
            // digits for every registered id, proved
            // here, and the wrap itself is proved by
            // folding the digits modulo 2^32.
            assert!(
                (100..=999).contains(&(728 - wrapped)),
                "flat -2^127 tail id {wrapped}"
            );
            let neg127 = format!(
                "-170141183460469231731687303715884105{}",
                728 - wrapped
            );
            let mut residue: u64 = 0;
            for byte in neg127[1..].bytes() {
                assert!(
                    byte.is_ascii_digit(),
                    "flat config {neg127} digits"
                );
                residue = (residue * 10
                    + u64::from(byte - b'0'))
                    % (1u64 << 32);
            }
            let truncated = (if residue == 0 {
                0
            } else {
                (1u64 << 32) - residue
            }) as u32 as i32;
            assert_eq!(
                truncated, wrapped,
                "flat config {neg127} wrap precondition"
            );
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(
                        &neg127
                    ),
                    Err(
                        BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )
                    ) if got == &neg127
                ),
                "flat config {neg127} must refuse typed, \
                 not wrap to biome {wrapped}"
            );
        }
        // Remaining widths proper: every NON-byte-multiple
        // width between the byte multiples pinned above.
        // A parse/cast need not be byte-sized to wrap --
        // a bitfield, a masked accumulator, or a
        // `rem_euclid(1 << shift)` at any shift 9..=126
        // (shift 8 is the narrowest width holding every
        // registered id, max 193 < 256; 127/128 and every
        // byte multiple are pinned above) truncates
        // `wrapped +/- 2^shift` back onto `wrapped`
        // (precondition proved per value), so acceptance
        // at any of those widths would silently configure
        // that biome. Classification follows the actual
        // `i32` fit, not the shift: values fitting `i32`
        // (small shifts, and the whole negative 2^31
        // turn) refuse as the typed unknown-id error
        // naming the exact untruncated value, values past
        // `i32` refuse typed `UnknownJavaBiome` echoing
        // the trimmed text -- never `Ok(wrapped)`, at
        // either turn, plain or signed/leading-zero/
        // padded spelling.
        for &(wrapped, _name) in BIOME_NAMES {
            for shift in 9u32..=126 {
                if shift % 8 == 0 {
                    continue;
                }
                for turn in [1i128 << shift, -(1i128 << shift)] {
                    let value = i128::from(wrapped) + turn;
                    assert_eq!(
                        value.rem_euclid(1i128 << shift),
                        i128::from(wrapped),
                        "flat remaining-width wrap \
                         precondition id {wrapped} \
                         shift {shift}"
                    );
                    let padded = if value >= 0 {
                        format!("  +000{value}\t")
                    } else {
                        format!("  -000{}\t", -value)
                    };
                    for spelling in [value.to_string(), padded] {
                        match i32::try_from(value) {
                            Ok(exact) => {
                                assert!(
                                    !BIOME_NAMES
                                        .iter()
                                        .any(|&(id, _)| id == exact),
                                    "flat remaining-width value \
                                     {exact} must be \
                                     unregistered"
                                );
                                assert!(
                                    matches!(
                                        BedrockBiomeSource::flat_from_config(
                                            &spelling
                                        ),
                                        Err(
                                            BiomeSourceLaneError::UnknownBedrockBiomeId(
                                                got
                                            )
                                        ) if got == exact
                                    ),
                                    "flat config {spelling:?} \
                                     must refuse exact, not \
                                     wrap at width {shift} \
                                     to {wrapped}"
                                );
                            }
                            Err(_) => {
                                assert!(
                                    matches!(
                                        BedrockBiomeSource::flat_from_config(
                                            &spelling
                                        ),
                                        Err(
                                            BiomeSourceLaneError::UnknownJavaBiome(
                                                ref got
                                            )
                                        ) if got == spelling.trim()
                                    ),
                                    "flat config {spelling:?} \
                                     must refuse typed, not \
                                     wrap at width {shift} \
                                     to {wrapped}"
                                );
                            }
                        }
                    }
                }
            }
        }
        // flat_non_byte_widths_outside_sweep: the
        // non-byte sweep above stops at both ends --
        // widths 1..=7 below it and 129..=191 above
        // the widest machine integer. A sub-byte field
        // truncating 129 onto plains (width 7), or a
        // masked accumulator wider than `u128`, wraps
        // exactly the same way, so pin both ends too,
        // EVERY registered id the width can hold
        // (widths 1..=7 hold only ids below 2^shift;
        // an id at/above it cannot be that width's
        // wrap target). Sub-byte values fit `i32`, so
        // they refuse as the typed unknown-id error
        // naming the exact untruncated value; the
        // past-`u128` values refuse typed
        // `UnknownJavaBiome` echoing the trimmed text,
        // plain and signed/leading-zero/padded. The
        // wide values are spelled by decimal doubling
        // (no machine integer holds 2^191) and their
        // wrap is proved by folding the digits modulo
        // 2^32, as above -- never `Ok(wrapped)` at
        // any of these widths either.
        for &(wrapped, _name) in BIOME_NAMES {
            assert!(
                (0..256).contains(&wrapped),
                "flat wrap target id {wrapped}"
            );
            for shift in 1u32..=7 {
                if wrapped >= (1i32 << shift) {
                    continue;
                }
                for value in [
                    wrapped + (1i32 << (shift + 8)),
                    wrapped - (1i32 << (shift + 8)),
                ] {
                    assert_eq!(
                        value.rem_euclid(1i32 << shift),
                        wrapped,
                        "flat sub-byte wrap precondition \
                         id {wrapped} shift {shift}"
                    );
                    assert!(
                        !BIOME_NAMES
                            .iter()
                            .any(|&(id, _)| id == value),
                        "flat sub-byte wrap value {value} \
                         must be unregistered"
                    );
                    assert!(
                        matches!(
                            BedrockBiomeSource::flat_from_config(
                                &value.to_string()
                            ),
                            Err(
                                BiomeSourceLaneError::UnknownBedrockBiomeId(
                                    got
                                )
                            ) if got == value
                        ),
                        "flat config {value} must refuse \
                         exact, not wrap at width {shift} \
                         to {wrapped}"
                    );
                }
            }
            for shift in 129u32..=191 {
                if shift % 8 == 0 {
                    continue;
                }
                // Decimal digits of 2^shift, least
                // significant first, by doubling.
                let mut digits = vec![1u8];
                for _ in 0..shift {
                    let mut carry = 0u8;
                    for digit in &mut digits {
                        let doubled = *digit * 2 + carry;
                        *digit = doubled % 10;
                        carry = doubled / 10;
                    }
                    if carry != 0 {
                        digits.push(carry);
                    }
                }
                // 2^shift + wrapped, digitwise.
                let mut plus = digits.clone();
                let mut carry = wrapped;
                let mut index = 0usize;
                while carry > 0 {
                    if index == plus.len() {
                        plus.push(0);
                    }
                    let sum =
                        i32::from(plus[index]) + carry % 10;
                    carry = carry / 10 + sum / 10;
                    plus[index] = (sum % 10) as u8;
                    index += 1;
                }
                // 2^shift - wrapped, digitwise, so the
                // negative turn is spelled
                // `-(2^shift - wrapped)`.
                let mut minus = digits;
                let mut borrow = wrapped;
                let mut index = 0usize;
                while borrow > 0 {
                    let sub = borrow % 10;
                    borrow /= 10;
                    if i32::from(minus[index]) >= sub {
                        minus[index] =
                            (i32::from(minus[index]) - sub)
                                as u8;
                    } else {
                        minus[index] = (i32::from(minus[index])
                            + 10
                            - sub) as u8;
                        borrow += 1;
                    }
                    index += 1;
                }
                let render = |digits: &[u8]| {
                    let mut end = digits.len();
                    while end > 1 && digits[end - 1] == 0 {
                        end -= 1;
                    }
                    digits[..end]
                        .iter()
                        .rev()
                        .map(|digit| char::from(b'0' + *digit))
                        .collect::<String>()
                };
                let plus = render(&plus);
                let minus = render(&minus);
                for spelling in [
                    plus.clone(),
                    format!("-{minus}"),
                    format!("  +000{plus}\t"),
                    format!("  -000{minus}\t"),
                ] {
                    let trimmed = spelling.trim();
                    let (negative, body) =
                        match trimmed.strip_prefix('-') {
                            Some(rest) => (true, rest),
                            None => (
                                false,
                                trimmed
                                    .strip_prefix('+')
                                    .unwrap_or(trimmed),
                            ),
                        };
                    let mut residue: u64 = 0;
                    for byte in body.bytes() {
                        assert!(
                            byte.is_ascii_digit(),
                            "flat config {spelling:?} digits"
                        );
                        residue = (residue * 10
                            + u64::from(byte - b'0'))
                            % (1u64 << 32);
                    }
                    let truncated = (if negative && residue != 0 {
                        (1u64 << 32) - residue
                    } else {
                        residue
                    }) as u32 as i32;
                    assert_eq!(
                        truncated, wrapped,
                        "flat config {spelling:?} wrap \
                         precondition width {shift}"
                    );
                    assert!(
                        matches!(
                            BedrockBiomeSource::flat_from_config(
                                &spelling
                            ),
                            Err(
                                BiomeSourceLaneError::UnknownJavaBiome(
                                    ref got
                                )
                            ) if got == trimmed
                        ),
                        "flat config {spelling:?} must \
                         refuse typed, not wrap at width \
                         {shift} to {wrapped}"
                    );
                }
            }
        }
        // Boundary exactness: the largest/smallest values
        // that DO fit `i32` take the raw-id path and refuse
        // as the typed unknown-id error naming the parsed
        // id, while one past either end (above) refuses
        // naming the text -- the parse boundary is `i32`
        // itself, not a wrap/clamp window around it.
        for (value, id) in [
            ("2147483647", i32::MAX),
            ("-2147483648", i32::MIN),
            ("+2147483647", i32::MAX),
            ("0002147483647", i32::MAX),
            ("-0002147483648", i32::MIN),
            (" 2147483647\t", i32::MAX),
            (" -2147483648\t", i32::MIN),
            ("+0002147483647", i32::MAX),
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownBedrockBiomeId(
                        got
                    )) if got == id
                ),
                "flat config {value:?}"
            );
        }
        // Numeric-shaped but not whole-string decimal:
        // namespaced digits, hex, a decimal point, digit
        // grouping, a doubled sign, non-ASCII digits, and
        // a bare sign are none of them a decimal id and
        // none of them a biome name either -- each refuses
        // naming the trimmed value, never resolving via
        // the name table to a substitute biome.
        for value in [
            "minecraft:2147483648",
            ":2147483648",
            "0x80000000",
            "2147483648.0",
            "2_147_483_648",
            "++2147483648",
            "--2147483649",
            // Non-decimal numeric forms refuse in the
            // numeric branch, never via the name table:
            // hex at/inside/past the i32 boundary (the
            // boundary does not make `0x7fffffff` a typed
            // id error -- only whole-string decimal takes
            // that path), binary/octal, scientific, bare
            // fraction/trailing point, signed and
            // namespaced non-decimals, inf/nan, and a
            // digit-led token.
            "0x7fffffff",
            "-0x80000000",
            "+0x2",
            "0b10",
            "0o2",
            "2e0",
            "1e+2",
            ".5",
            "5.",
            "+.5",
            "minecraft:0x2",
            ":0b10",
            "minecraft:2",
            ":2",
            " 0x2\t",
            "inf",
            "-inf",
            "NaN",
            "2desert",
            "\u{ff12}\u{ff11}\u{ff14}\u{ff17}\u{ff14}\
             \u{ff18}\u{ff13}\u{ff16}\u{ff14}\u{ff18}",
            "+",
            "-",
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got == value.trim()
                ),
                "flat config {value:?}"
            );
        }
        // Long-input overflow: length alone must not
        // change the refusal -- no truncation of the
        // echoed value, no panic, no wrap/clamp -- and
        // length alone must not create one either:
        // thousands of leading zeros still parse as the
        // small id they spell (a length-capped parse
        // would refuse a valid flat biome, a truncating
        // echo would misname the bad one).
        let long_nines = "9".repeat(4096);
        for value in [
            long_nines.clone(),
            format!("-{long_nines}"),
            format!("+{long_nines}"),
            format!("{}2147483648", "0".repeat(4096)),
            format!("-{}2147483649", "0".repeat(4096)),
            format!("  {long_nines}\t"),
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(&value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value.trim()
                        && got.len() == value.trim().len()
                ),
                "flat long overflow len {} must refuse \
                 typed with untruncated echo",
                value.len()
            );
        }
        assert_eq!(
            BedrockBiomeSource::flat_from_config(&format!(
                "{}1",
                "0".repeat(4096)
            ))
            .unwrap()
            .possible_bedrock_ids(),
            vec![BIOME_PLAINS],
            "flat long leading zeros still spell plains"
        );
        assert!(
            matches!(
                BedrockBiomeSource::flat_from_config(&format!(
                    "{}2147483647",
                    "0".repeat(4096)
                )),
                Err(
                    BiomeSourceLaneError::UnknownBedrockBiomeId(
                        got
                    )
                ) if got == i32::MAX
            ),
            "flat long leading zeros at i32::MAX"
        );
        // Decimal-shifted wrap-to-valid, EVERY
        // registered id: `2^32 * 10^32 + id` and
        // `id - 2^32 * 10^32`, spelled by concatenation
        // (42-43 digits, past `i128` either way), both
        // truncate (`as i32`) back onto `id` -- proved
        // per value by digit folding, not assumed from
        // the construction. A wrapping accumulator over
        // a long digit string would accept that biome;
        // flat config must refuse typed, echo exact.
        for &(wrapped, _name) in BIOME_NAMES {
            let positive =
                format!("4294967296{wrapped:0>32}");
            let negative = if wrapped == 0 {
                format!("-4294967296{:0>32}", 0)
            } else {
                format!(
                    "-4294967295{:0>32}",
                    10i128.pow(32) - i128::from(wrapped)
                )
            };
            for value in [positive, negative] {
                let (is_negative, digits) =
                    match value.strip_prefix('-') {
                        Some(rest) => (true, rest),
                        None => (false, value.as_str()),
                    };
                let mut residue: u64 = 0;
                for byte in digits.bytes() {
                    assert!(
                        byte.is_ascii_digit(),
                        "flat config {value:?} digits"
                    );
                    residue = (residue * 10
                        + u64::from(byte - b'0'))
                        % (1u64 << 32);
                }
                let truncated =
                    (if is_negative && residue != 0 {
                        (1u64 << 32) - residue
                    } else {
                        residue
                    }) as u32 as i32;
                assert_eq!(
                    truncated, wrapped,
                    "flat config {value:?} wrap precondition"
                );
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &value
                        ),
                        Err(
                            BiomeSourceLaneError::UnknownJavaBiome(
                                ref got
                            )
                        ) if got == &value
                    ),
                    "flat config {value:?} must refuse \
                     typed, not wrap to biome {wrapped}"
                );
            }
        }
        // No-name-fallback is structural, not just
        // behavioural: the overflow refusal above is the
        // same variant the name lookup returns today, so
        // behaviour alone cannot distinguish "refused by
        // the numeric path" from "fell through and no
        // numeric name exists yet". Pin the production
        // body: the digit check and the `return`ing `i32`
        // parse decide numeric-shaped values BEFORE the
        // single name lookup, so a future numeric row in
        // a biome table can never resolve an out-of-range
        // id instead of refusing it. Needles concat!-split
        // so this test cannot self-match the slice search.
        const SOURCE: &str = include_str!("biome_source.rs");
        let start = SOURCE
            .find(concat!("pub fn flat_from_", "config("))
            .expect("flat_from_config");
        let stop = SOURCE[start..]
            .find(concat!("pub fn checker", "board("))
            .map(|offset| start + offset)
            .expect("checkerboard");
        let body = &SOURCE[start..stop];
        let digit_check = body
            .find(concat!("is_ascii_", "digit"))
            .expect("numeric digit check");
        let numeric_parse = body
            .find(concat!("return match value.parse::<", "i32>()"))
            .expect("returning numeric parse");
        let name_lookup = body
            .find(concat!("bedrock_id_for_", "name(value)"))
            .expect("name lookup");
        assert!(
            digit_check < numeric_parse
                && numeric_parse < name_lookup,
            "numeric path must decide before name lookup"
        );
        let non_decimal_refusal = body
            .find(concat!(
                "flat_non_decimal_numeric_refused_",
                "before_name_lookup"
            ))
            .expect("non-decimal numeric refusal");
        assert!(
            numeric_parse < non_decimal_refusal
                && non_decimal_refusal < name_lookup,
            "non-decimal numeric refusal must precede \
             the name lookup"
        );
        assert_eq!(
            body.matches(concat!("bedrock_id_for_", "name("))
                .count(),
            1,
            "exactly one name lookup in flat_from_config"
        );
        // Overflow refusal is not a wrap/clamp in
        // disguise: no narrowing cast, saturating or
        // wrapping arithmetic, clamp/min/max window, or
        // plains substitute anywhere in the body -- the
        // returning `i32` parse above is the only
        // numeric decision an overflow value can take.
        for forbidden in [
            concat!(" as i", "32"),
            concat!(" as u", "32"),
            concat!(" as i", "64"),
            concat!(" as u", "64"),
            concat!(" as i", "128"),
            concat!(".saturating", "_"),
            concat!("wrapping", "_"),
            concat!(".clamp", "("),
            concat!(".min", "("),
            concat!(".max", "("),
            concat!("BIOME", "_PLAINS"),
        ] {
            assert!(
                !body.contains(forbidden),
                "flat_from_config must not contain \
                 {forbidden:?} (wrap/clamp/substitute)"
            );
        }
    }

    #[test]
    fn flat_from_config_matches_resolve_path_for_every_bedrock_name() {
        // Exhaustive, not sampled: every Bedrock name in
        // the full table, in every identifier spelling the
        // resolve path accepts, plus its decimal id form,
        // must land on exactly the id the
        // resolved-definition path answers for that name —
        // a name the resolve path accepts but flat config
        // refused (or mapped elsewhere) would make the
        // same configured biome valid in a JSON document
        // and invalid in flat config. The two Bedrock
        // aliases are pinned the same way, including the
        // canonical Java name the constructed source
        // reports back.
        for (id, name) in BIOME_NAMES {
            // Resolved path agrees in every identifier
            // spelling, not only bare: a spelling one path
            // accepted and the other refused would make the
            // same biome valid in one surface only.
            for spelling in [
                (*name).to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
            ] {
                assert_eq!(
                    bedrock_id_for_resolved_name(&spelling).unwrap(),
                    *id,
                    "resolved {spelling}"
                );
            }
            for value in [
                (*name).to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
                format!("  minecraft:{name}\t"),
                id.to_string(),
                // Signed / leading-zero / padded decimal
                // spellings are the same whole-string id
                // for every row, not only plains.
                format!("+{id}"),
                format!("{id:03}"),
                format!(" {id} "),
            ] {
                let mut source =
                    BedrockBiomeSource::flat_from_config(&value)
                        .unwrap_or_else(|e| {
                            panic!("flat config {value:?}: {e}")
                        });
                assert_eq!(
                    source.possible_bedrock_ids(),
                    vec![*id],
                    "flat config {value:?}"
                );
                // Possible-set and sample agree, extremes
                // included, and a fixed source never
                // fabricates an End variant.
                assert_eq!(
                    source
                        .sample_quart(
                            [i32::MAX, 0, i32::MIN],
                            &mut SampleInputs::none()
                        )
                        .unwrap(),
                    *id,
                    "flat config {value:?} sample"
                );
                assert!(
                    source.possible_end_variants().is_empty(),
                    "flat config {value:?} end variants"
                );
            }
            // Foreign namespace and uppercase are refused
            // for every row, echoing the trimmed value:
            // neither is normalised into this biome.
            for value in [
                format!("velors:{name}"),
                format!("minecraft:{}", name.to_ascii_uppercase()),
                format!("  velors:{name}\t"),
            ] {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(&value),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == value.trim()
                    ),
                    "flat config {value:?}"
                );
            }
        }
        // The Java overworld name table exhaustively too:
        // names that differ from the shipped Bedrock
        // identifier (`windswept_hills` vs `extreme_hills`)
        // resolve through flat config and the resolved
        // path to the same id, in every spelling.
        for (id, name) in BEDROCK_BIOME_NAMES {
            for value in [
                (*name).to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
            ] {
                assert_eq!(
                    bedrock_id_for_resolved_name(&value).unwrap(),
                    *id,
                    "resolved {value}"
                );
                assert_eq!(
                    BedrockBiomeSource::flat_from_config(&value)
                        .unwrap_or_else(|e| {
                            panic!("flat config {value:?}: {e}")
                        })
                        .possible_bedrock_ids(),
                    vec![*id],
                    "flat config {value:?}"
                );
            }
        }
        for (alias, id, canonical) in [
            ("hell", BIOME_HELL, "minecraft:nether_wastes"),
            (
                "soulsand_valley",
                BIOME_SOULSAND_VALLEY,
                "minecraft:soul_sand_valley",
            ),
            (
                "mushroom_island_shore",
                15,
                "minecraft:mushroom_field_shore",
            ),
        ] {
            assert_eq!(bedrock_id_for_resolved_name(alias).unwrap(), id);
            // The canonical Java name itself is a flat
            // spelling of the same biome (never refused
            // while its Bedrock alias is accepted), on
            // both paths.
            let canonical_bare =
                canonical.strip_prefix("minecraft:").unwrap();
            assert_eq!(
                bedrock_id_for_resolved_name(canonical_bare).unwrap(),
                id,
                "resolved {canonical_bare}"
            );
            for value in [
                alias.to_owned(),
                format!(":{alias}"),
                format!("minecraft:{alias}"),
                format!("  {alias}\t"),
                canonical_bare.to_owned(),
                format!(":{canonical_bare}"),
                format!("minecraft:{canonical_bare}"),
            ] {
                let source = BedrockBiomeSource::flat_from_config(&value)
                    .unwrap_or_else(|e| panic!("flat config {value:?}: {e}"));
                assert_eq!(source.possible_bedrock_ids(), vec![id], "{value:?}");
                assert_eq!(
                    source.possible_java_names(),
                    vec![canonical.to_owned()],
                    "{value:?}"
                );
            }
        }
        // Unknown ids: every gap id around the table (and
        // just outside it) refuses as the typed id error
        // naming the id, never as a name error or plains.
        for id in -2..=200 {
            if BIOME_NAMES.iter().any(|(known, _)| *known == id) {
                continue;
            }
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(&id.to_string()),
                    Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                        if got == id
                ),
                "flat config id {id}"
            );
        }
        // Decimal i32 extremes parse, so they refuse as
        // the typed id error naming the exact id — the
        // boundary against the overflow spellings above,
        // which refuse as name errors instead.
        for id in [i32::MAX, i32::MIN] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(&id.to_string()),
                    Err(BiomeSourceLaneError::UnknownBedrockBiomeId(got))
                        if got == id
                ),
                "flat config id {id}"
            );
        }
        // Unknown/malformed names and non-decimal numeric
        // spellings refuse as the typed name error echoing
        // the trimmed value: foreign namespace, tag form,
        // uppercase, hex/underscore/float spellings, a
        // namespaced number, and bare signs are none of
        // them a biome, and none is normalised into one.
        for value in [
            "velors:plains",
            "#minecraft:is_overworld",
            "minecraft:Plains",
            "0x2",
            "1_0",
            "2.0",
            "minecraft:2",
            "+",
            "-",
            "+-1",
            "desert/",
            "/desert",
        ] {
            assert!(
                matches!(
                    BedrockBiomeSource::flat_from_config(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(ref got))
                        if got == value
                ),
                "flat config {value:?}"
            );
        }
        // The one deliberate difference from the resolve
        // path, pinned so it cannot drift silently: the
        // four Java-only End names collapse to `the_end`
        // (9) for a resolved definition but refuse here —
        // direct config construction never invents that
        // collapse; `the_end` / `9` above are the flat
        // spellings of the End.
        for name in [
            "end_highlands",
            "end_midlands",
            "small_end_islands",
            "end_barrens",
        ] {
            // Resolved collapse in every identifier
            // spelling Horizon normalises.
            for spelling in [
                name.to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
            ] {
                assert_eq!(
                    bedrock_id_for_resolved_name(&spelling).unwrap(),
                    9,
                    "resolved {spelling}"
                );
            }
            // Flat refusal in every such spelling, padded
            // included (echo is the trimmed value), plus
            // the malformed twins neither path may
            // normalise into the collapse: foreign
            // namespace, uppercase, double namespace.
            for value in [
                name.to_owned(),
                format!(":{name}"),
                format!("minecraft:{name}"),
                format!("  minecraft:{name}\t"),
                format!("velors:{name}"),
                format!("minecraft:{}", name.to_ascii_uppercase()),
                format!("minecraft:minecraft:{name}"),
            ] {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(&value),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == value.trim()
                    ),
                    "flat config {value:?}"
                );
            }
            for spelling in [
                format!("velors:{name}"),
                format!("minecraft:{}", name.to_ascii_uppercase()),
                format!("minecraft:minecraft:{name}"),
            ] {
                assert!(
                    matches!(
                        bedrock_id_for_resolved_name(&spelling),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &spelling
                    ),
                    "resolved {spelling:?}"
                );
            }
        }
        // Control: `the_end` itself is the flat End
        // spelling — every identifier and decimal form
        // constructs the fixed source reporting id 9,
        // canonical name `minecraft:the_end`, no End
        // variant (that belongs to the End source), and
        // sampling 9; the resolved path agrees.
        for value in [
            "the_end".to_owned(),
            ":the_end".to_owned(),
            "minecraft:the_end".to_owned(),
            "  minecraft:the_end\t".to_owned(),
            "9".to_owned(),
            "+9".to_owned(),
            "09".to_owned(),
            " 9 ".to_owned(),
        ] {
            let mut source = BedrockBiomeSource::flat_from_config(&value)
                .unwrap_or_else(|e| panic!("flat config {value:?}: {e}"));
            assert_eq!(source.possible_bedrock_ids(), vec![9], "{value:?}");
            assert_eq!(
                source.possible_java_names(),
                vec!["minecraft:the_end".to_owned()],
                "{value:?}"
            );
            assert!(
                source.possible_end_variants().is_empty(),
                "{value:?}"
            );
            assert_eq!(
                source
                    .sample_quart(
                        [i32::MAX, 0, i32::MIN],
                        &mut SampleInputs::none()
                    )
                    .unwrap(),
                9,
                "{value:?}"
            );
        }
        for spelling in ["the_end", ":the_end", "minecraft:the_end"] {
            assert_eq!(
                bedrock_id_for_resolved_name(spelling).unwrap(),
                9,
                "resolved {spelling}"
            );
        }
    }

    #[test]
    fn flat_exhaustive_consistency_and_java_only_end_refusal() {
        // The pin above checks flat against the resolved
        // path per spelling and refuses a hard-coded list
        // of four Java-only End names. This pin derives
        // that set from the typed `EndBiome::ALL` / End
        // source reports instead, so a new End variant or
        // name cannot slip past a stale list, and pins
        // flat(name) = flat(id) = flat(canonical reported
        // name) = fixed(id) for every id in either biome
        // table -- the four constructions a flat config
        // can reach must be one source, never four.
        let mut ids: BTreeSet<i32> = BTreeSet::new();
        for (id, name) in BIOME_NAMES
            .iter()
            .chain(BEDROCK_BIOME_NAMES.iter())
        {
            ids.insert(*id);
            assert_eq!(
                BedrockBiomeSource::flat_from_config(name)
                    .unwrap_or_else(|e| {
                        panic!("flat config {name:?}: {e}")
                    })
                    .possible_bedrock_ids(),
                vec![*id],
                "flat config {name:?}"
            );
        }
        for id in ids {
            let fixed = BedrockBiomeSource::fixed(id).unwrap();
            let canonical = fixed.possible_java_names();
            assert_eq!(canonical.len(), 1, "id {id}");
            assert_eq!(
                fixed.try_possible_java_names().unwrap(),
                canonical,
                "id {id}"
            );
            let bare = canonical[0]
                .strip_prefix("minecraft:")
                .unwrap()
                .to_owned();
            for value in [id.to_string(), canonical[0].clone(), bare] {
                let mut flat =
                    BedrockBiomeSource::flat_from_config(&value)
                        .unwrap_or_else(|e| {
                            panic!("flat config {value:?}: {e}")
                        });
                assert_eq!(
                    flat.possible_bedrock_ids(),
                    vec![id],
                    "flat config {value:?}"
                );
                assert_eq!(
                    flat.possible_java_names(),
                    canonical,
                    "flat config {value:?}"
                );
                assert_eq!(
                    flat.try_possible_java_names().unwrap(),
                    canonical,
                    "flat config {value:?}"
                );
                assert!(
                    flat.possible_end_variants().is_empty(),
                    "flat config {value:?}"
                );
                for quart in [
                    [0, 0, 0],
                    [i32::MAX, 0, i32::MIN],
                    [i32::MIN, 64, i32::MAX],
                ] {
                    assert_eq!(
                        flat.sample_quart(
                            quart,
                            &mut SampleInputs::none()
                        )
                        .unwrap(),
                        id,
                        "flat config {value:?} quart {quart:?}"
                    );
                }
            }
        }
        // Java-only End refusal, derived exhaustively:
        // the End source reports exactly `EndBiome::ALL`,
        // every variant collapses to id 9 on the resolved
        // path, and exactly one variant (Center /
        // `the_end`, the only one present in a Bedrock
        // table) is flat-constructible. Every other
        // variant refuses flat and direct name lookup in
        // every identifier spelling, echoing the value.
        assert_eq!(BIOME_THE_END, 9);
        assert_eq!(EndBiome::ALL.len(), 5);
        let end = BedrockBiomeSource::end();
        assert_eq!(
            end.possible_end_variants(),
            EndBiome::ALL.to_vec()
        );
        assert_eq!(
            end.possible_java_names()
                .into_iter()
                .collect::<BTreeSet<_>>(),
            EndBiome::ALL
                .iter()
                .map(|variant| variant.java_name().to_owned())
                .collect::<BTreeSet<_>>()
        );
        let accepted: Vec<EndBiome> = EndBiome::ALL
            .into_iter()
            .filter(|variant| {
                BedrockBiomeSource::flat_from_config(
                    variant.java_name(),
                )
                .is_ok()
            })
            .collect();
        assert_eq!(accepted, vec![EndBiome::Center]);
        let java_only: BTreeSet<&str> = EndBiome::ALL
            .iter()
            .filter(|variant| **variant != EndBiome::Center)
            .map(|variant| {
                variant
                    .java_name()
                    .strip_prefix("minecraft:")
                    .unwrap()
            })
            .collect();
        assert_eq!(
            java_only,
            BTreeSet::from([
                "end_barrens",
                "end_highlands",
                "end_midlands",
                "small_end_islands",
            ])
        );
        for variant in EndBiome::ALL {
            assert_eq!(variant.bedrock_id(), 9, "{variant:?}");
            let bare = variant
                .java_name()
                .strip_prefix("minecraft:")
                .unwrap();
            let in_bedrock_table = BIOME_NAMES
                .iter()
                .chain(BEDROCK_BIOME_NAMES.iter())
                .any(|(_, name)| *name == bare);
            assert_eq!(
                in_bedrock_table,
                variant == EndBiome::Center,
                "{bare} table membership"
            );
            for spelling in [
                bare.to_owned(),
                format!(":{bare}"),
                variant.java_name().to_owned(),
                format!("  minecraft:{bare}\t"),
            ] {
                assert_eq!(
                    bedrock_id_for_resolved_name(spelling.trim())
                        .unwrap(),
                    9,
                    "resolved {spelling:?}"
                );
                if variant == EndBiome::Center {
                    assert_eq!(
                        BedrockBiomeSource::flat_from_config(
                            &spelling
                        )
                        .unwrap_or_else(|e| {
                            panic!("flat config {spelling:?}: {e}")
                        })
                        .possible_bedrock_ids(),
                        vec![9],
                        "flat config {spelling:?}"
                    );
                } else {
                    assert!(
                        matches!(
                            BedrockBiomeSource::flat_from_config(
                                &spelling
                            ),
                            Err(BiomeSourceLaneError::UnknownJavaBiome(
                                ref got
                            )) if got == spelling.trim()
                        ),
                        "flat config {spelling:?}"
                    );
                    assert!(
                        matches!(
                            bedrock_id_for_name(spelling.trim()),
                            Err(BiomeSourceLaneError::UnknownJavaBiome(
                                ref got
                            )) if got == spelling.trim()
                        ),
                        "direct lookup {spelling:?}"
                    );
                }
            }
        }
        // Refusal distinction, pinned as a table so the
        // three name classes cannot blur: a Java-only End
        // name is a *known* Java name -- `from_java_name`
        // recognises it and the resolved path collapses
        // it to 9 -- yet flat/direct construction refuses
        // it, because Bedrock has no such biome id and
        // the collapse is resolved-definitions-only. A
        // truly unknown name is known nowhere: every
        // entry point refuses it. The flat error variant
        // alone does NOT distinguish the two classes
        // (both are `UnknownJavaBiome` echoing the
        // spelling, never `UnknownBedrockBiomeId(9)`), so
        // no caller may read that variant as "not a Java
        // biome"; the distinction lives in
        // `from_java_name`/resolved acceptance. Center
        // (`the_end`, in the Bedrock table) is the only
        // End name flat accepts, pinned above.
        for variant in EndBiome::ALL {
            if variant == EndBiome::Center {
                continue;
            }
            let bare = variant
                .java_name()
                .strip_prefix("minecraft:")
                .unwrap();
            for spelling in [
                bare.to_owned(),
                format!(":{bare}"),
                variant.java_name().to_owned(),
            ] {
                assert_eq!(
                    EndBiome::from_java_name(&spelling),
                    Some(variant),
                    "known Java End name {spelling:?}"
                );
                assert_eq!(
                    bedrock_id_for_resolved_name(&spelling)
                        .unwrap(),
                    9,
                    "resolved collapse {spelling:?}"
                );
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &spelling
                        ),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &spelling
                    ),
                    "flat refusal {spelling:?}"
                );
            }
        }
        // Control: truly unknown -- refused everywhere,
        // with the same flat error variant as above.
        let unknown = "minecraft:not_a_biome";
        assert_eq!(EndBiome::from_java_name(unknown), None);
        assert!(
            matches!(
                bedrock_id_for_resolved_name(unknown),
                Err(BiomeSourceLaneError::UnknownJavaBiome(
                    ref got
                )) if got == unknown
            ),
            "resolved unknown {unknown:?}"
        );
        assert!(
            matches!(
                BedrockBiomeSource::flat_from_config(unknown),
                Err(BiomeSourceLaneError::UnknownJavaBiome(
                    ref got
                )) if got == unknown
            ),
            "flat unknown {unknown:?}"
        );
    }

    #[test]
    fn flat_end_center_spellings_exhaustive() {
        // Center is the only End variant flat config can
        // name (pinned above), so its spelling grammar
        // is pinned here exhaustively rather than by
        // the handful of examples above: every
        // identifier form crossed with every outer
        // padding pair, every decimal form (sign x
        // leading zeros x padding), and every
        // near-miss mutation class must land on
        // exactly one fixed source -- id 9, canonical
        // `minecraft:the_end`, no End variant, sampling
        // 9 at centre, outer, and extreme quarts with
        // no erosion input (a flat Center is a fixed
        // biome, never the five-way End source) -- or
        // refuse with the typed error echoing the
        // trimmed value. A spelling accepted here but
        // refused by direct/resolved lookup (or vice
        // versa) would make the same configured End
        // valid on one surface only; the decimal forms
        // are the one deliberate exception, flat-only,
        // pinned as such below.
        fn assert_flat_center(value: &str) {
            let mut source =
                BedrockBiomeSource::flat_from_config(value)
                    .unwrap_or_else(|e| {
                        panic!("flat config {value:?}: {e}")
                    });
            assert_eq!(
                source.possible_bedrock_ids(),
                vec![9],
                "{value:?}"
            );
            assert_eq!(
                source.possible_java_names(),
                vec!["minecraft:the_end".to_owned()],
                "{value:?}"
            );
            assert_eq!(
                source.try_possible_java_names().unwrap(),
                vec!["minecraft:the_end".to_owned()],
                "{value:?}"
            );
            assert!(
                source.possible_end_variants().is_empty(),
                "{value:?}"
            );
            for quart in [
                [0, 16, 0],
                [300, 16, 0],
                [-300, 16, 300],
                [i32::MAX, 0, i32::MIN],
                [i32::MIN, 64, i32::MAX],
            ] {
                assert_eq!(
                    source
                        .sample_quart(
                            quart,
                            &mut SampleInputs::none()
                        )
                        .unwrap(),
                    9,
                    "{value:?} quart {quart:?}"
                );
            }
        }
        assert_eq!(BIOME_THE_END, 9);
        assert_eq!(
            EndBiome::Center.java_name(),
            "minecraft:the_end"
        );
        assert_eq!(EndBiome::Center.bedrock_id(), 9);
        // `fixed(9)` reports identically, and the End
        // source is the contrast: it alone carries the
        // Center variant flat Center never fabricates.
        let fixed = BedrockBiomeSource::fixed(9).unwrap();
        assert_eq!(fixed.possible_bedrock_ids(), vec![9]);
        assert_eq!(
            fixed.possible_java_names(),
            vec!["minecraft:the_end".to_owned()]
        );
        assert!(fixed.possible_end_variants().is_empty());
        assert!(BedrockBiomeSource::end()
            .possible_end_variants()
            .contains(&EndBiome::Center));
        let paddings = ["", " ", "\t", "\r\n", " \t\r\n "];
        for form in ["the_end", ":the_end", "minecraft:the_end"] {
            // Unpadded, every surface agrees: Center.
            assert_eq!(
                EndBiome::from_java_name(form),
                Some(EndBiome::Center),
                "{form:?}"
            );
            assert_eq!(
                bedrock_id_for_name(form).unwrap(),
                9,
                "{form:?}"
            );
            assert_eq!(
                bedrock_id_for_resolved_name(form).unwrap(),
                9,
                "{form:?}"
            );
            // Every outer-padding pair is trimmed by
            // flat config and only by flat config.
            for prefix in paddings {
                for suffix in paddings {
                    assert_flat_center(&format!(
                        "{prefix}{form}{suffix}"
                    ));
                }
            }
            for padded in [
                format!(" {form}"),
                format!("{form}\t"),
                format!(" {form} "),
            ] {
                assert_eq!(
                    EndBiome::from_java_name(&padded),
                    None,
                    "{padded:?}"
                );
                assert!(
                    matches!(
                        bedrock_id_for_name(&padded),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &padded
                    ),
                    "direct {padded:?}"
                );
                assert!(
                    matches!(
                        bedrock_id_for_resolved_name(&padded),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &padded
                    ),
                    "resolved {padded:?}"
                );
            }
        }
        // Decimal Center, exhaustively: optional `+`,
        // any leading-zero run, every padding pair.
        // Flat-only: direct/resolved lookup and
        // `from_java_name` refuse the same token as a
        // name, so no other surface invents an id
        // parse.
        for sign in ["", "+"] {
            for zeros in 0..=18usize {
                let form =
                    format!("{sign}{}9", "0".repeat(zeros));
                assert_eq!(
                    EndBiome::from_java_name(&form),
                    None,
                    "{form:?}"
                );
                assert!(
                    matches!(
                        bedrock_id_for_name(&form),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &form
                    ),
                    "direct {form:?}"
                );
                assert!(
                    matches!(
                        bedrock_id_for_resolved_name(&form),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == &form
                    ),
                    "resolved {form:?}"
                );
                for prefix in paddings {
                    for suffix in paddings {
                        assert_flat_center(&format!(
                            "{prefix}{form}{suffix}"
                        ));
                    }
                }
            }
        }
        // Near-miss mutations refuse everywhere, flat
        // echoing the trimmed value: path mutations in
        // every identifier form, namespace mutations,
        // case/whitespace/punctuation inside the token,
        // plausible aliases (`end`/`center`/`centre`),
        // and the empty forms. None is normalised
        // into Center.
        let mut refused: Vec<String> = Vec::new();
        for path in [
            "THE_END",
            "The_End",
            "the_End",
            "the-end",
            "the.end",
            "the/end",
            "the_end/",
            "/the_end",
            "the__end",
            "theend",
            "the_end2",
            "2the_end",
            "end",
            "center",
            "centre",
            "the_end_",
            "_the_end",
            "the_end.",
            ".the_end",
        ] {
            refused.push(path.to_owned());
            refused.push(format!(":{path}"));
            refused.push(format!("minecraft:{path}"));
        }
        for value in [
            "velors:the_end",
            "minecraft2:the_end",
            "minecraf:the_end",
            "MINECRAFT:the_end",
            "Minecraft:the_end",
            "minecraft::the_end",
            "::the_end",
            ":minecraft:the_end",
            "minecraft:minecraft:the_end",
            "#the_end",
            "minecraft:#the_end",
            "#minecraft:the_end",
            "the_end!",
            "the_end\\",
            "minecraft:the_end\\",
            "thé_end",
            "minecraft:thé_end",
            "the end",
            "the\tend",
            "minecraft: the_end",
            "minecraft :the_end",
            "minecraft:the_end x",
            "the_end\nplains",
            "minecraft:",
            ":",
            "",
        ] {
            refused.push(value.to_owned());
        }
        for value in &refused {
            assert_eq!(
                EndBiome::from_java_name(value),
                None,
                "{value:?}"
            );
            for padded in
                [value.clone(), format!("  {value}\t")]
            {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &padded
                        ),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == value
                    ),
                    "flat {padded:?}"
                );
            }
            assert!(
                matches!(
                    bedrock_id_for_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "direct {value:?}"
            );
            assert!(
                matches!(
                    bedrock_id_for_resolved_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "resolved {value:?}"
            );
        }
        // Numeric near-misses of 9 refuse as the name
        // error on every surface, never wrapping,
        // grouping, or namespacing into Center; the
        // signed-negative forms are the one split:
        // flat parses the id and refuses it as the
        // typed id error naming -9, while
        // direct/resolved still refuse the token as a
        // name.
        for value in [
            "9.0",
            "9e0",
            "0x9",
            "0b1001",
            "9_",
            "_9",
            "9_0",
            "+ 9",
            "- 9",
            "++9",
            "+-9",
            "minecraft:9",
            ":9",
            "velors:9",
            "0002147483648",
        ] {
            assert_eq!(
                EndBiome::from_java_name(value),
                None,
                "{value:?}"
            );
            for padded in
                [value.to_owned(), format!("  {value}\t")]
            {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &padded
                        ),
                        Err(BiomeSourceLaneError::UnknownJavaBiome(
                            ref got
                        )) if got == value
                    ),
                    "flat {padded:?}"
                );
            }
            assert!(
                matches!(
                    bedrock_id_for_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "direct {value:?}"
            );
            assert!(
                matches!(
                    bedrock_id_for_resolved_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "resolved {value:?}"
            );
        }
        for value in ["-9", "-09", "-0009"] {
            assert_eq!(
                EndBiome::from_java_name(value),
                None,
                "{value:?}"
            );
            for padded in
                [value.to_owned(), format!("  {value}\t")]
            {
                assert!(
                    matches!(
                        BedrockBiomeSource::flat_from_config(
                            &padded
                        ),
                        Err(
                            BiomeSourceLaneError::UnknownBedrockBiomeId(
                                -9
                            )
                        )
                    ),
                    "flat {padded:?}"
                );
            }
            assert!(
                matches!(
                    bedrock_id_for_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "direct {value:?}"
            );
            assert!(
                matches!(
                    bedrock_id_for_resolved_name(value),
                    Err(BiomeSourceLaneError::UnknownJavaBiome(
                        ref got
                    )) if got == value
                ),
                "resolved {value:?}"
            );
        }
    }

    #[test]
    fn json_document_framing_never_partially_parses() {
        // A hand-edited config file can carry framing the
        // field-level pins above never exercise: surrounding
        // whitespace is ordinary JSON framing and decodes to
        // the same definition, but anything beyond the one
        // document — a second concatenated document, trailing
        // garbage, a BOM, or no document at all — must refuse
        // as Decode. A partial parse that used the first
        // document and ignored the tail would silently run a
        // biome source the file does not (only) say.
        let document = r#"{"type":"minecraft:fixed","biome":"minecraft:desert"}"#;
        let expected = decode_definition(document).unwrap();
        assert_eq!(
            decode_definition(&format!(" \t\r\n{document}\n ")).unwrap(),
            expected
        );
        for json in [
            format!("{document}{document}"),
            format!("{document} garbage"),
            format!("\u{feff}{document}"),
            String::new(),
            " \t\r\n".to_owned(),
        ] {
            assert!(
                matches!(
                    decode_definition(&json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json:?}"
            );
            assert!(
                matches!(
                    resolve_definition_json(&json, &BTreeMap::new(), 42),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "json {json:?}"
            );
        }
    }

    #[test]
    fn seeded_end_diagnostic_cache_keys_seeds_exactly() {
        // The cache test above interleaves only 42/-7, so a
        // cache key narrowed to 32 bits (or made absolute)
        // would still pass it while aliasing seeds that
        // differ only above bit 31, or only in sign, onto
        // one sampler. Pin exact i64 keying: high-bit
        // neighbours, the sign mirror, and the i64 extremes
        // each answer exactly as a freshly constructed
        // sampler for that seed, across evictions and
        // repeats, and a centre call under i64::MIN does
        // not poison the following outer answer.
        let direct = |seed: i64, quart: [i32; 3]| {
            let sampler = end_erosion_sampler(seed);
            let mut context = SamplerContext::default();
            let mut inputs = SampleInputs {
                erosion: Some((&sampler, &mut context)),
                climate5: None,
                depth: 0.0,
            };
            BedrockBiomeSource::end()
                .end_biome_diagnostic_quart(quart, &mut inputs)
                .unwrap()
        };
        let quarts = [[300, 16, 0], [-260, 16, 130], [301, 16, -40]];
        for seed in [
            42_i64,
            42 + (1_i64 << 32),
            -42,
            i64::MIN,
            i64::MAX,
            42,
            42 + (1_i64 << 32),
            i64::MIN,
        ] {
            for quart in quarts {
                let diagnostic =
                    end_biome_diagnostic_for_seed(seed, quart).unwrap();
                assert_eq!(diagnostic.erosion_samples, 1);
                assert_eq!(
                    diagnostic,
                    direct(seed, quart),
                    "seed {seed} quart {quart:?}"
                );
            }
        }
        let centre =
            end_biome_diagnostic_for_seed(i64::MIN, [0, 16, 0]).unwrap();
        assert_eq!(centre.biome, EndBiome::Center);
        assert_eq!(centre.erosion, None);
        assert_eq!(centre.erosion_samples, 0);
        assert_eq!(
            end_biome_diagnostic_for_seed(i64::MIN, quarts[0]).unwrap(),
            direct(i64::MIN, quarts[0]),
            "i64::MIN after centre call"
        );
    }

    #[test]
    fn end_json_type_spellings_decode_resolve_and_encode_as_one_end() {
        // The End definition pins above start from the
        // hand-built `BiomeSourceDefinition::End` or the
        // canonical document; the bare type spelling a
        // hand-edited config writes (`{"type":"the_end"}`,
        // which Horizon's identifier decoder normalises
        // to `minecraft:the_end` exactly as it does the
        // bare checkerboard type) was unpinned on the
        // JSON entry. Every spelling must be the one End
        // arm end to end: same decoded definition, same
        // canonical encoded document, and the same
        // resolved reports -- five sorted Java names over
        // the single Bedrock id 9, never a registered
        // source or a fixed `the_end` biome.
        let expected_names = vec![
            "minecraft:end_barrens".to_owned(),
            "minecraft:end_highlands".to_owned(),
            "minecraft:end_midlands".to_owned(),
            "minecraft:small_end_islands".to_owned(),
            "minecraft:the_end".to_owned(),
        ];
        for json in [
            r#"{"type":"the_end"}"#,
            r#"{"type":":the_end"}"#,
            r#"{"type":"minecraft:the_end"}"#,
            // Document whitespace is not a spelling: a
            // hand-edited bare document with padding is
            // the same one End, encoded canonically.
            r#" { "type" : "the_end" } "#,
        ] {
            let definition = decode_definition(json)
                .unwrap_or_else(|e| panic!("decode {json}: {e}"));
            assert_eq!(
                definition,
                BiomeSourceDefinition::End,
                "json {json}"
            );
            let encoded = encode_definition(&definition).unwrap();
            assert_eq!(
                encoded,
                r#"{"type":"minecraft:the_end"}"#,
                "json {json}"
            );
            // Canonical encode is a fixed point, and the
            // encoded document resolves as the same End:
            // bare/canonical never fork into two sources
            // across a decode -> encode -> decode cycle.
            assert_eq!(
                decode_definition(&encoded).unwrap(),
                BiomeSourceDefinition::End,
                "json {json} encoded {encoded}"
            );
            assert_eq!(
                encode_definition(
                    &decode_definition(&encoded).unwrap()
                )
                .unwrap(),
                encoded,
                "json {json} encoded {encoded}"
            );
            // Direct resolve of the decoded definition
            // agrees with the one-call JSON resolve below.
            let direct = resolve_definition(
                &definition,
                &BTreeMap::new(),
                42,
            )
            .unwrap_or_else(|e| panic!("direct resolve {json}: {e}"));
            assert_eq!(
                possible_bedrock_ids_resolved(&direct).unwrap(),
                vec![9],
                "json {json}"
            );
            assert_eq!(
                possible_java_names_resolved(&direct).unwrap(),
                expected_names,
                "json {json}"
            );
            let resolved =
                resolve_definition_json(json, &BTreeMap::new(), 42)
                    .unwrap_or_else(|e| panic!("resolve {json}: {e}"));
            assert_eq!(
                possible_bedrock_ids_resolved(&resolved).unwrap(),
                vec![9],
                "json {json}"
            );
            assert_eq!(
                possible_java_names_resolved(&resolved).unwrap(),
                expected_names,
                "json {json}"
            );
            // Reports alone could also agree for a fixed
            // `the_end` biome; sampling the resolved
            // source proves every spelling is the one
            // five-way End arm: centre answers Center
            // with no erosion sampled, and an outer quart
            // at erosion 0.3 answers Highlands, both
            // collapsing to the single Bedrock id 9.
            let climate = constant_climate([0.0; 6]);
            let erosion =
                horizon_core::density::ConstantSampler(0.3);
            let mut context = SamplerContext::default();
            let mut sampler = ResolvedBiomeSampler::new(
                &resolved, &climate, &erosion,
            );
            let centre = sampler
                .end_biome_diagnostic(&mut context, [0, 16, 0])
                .unwrap_or_else(|e| {
                    panic!("centre sample {json}: {e}")
                });
            assert_eq!(centre.biome, EndBiome::Center, "json {json}");
            assert_eq!(centre.quart, [0, 16, 0], "json {json}");
            assert_eq!(centre.erosion, None, "json {json}");
            assert_eq!(centre.erosion_samples, 0, "json {json}");
            assert_eq!(centre.bedrock_id(), 9, "json {json}");
            let outer = sampler
                .end_biome_diagnostic(&mut context, [300, 16, 0])
                .unwrap_or_else(|e| {
                    panic!("outer sample {json}: {e}")
                });
            assert_eq!(
                outer.biome,
                EndBiome::Highlands,
                "json {json}"
            );
            assert_eq!(outer.erosion, Some(0.3), "json {json}");
            assert_eq!(outer.erosion_samples, 1, "json {json}");
            assert_eq!(outer.bedrock_id(), 9, "json {json}");
            assert_eq!(
                sampler.sample(&mut context, [0, 16, 0]).unwrap(),
                9,
                "json {json}"
            );
        }
        // Spelling agreement proves no vanilla identity.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
        assert!(!VANILLA_OFFSETS_TRANSCRIBED);
    }

    #[test]
    fn end_json_unknown_type_spellings_fail_closed() {
        // Complement of the spelling pin above: only the
        // three identifier spellings of the one End type
        // (`the_end` / `:the_end` / `minecraft:the_end`,
        // all normalised by Horizon's identifier decoder)
        // decode as End. Every near-miss or unknown type
        // spelling must fail closed as a typed `Decode`
        // refusal on both JSON entries -- never silently
        // becoming End, a fixed `the_end` biome, or a
        // registered source that resolves to id 9.
        for json in [
            r#"{"type":"the_end"}"#,
            r#"{"type":":the_end"}"#,
            r#"{"type":"minecraft:the_end"}"#,
        ] {
            assert_eq!(
                decode_definition(json).unwrap(),
                BiomeSourceDefinition::End,
                "json {json}"
            );
        }
        for json in [
            // Near-miss paths in the default namespace.
            r#"{"type":"end"}"#,
            r#"{"type":"minecraft:end"}"#,
            r#"{"type":"minecraft:the-end"}"#,
            r#"{"type":"minecraft:the_end2"}"#,
            r#"{"type":"minecraft:the_end/"}"#,
            // The End path in a foreign namespace is a
            // different (unknown) source, not End.
            r#"{"type":"velors:the_end"}"#,
            // Malformed identifier spellings: case,
            // whitespace, a second colon, empty path.
            r#"{"type":"THE_END"}"#,
            r#"{"type":"minecraft:THE_END"}"#,
            r#"{"type":" minecraft:the_end"}"#,
            r#"{"type":"minecraft:the_end "}"#,
            r#"{"type":"minecraft::the_end"}"#,
            r#"{"type":"minecraft:"}"#,
            r#"{"type":""}"#,
            // Missing / non-string type.
            r#"{}"#,
            r#"{"type":9}"#,
            r#"{"type":null}"#,
            r#"{"type":true}"#,
            r#"{"type":["minecraft:the_end"]}"#,
        ] {
            assert!(
                matches!(
                    decode_definition(json),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "decode json {json}: {:?}",
                decode_definition(json)
            );
            assert!(
                matches!(
                    resolve_definition_json(
                        json,
                        &BTreeMap::new(),
                        42
                    ),
                    Err(BiomeSourceLaneError::Decode(_))
                ),
                "resolve json {json}"
            );
        }
    }

    #[test]
    fn end_json_spellings_sample_centre_and_all_outer_variants() {
        // Complement of the spelling pin above, which
        // sampled only Highlands outside the centre:
        // every accepted End JSON spelling, resolved
        // through the one-call JSON entry, must sample
        // as the same five-way End source -- Centre at
        // the centre quart with erosion never sampled
        // (whatever the erosion value), and each outer
        // variant at its erosion band outside the
        // centre, every answer collapsing to Bedrock
        // id 9 through both the diagnostic and the
        // plain sampler. A spelling resolving to a
        // fixed `the_end` biome would answer Centre
        // (or no variant) at the outer quarts too.
        for json in [
            r#"{"type":"the_end"}"#,
            r#"{"type":":the_end"}"#,
            r#"{"type":"minecraft:the_end"}"#,
            r#" { "type" : "the_end" } "#,
        ] {
            let resolved =
                resolve_definition_json(json, &BTreeMap::new(), 42)
                    .unwrap_or_else(|e| {
                        panic!("resolve {json}: {e}")
                    });
            for (erosion_value, outer_biome, outer_name) in [
                (0.3_f32, EndBiome::Highlands, "minecraft:end_highlands"),
                (0.0, EndBiome::Midlands, "minecraft:end_midlands"),
                (-0.1, EndBiome::Barrens, "minecraft:end_barrens"),
                (-0.3, EndBiome::Islands, "minecraft:small_end_islands"),
            ] {
                let climate = constant_climate([0.0; 6]);
                let erosion = horizon_core::density::ConstantSampler(
                    erosion_value,
                );
                let mut context = SamplerContext::default();
                let mut sampler = ResolvedBiomeSampler::new(
                    &resolved, &climate, &erosion,
                );
                let centre = sampler
                    .end_biome_diagnostic(&mut context, [0, 16, 0])
                    .unwrap_or_else(|e| {
                        panic!("centre {json} erosion {erosion_value}: {e}")
                    });
                assert_eq!(
                    centre.biome,
                    EndBiome::Center,
                    "json {json} erosion {erosion_value}"
                );
                assert_eq!(
                    centre.biome.java_name(),
                    "minecraft:the_end",
                    "json {json} erosion {erosion_value}"
                );
                assert_eq!(centre.quart, [0, 16, 0], "json {json}");
                assert_eq!(
                    centre.erosion, None,
                    "json {json} erosion {erosion_value}"
                );
                assert_eq!(
                    centre.erosion_samples, 0,
                    "json {json} erosion {erosion_value}"
                );
                assert_eq!(centre.bedrock_id(), 9, "json {json}");
                assert_eq!(
                    sampler.sample(&mut context, [0, 16, 0]).unwrap(),
                    9,
                    "json {json} erosion {erosion_value}"
                );
                for quart in [[300, 16, 0], [-300, 16, 300]] {
                    let outer = sampler
                        .end_biome_diagnostic(&mut context, quart)
                        .unwrap_or_else(|e| {
                            panic!(
                                "outer {json} erosion {erosion_value} quart {quart:?}: {e}"
                            )
                        });
                    assert_eq!(
                        outer.biome, outer_biome,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.biome.java_name(),
                        outer_name,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.quart, quart,
                        "json {json} erosion {erosion_value}"
                    );
                    assert_eq!(
                        outer.erosion,
                        Some(erosion_value),
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.erosion_samples, 1,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.bedrock_id(),
                        9,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        sampler.sample(&mut context, quart).unwrap(),
                        9,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                }
            }
        }
        // Sampled spelling agreement proves no vanilla
        // erosion identity.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn end_json_spellings_sample_centre_edge_and_outer_variants() {
        // Boundary complement of the centre/outer pin
        // above, which sampled the centre quart itself
        // and far-outer quarts: every accepted End JSON
        // spelling, taken through decode -> canonical
        // encode -> JSON resolve, must keep Horizon's
        // centre gate at its exact edge. Quart x = 256
        // (and -256) is chunk 64 (resp. -64), on the
        // 64-chunk circle, so it answers Center with
        // erosion never sampled whatever the erosion
        // value; one quart-cell further out (260 /
        // -260, chunk 65 / -65) answers the outer
        // variant for that erosion band. A spelling
        // resolving to a fixed `the_end` biome, or a
        // centre gate off by one chunk, fails one side
        // of the edge. Every answer collapses to
        // Bedrock id 9.
        for json in [
            r#"{"type":"the_end"}"#,
            r#"{"type":":the_end"}"#,
            r#"{"type":"minecraft:the_end"}"#,
            r#" { "type" : "the_end" } "#,
        ] {
            let definition = decode_definition(json)
                .unwrap_or_else(|e| panic!("decode {json}: {e}"));
            assert_eq!(
                definition,
                BiomeSourceDefinition::End,
                "json {json}"
            );
            let encoded = encode_definition(&definition).unwrap();
            assert_eq!(
                encoded,
                r#"{"type":"minecraft:the_end"}"#,
                "json {json}"
            );
            let resolved = resolve_definition_json(
                &encoded,
                &BTreeMap::new(),
                42,
            )
            .unwrap_or_else(|e| {
                panic!("resolve encoded {json}: {e}")
            });
            for (erosion_value, outer_biome, outer_name) in [
                (0.3_f32, EndBiome::Highlands, "minecraft:end_highlands"),
                (0.0, EndBiome::Midlands, "minecraft:end_midlands"),
                (-0.1, EndBiome::Barrens, "minecraft:end_barrens"),
                (-0.3, EndBiome::Islands, "minecraft:small_end_islands"),
            ] {
                let climate = constant_climate([0.0; 6]);
                let erosion = horizon_core::density::ConstantSampler(
                    erosion_value,
                );
                let mut context = SamplerContext::default();
                let mut sampler = ResolvedBiomeSampler::new(
                    &resolved, &climate, &erosion,
                );
                for quart in [[256, 16, 0], [-256, 16, 0]] {
                    let centre = sampler
                        .end_biome_diagnostic(&mut context, quart)
                        .unwrap_or_else(|e| {
                            panic!(
                                "centre edge {json} erosion {erosion_value} quart {quart:?}: {e}"
                            )
                        });
                    assert_eq!(
                        centre.biome,
                        EndBiome::Center,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        centre.biome.java_name(),
                        "minecraft:the_end",
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        centre.quart, quart,
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        centre.erosion, None,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        centre.erosion_samples, 0,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        centre.bedrock_id(),
                        9,
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        sampler.sample(&mut context, quart).unwrap(),
                        9,
                        "json {json} quart {quart:?}"
                    );
                }
                for quart in [[260, 16, 0], [-260, 16, 0]] {
                    let outer = sampler
                        .end_biome_diagnostic(&mut context, quart)
                        .unwrap_or_else(|e| {
                            panic!(
                                "just outside centre {json} erosion {erosion_value} quart {quart:?}: {e}"
                            )
                        });
                    assert_eq!(
                        outer.biome, outer_biome,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.biome.java_name(),
                        outer_name,
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.quart, quart,
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.erosion,
                        Some(erosion_value),
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.erosion_samples, 1,
                        "json {json} erosion {erosion_value} quart {quart:?}"
                    );
                    assert_eq!(
                        outer.bedrock_id(),
                        9,
                        "json {json} quart {quart:?}"
                    );
                    assert_eq!(
                        sampler.sample(&mut context, quart).unwrap(),
                        9,
                        "json {json} quart {quart:?}"
                    );
                }
            }
        }
        // Centre-edge spelling agreement proves no
        // vanilla erosion identity.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }

    #[test]
    fn end_all_variants_collapse_to_single_bedrock_id_9() {
        // Exhaustive collapse pin: the five distinct
        // Java End variants (distinct names, round-
        // tripping through `from_java_name`) map to
        // exactly one Bedrock id, 9 -- no invented
        // highlands/midlands/islands/barrens ids --
        // at both the variant and diagnostic level,
        // while the diagnostic preserves which
        // variant Horizon picked.
        assert_eq!(BIOME_THE_END, 9);
        assert_eq!(EndBiome::ALL.len(), 5);
        let names: BTreeSet<&str> = EndBiome::ALL
            .iter()
            .map(|variant| variant.java_name())
            .collect();
        assert_eq!(names.len(), 5);
        let ids: BTreeSet<i32> = EndBiome::ALL
            .iter()
            .map(|variant| variant.bedrock_id())
            .collect();
        assert_eq!(ids, BTreeSet::from([9]));
        for variant in EndBiome::ALL {
            assert_eq!(
                EndBiome::from_java_name(variant.java_name()),
                Some(variant)
            );
            let diagnostic = EndBiomeDiagnostic {
                biome: variant,
                quart: [300, 16, 0],
                erosion: Some(0.0),
                erosion_position: Some([300, 16, 0]),
                erosion_samples: 1,
            };
            assert_eq!(diagnostic.biome, variant);
            assert_eq!(diagnostic.bedrock_id(), 9, "{variant:?}");
            assert_eq!(
                diagnostic.bedrock_id(),
                variant.bedrock_id(),
                "{variant:?}"
            );
        }
        // Collapse to id 9 proves no vanilla erosion
        // identity.
        assert!(!VANILLA_END_EROSION_IDENTITY_PROVEN);
    }
}
