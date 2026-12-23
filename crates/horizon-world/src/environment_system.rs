//! `EnvironmentAttributeSystem`: each attribute's value is its default run through a stack of
//! layers, in the order they were added: the dimension's attributes (constant), the biome's
//! (positional, mixed across nearby biomes for the visual attributes), timelines and the weather
//! (time-based). Also `WeatherAttributes`, `SpatialAttributeInterpolator` and `GaussianSampler`.
//!
//! Live production chain (grep `crates/` + `src/`, this file excluded):
//! `level::vanilla_environment` caches [`System::vanilla`] and production
//! callers sample only `eyeblossom_open` (level default), `creaking_active`
//! (`level::creaking::bedrock_creaking_active`) and
//! `turtle_egg_hatch_chance` (`level::timeline`) from it; `Builder` /
//! `Conditions` / `System::value` are otherwise reached only by
//! `level::growth_tests`. Vendored-only, no production caller today:
//! [`BiomeBlend`] blending, [`gaussian_sample`], the biome post-process
//! layer, dimension/timeline-layer queries, and the `bees_stay_in_hive` /
//! `increased_fire_burnout` samplers — the live duplicates remain outside
//! this file (`src/mob_passive.rs` bees night/rain window,
//! `LevelAccess::increased_fire_burnout` default `false`), and the weather
//! colour entries have no `src/` consumer. [`day_timeline`] carries only
//! the boolean/chance gameplay tracks named there; the day timeline's
//! visual and `sky_light_level` curves are not carried (no consumer in
//! this tree). Internal-only surfaces are `pub(crate)`; the zero-caller
//! vendored surfaces above stay `pub` so they do not become dead code
//! before an integrator wires them.
use crate::environment_attributes::{Attribute, AttributeMap, Entry, Lerp, Value};
use crate::environment_timeline::{Timeline, TrackSampler};
use std::collections::HashMap;

/// `SpatialAttributeInterpolator`: biome attribute maps with their summed weights, in the order
/// they were first seen. The same map (by identity) only adds to its weight.
#[derive(Default)]
pub struct BiomeBlend<'a> {
    weights: Vec<(&'a AttributeMap, f64)>,
}

impl<'a> BiomeBlend<'a> {
    pub fn clear(&mut self) {
        self.weights.clear();
    }

    /// `SpatialAttributeInterpolator.accumulate`.
    pub fn accumulate(&mut self, weight: f64, attributes: &'a AttributeMap) {
        match self
            .weights
            .iter_mut()
            .find(|(m, _)| std::ptr::eq(*m, attributes))
        {
            Some((_, w)) => *w += weight,
            None => self.weights.push((attributes, weight)),
        }
    }

    /// `SpatialAttributeInterpolator.applyAttributeLayer`: each map applied to `base`, folded by
    /// the type's spatial lerp at `weight / weight so far`. Zero-weight
    /// maps contribute nothing and are skipped: [`gaussian_sample`] emits
    /// weight 0 for its last slice at an exact block centre, and folding
    /// two such maps in first computed `0 / 0`, NaN-poisoning the blend
    /// (a lone zero-weight map likewise overrode `base` outright).
    /// Weights are scaled by the largest usable one before folding:
    /// two finite weights near `f64::MAX` summed to infinity, so the
    /// second folded at `weight / inf = 0` and contributed nothing
    /// however large its share. Scaling leaves every ratio unchanged.
    pub fn apply(&self, attribute: &Attribute, base: &Value) -> Value {
        let scale = self
            .weights
            .iter()
            .map(|(_, weight)| *weight)
            .filter(|weight| weight.is_finite() && *weight > 0.0)
            .fold(0.0, f64::max);
        if scale == 0.0 {
            return base.clone();
        }
        let mut result: Option<Value> = None;
        let mut accumulated = 0.0;
        for (map, weight) in &self.weights {
            if !(weight.is_finite() && *weight > 0.0) {
                continue;
            }
            let weight = weight / scale;
            let value = map.apply(attribute, base);
            accumulated += weight;
            result = Some(match result {
                None => value,
                Some(previous) => attribute.lerp(
                    Lerp::Spatial,
                    (weight / accumulated) as f32,
                    &previous,
                    &value,
                ),
            });
        }
        result.unwrap_or_else(|| base.clone())
    }
}

/// `GaussianSampler.sample`: a 6x6x6 kernel around `position - 0.5`, z then x then y.
/// Zero-weight slices are skipped before sampling: at an exact block
/// centre (the common case) the kernel's last slice on every axis
/// weighs 0, so 91 of the 216 biome lookups contributed nothing —
/// [`BiomeBlend::apply`] already ignores zero weights, so the blend
/// is unchanged, only the wasted sampling is gone. A position whose
/// kernel coordinates are not representable as `i32` (non-finite, or
/// so large the `integral - 2 ..= integral + 3` slices overflow)
/// samples nothing: the cast used to saturate, the slice arithmetic
/// then panicked in debug builds and wrapped in release, and the
/// weights came out infinite or NaN — no biome exists out there to
/// blend, so the caller's base value stands, as for zero weights.
pub fn gaussian_sample<V>(
    position: [f64; 3],
    mut sampler: impl FnMut(i32, i32, i32) -> V,
    mut accumulate: impl FnMut(f64, V),
) {
    const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
    let p = position.map(|c| c - 0.5);
    // Keep every slice coordinate `integral - 2 ..= integral + 3`
    // inside `i32`: `floor(p)` must lie in `[i32::MIN + 2, i32::MAX - 3]`.
    if p.iter().any(|c| {
        !c.is_finite() || *c < f64::from(i32::MIN + 2) || *c >= f64::from(i32::MAX - 2)
    }) {
        return;
    }
    let integral = p.map(|c| c.floor() as i32);
    let relative: [f64; 3] = std::array::from_fn(|i| p[i] - f64::from(integral[i]));
    // `Mth.lerp(double)`: `p0 + alpha * (p1 - p0)`, per axis up front.
    let weights: [[f64; 6]; 3] = std::array::from_fn(|axis| {
        std::array::from_fn(|i| KERNEL[i + 1] + relative[axis] * (KERNEL[i] - KERNEL[i + 1]))
    });
    for z in 0..6 {
        let (wz, sz) = (weights[2][z], integral[2] - 2 + z as i32);
        if wz == 0.0 {
            continue;
        }
        for x in 0..6 {
            let (wx, sx) = (weights[0][x], integral[0] - 2 + x as i32);
            if wx == 0.0 {
                continue;
            }
            for y in 0..6 {
                let (wy, sy) = (weights[1][y], integral[1] - 2 + y as i32);
                if wy == 0.0 {
                    continue;
                }
                accumulate(wx * wy * wz, sampler(sx, sy, sz));
            }
        }
    }
}

/// What a query knows about where and when it is.
pub struct Conditions<'a, 'b> {
    /// `Level.getRainLevel(1)` and `getThunderLevel(1)`.
    pub rain: f32,
    pub thunder: f32,
    /// The biomes around the position, for spatially interpolated attributes.
    pub blend: Option<&'b BiomeBlend<'a>>,
    /// The biome's attributes at the position: the noise biome, or the block's biome for
    /// attributes with full-resolution biomes.
    pub biome: &'b dyn Fn(bool) -> Option<&'a AttributeMap>,
    /// `ClockManager.getInstance(clock).totalTicks()` for a `WorldClock` id.
    pub clock: &'b dyn Fn(&str) -> i64,
    /// A second biome group that applies after the weather (resource packs' biome
    /// `post_process` layers): its mix and the map at the position, as for the biome layer.
    pub post_blend: Option<&'b BiomeBlend<'a>>,
    pub post_biome: Option<&'b dyn Fn(bool) -> Option<&'a AttributeMap>>,
}

enum Layer {
    Constant(Entry),
    Biome,
    /// A biome group after the weather, read from `Conditions::post_blend` / `post_biome`.
    BiomePost,
    Track {
        sampler: TrackSampler,
        clock: String,
    },
    Weather {
        rain: Option<Entry>,
        thunder: Option<Entry>,
    },
}

/// `EnvironmentAttributeSystem.Builder`.
#[derive(Default)]
pub struct Builder {
    layers: HashMap<&'static str, (&'static Attribute, Vec<Layer>)>,
    /// Whether [`Builder::builtin_layers`] already added the day timeline:
    /// the biome and weather layers dedupe themselves, the timeline did
    /// not, so a second `builtin_layers(true)` stacked it twice.
    day_timeline_added: bool,
}

impl Builder {
    fn push(&mut self, attribute: &'static Attribute, layer: Layer) {
        self.layers
            .entry(attribute.id)
            .or_insert((attribute, Vec::new()))
            .1
            .push(layer);
    }

    /// `addConstantLayer(EnvironmentAttributeMap)`: the dimension type's attributes.
    pub fn constant_layer(&mut self, map: &AttributeMap) -> &mut Self {
        for attribute in map.attributes() {
            if let Some(entry) = map.get(attribute) {
                self.push(attribute, Layer::Constant(entry.clone()));
            }
        }
        self
    }

    /// `addBiomeLayer`: a positional layer for every attribute some biome has.
    /// An attribute that already has its biome layer (from
    /// [`Builder::biome_layer_for`] or an earlier call) keeps that one layer:
    /// a second would apply the biome's entry twice, which for a modifier
    /// entry (`add`, `append`, a boolean op) changes the value.
    pub fn biome_layer<'m>(
        &mut self,
        biomes: impl IntoIterator<Item = &'m AttributeMap>,
    ) -> &mut Self {
        let mut seen: Vec<&'static str> = Vec::new();
        for map in biomes {
            for attribute in map.attributes() {
                if !seen.contains(&attribute.id) {
                    seen.push(attribute.id);
                    self.biome_layer_for(attribute);
                }
            }
        }
        self
    }

    /// A biome layer for one attribute, whether or not a loaded biome sets it: a world's
    /// biome can set an attribute no loaded biome does (a data pack's `visual/moon_phase`),
    /// and a positional read of that biome's map needs the layer to apply it through.
    pub(crate) fn biome_layer_for(&mut self, attribute: &'static Attribute) -> &mut Self {
        let has_biome_layer = self
            .layers
            .get(attribute.id)
            .is_some_and(|(_, layers)| layers.iter().any(|l| matches!(l, Layer::Biome)));
        if !has_biome_layer {
            self.push(attribute, Layer::Biome);
        }
        self
    }

    /// `EnvironmentAttributeSystem.Builder.addTimelineLayer`: a time-based layer per track
    /// (`Timeline.createTrackSampler`), reading the timeline's clock.
    pub(crate) fn timeline_layer(&mut self, timeline: &Timeline) -> &mut Self {
        for track in &timeline.tracks {
            let sampler = track.sampler(timeline.period);
            self.push(
                track.attribute,
                Layer::Track {
                    sampler,
                    clock: timeline.clock.clone(),
                },
            );
        }
        self
    }

    /// `WeatherAttributes.addBuiltinLayers`: a weather layer for every attribute rain or
    /// thunder changes.
    pub(crate) fn weather_layers(&mut self) -> &mut Self {
        let (rain, thunder) = weather_maps();
        self.weather_layers_with(&rain, &thunder)
    }

    /// The weather layers over other rain and thunder maps (vanilla's, as a resource pack
    /// changed them).
    pub(crate) fn weather_layers_with(
        &mut self,
        rain: &AttributeMap,
        thunder: &AttributeMap,
    ) -> &mut Self {
        let attributes: Vec<_> = rain.attributes().chain(thunder.attributes()).collect();
        let mut seen: Vec<&'static str> = Vec::new();
        for attribute in attributes {
            if !seen.contains(&attribute.id) {
                seen.push(attribute.id);
                self.weather_layer(
                    attribute,
                    rain.get(attribute).cloned(),
                    thunder.get(attribute).cloned(),
                );
            }
        }
        self
    }

    /// A positional layer, after those added before it, for every attribute some biome's
    /// post-process map sets (a resource pack's biome `post_process` group, not vanilla).
    pub fn biome_post_layer<'m>(
        &mut self,
        biomes: impl IntoIterator<Item = &'m AttributeMap>,
    ) -> &mut Self {
        let mut seen: Vec<&'static str> = Vec::new();
        for map in biomes {
            for attribute in map.attributes() {
                if !seen.contains(&attribute.id) {
                    seen.push(attribute.id);
                    // As for the biome layer: one post layer per attribute,
                    // or the post-process entry would apply twice.
                    let has_post_layer = self.layers.get(attribute.id).is_some_and(|(_, layers)| {
                        layers.iter().any(|l| matches!(l, Layer::BiomePost))
                    });
                    if !has_post_layer {
                        self.push(attribute, Layer::BiomePost);
                    }
                }
            }
        }
        self
    }

    /// `WeatherAttributes.addLayer`: the attribute's rain and thunder entries, applied by
    /// [`weather`] when the layer runs. One weather layer per attribute,
    /// as for the biome layers: `builtin_layers` already adds them, and a
    /// second `weather_layers` call would blend every weather entry
    /// (sky-light alpha, colour tints) in twice.
    fn weather_layer(
        &mut self,
        attribute: &'static Attribute,
        rain: Option<Entry>,
        thunder: Option<Entry>,
    ) {
        let has_weather_layer = self.layers.get(attribute.id).is_some_and(|(_, layers)| {
            layers.iter().any(|l| matches!(l, Layer::Weather { .. }))
        });
        if !has_weather_layer {
            self.push(attribute, Layer::Weather { rain, thunder });
        }
    }

    /// `bakeLayerSampler`: leading constant layers fold into the base value.
    pub(crate) fn build(self) -> System {
        let samplers = self
            .layers
            .into_iter()
            .filter_map(|(id, (attribute, layers))| {
                let mut base = attribute.default_value()?;
                let mut layers = layers.into_iter().peekable();
                // A pack's dynamic entry changes with the frame: it stays a layer.
                while let Some(Layer::Constant(entry)) = layers.peek()
                    && !matches!(entry, Entry::Dynamic(_))
                {
                    base = entry.apply(&base);
                    layers.next();
                }
                let layers: Vec<Layer> = layers.collect();
                let positional = layers
                    .iter()
                    .any(|l| matches!(l, Layer::Biome | Layer::BiomePost));
                Some((
                    id,
                    Sampler {
                        attribute,
                        base,
                        layers,
                        positional,
                    },
                ))
            })
            .collect();
        System { samplers }
    }
}

struct Sampler {
    attribute: &'static Attribute,
    base: Value,
    layers: Vec<Layer>,
    positional: bool,
}

impl Sampler {
    /// `ValueSampler.computeValuePositional` / `computeValueNotPositional`, then
    /// `sanitizeValue`.
    fn compute(&self, conditions: &Conditions, positional: bool) -> Value {
        let attribute = self.attribute;
        let mut result = self.base.clone();
        for layer in &self.layers {
            result = match layer {
                Layer::Constant(entry) => entry.apply(&result),
                Layer::Track { sampler, clock } => {
                    sampler.apply(&result, (conditions.clock)(clock))
                }
                Layer::Biome if !positional => result,
                // `addBiomeLayerForAttribute`'s positional layer.
                Layer::Biome => match conditions.blend {
                    Some(blend) if attribute.spatially_interpolated() => {
                        blend.apply(attribute, &result)
                    }
                    _ => match (conditions.biome)(attribute.full_resolution_biomes()) {
                        Some(map) => map.apply(attribute, &result),
                        None => result,
                    },
                },
                Layer::Weather { rain, thunder } => {
                    weather(attribute, result, rain, thunder, conditions)
                }
                Layer::BiomePost if !positional => result,
                Layer::BiomePost => match conditions.post_blend {
                    Some(blend) if attribute.spatially_interpolated() => {
                        blend.apply(attribute, &result)
                    }
                    _ => match conditions
                        .post_biome
                        .and_then(|f| f(attribute.full_resolution_biomes()))
                    {
                        Some(map) => map.apply(attribute, &result),
                        None => result,
                    },
                },
            };
        }
        attribute.sanitize(result)
    }
}

/// The time-based layer `WeatherAttributes.addLayer` adds: rain counts only the part thunder
/// doesn't cover, and each blends in by the type's state-change lerp. The levels are
/// `Level.getRainLevel(1)` / `getThunderLevel(1)`, which vanilla keeps in `[0, 1]`; clamp
/// here, the single owner, so an out-of-range caller level cannot extrapolate the
/// state-change lerp past the weather entry (rain 2.0 blended sky light twice as far as
/// full rain, and a negative thunder level inflated the rain-only level above the rain).
fn weather(
    attribute: &Attribute,
    mut result: Value,
    rain: &Option<Entry>,
    thunder: &Option<Entry>,
    conditions: &Conditions,
) -> Value {
    // `f32::clamp` passes NaN through, so a NaN thunder level made the
    // rain-only level NaN too and the `> 0.0` filters below skipped both
    // entries: known rain was cancelled by an unknown thunder level,
    // while a NaN rain level still let thunder apply. A NaN level is no
    // weather on that channel, so it reads as 0 before the subtraction;
    // both levels NaN still leaves the value untouched.
    let level = |v: f32| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let thunder_level = level(conditions.thunder);
    let rain_level = level(conditions.rain) - thunder_level;
    if let Some(entry) = rain.as_ref().filter(|_| rain_level > 0.0) {
        let rained = entry.apply(&result);
        result = attribute.lerp(Lerp::StateChange, rain_level, &result, &rained);
    }
    if let Some(entry) = thunder.as_ref().filter(|_| thunder_level > 0.0) {
        let stormed = entry.apply(&result);
        result = attribute.lerp(Lerp::StateChange, thunder_level, &result, &stormed);
    }
    result
}

/// `EnvironmentAttributeSystem`.
pub struct System {
    samplers: HashMap<&'static str, Sampler>,
}

impl System {
    /// `getValue(attribute, pos, biomeInterpolator)`: the default when no layer has the
    /// attribute (or its type isn't ported).
    pub(crate) fn value(&self, attribute: &Attribute, conditions: &Conditions) -> Option<Value> {
        match self.samplers.get(attribute.id) {
            Some(sampler) => Some(sampler.compute(conditions, sampler.positional)),
            None => attribute.default_value(),
        }
    }

    /// Whether a timeline layer evaluates this attribute: `addDynamicLayers`' timeline
    /// tracks are the only layers whose value changes with a clock.
    pub fn has_timeline_layer(&self, attribute: &Attribute) -> bool {
        self.samplers
            .get(attribute.id)
            .is_some_and(|s| s.layers.iter().any(|l| matches!(l, Layer::Track { .. })))
    }

    /// `getDimensionValue`: positional layers are skipped.
    pub fn dimension_value(&self, attribute: &Attribute, conditions: &Conditions) -> Option<Value> {
        match self.samplers.get(attribute.id) {
            Some(sampler) => Some(sampler.compute(conditions, false)),
            None => attribute.default_value(),
        }
    }
}

/// The built-in `minecraft:day` timeline's boolean/chance gameplay
/// tracks (`Timelines.DAY`; its visual and `sky_light_level` curves are
/// not carried — see the module header): eyeblossoms and creaking hearts
/// wake 12600..23400, turtle eggs hatch surely 21062..21904, and at dusk
/// (12542) bees stay in the hive and monsters stop burning until dawn
/// (23460). The last two are `or` tracks, so a dimension/biome `true`
/// survives the day instead of being overridden back to `false`. Step
/// (`constant`) easing: these are switches, not ramps. Single owner of
/// these windows — production callers sample [`System`] instead of
/// hard-coding the ranges.
pub(crate) fn day_timeline() -> Timeline {
    Timeline::parse(&serde_json::json!({
        "clock": "minecraft:overworld",
        "period_ticks": 24000,
        "tracks": {
            "minecraft:gameplay/eyeblossom_open": {"ease": "constant", "keyframes": [
                {"ticks": 12600, "value": true}, {"ticks": 23401, "value": false}]},
            "minecraft:gameplay/creaking_active": {"ease": "constant", "keyframes": [
                {"ticks": 12600, "value": true}, {"ticks": 23401, "value": false}]},
            "minecraft:gameplay/turtle_egg_hatch_chance": {"ease": "constant", "keyframes": [
                {"ticks": 21062, "value": 1.0}, {"ticks": 21905, "value": 0.002}]},
            "minecraft:gameplay/bees_stay_in_hive": {"ease": "constant", "modifier": "or",
                "keyframes": [
                    {"ticks": 12542, "value": true}, {"ticks": 23460, "value": false}]},
            "minecraft:gameplay/monsters_burn": {"ease": "constant", "modifier": "or",
                "keyframes": [
                    {"ticks": 12542, "value": false}, {"ticks": 23460, "value": true}]}
        }
    }))
    .expect("built-in day timeline parses")
}

impl Builder {
    /// `EnvironmentAttributeSystem.addDynamicLayers` for a Bedrock level:
    /// the biome layer, the built-in day timeline where the dimension
    /// carries it, then weather. Horizon adds the biome layer for every
    /// attribute some loaded biome sets; this builder has no biome registry
    /// to ask, and a world's biome can set an attribute no loaded biome
    /// does, so every registered attribute gets its layer — without one, a
    /// biome entry for e.g. `gameplay/bees_stay_in_hive` or
    /// `visual/sky_color` was silently dropped from a positional read.
    /// Call after [`Builder::constant_layer`] (dimension attributes).
    pub(crate) fn builtin_layers(&mut self, has_day_timeline: bool) -> &mut Self {
        for attribute in &crate::environment_attributes::ATTRIBUTES {
            self.biome_layer_for(attribute);
        }
        if has_day_timeline && !self.day_timeline_added {
            self.timeline_layer(&day_timeline());
            self.day_timeline_added = true;
        }
        self.weather_layers()
    }
}

impl System {
    /// A level's system with only the built-in layers (no dimension
    /// constant layer): the production default replacing hard-coded
    /// day-window / weather duplicates in block behaviour.
    pub(crate) fn vanilla(has_day_timeline: bool) -> Self {
        let mut builder = Builder::default();
        builder.builtin_layers(has_day_timeline);
        builder.build()
    }

    fn at<'a>(
        &self,
        id: &str,
        day_time: i64,
        rain: f32,
        thunder: f32,
        biome: Option<&'a AttributeMap>,
    ) -> Option<Value> {
        let conditions = Conditions {
            rain,
            thunder,
            blend: None,
            biome: &|_| biome,
            clock: &|_| day_time,
            post_blend: None,
            post_biome: None,
        };
        // The sampler carries its attribute, so a hit needs no registry
        // lookup on top of the sampler lookup: `value` used the looked-up
        // attribute only for its id and, on a miss, its default. These
        // per-tick samplers (eyeblossom, creaking, turtle eggs) therefore
        // resolve the registry only when no layer built a sampler, which
        // is exactly the default-value case.
        match self.samplers.get(id) {
            Some(sampler) => Some(sampler.compute(&conditions, sampler.positional)),
            None => crate::environment_attributes::attribute(id)?.default_value(),
        }
    }

    /// `EYEBLOSSOM_OPEN` at `day_time`: `None` is `TriState.DEFAULT`
    /// (no day timeline), leaving the flower as it is.
    pub(crate) fn eyeblossom_open(&self, day_time: i64) -> Option<bool> {
        match self.at("gameplay/eyeblossom_open", day_time, 0.0, 0.0, None) {
            Some(Value::TriState(state)) => state.as_bool(),
            _ => None,
        }
    }

    /// `CREAKING_ACTIVE` at `day_time`.
    pub(crate) fn creaking_active(&self, day_time: i64) -> bool {
        matches!(
            self.at("gameplay/creaking_active", day_time, 0.0, 0.0, None),
            Some(Value::Bool(true))
        )
    }

    /// `TURTLE_EGG_HATCH_CHANCE` at `day_time` (0.002, 1.0 near dawn).
    pub(crate) fn turtle_egg_hatch_chance(&self, day_time: i64) -> f32 {
        match self.at("gameplay/turtle_egg_hatch_chance", day_time, 0.0, 0.0, None) {
            Some(Value::Float(v)) => v,
            _ => 0.002,
        }
    }

    /// `INCREASED_FIRE_BURNOUT` from the biome at the fire's position.
    pub fn increased_fire_burnout(&self, biome: Option<&AttributeMap>) -> bool {
        matches!(
            self.at("gameplay/increased_fire_burnout", 0, 0.0, 0.0, biome),
            Some(Value::Bool(true))
        )
    }

    /// `BEES_STAY_IN_HIVE` at `day_time` under the level's rain/thunder
    /// levels: night (the day timeline's 12542..23460 window) keeps bees
    /// in as surely as rain does.
    pub fn bees_stay_in_hive(&self, day_time: i64, rain: f32, thunder: f32) -> bool {
        matches!(
            self.at("gameplay/bees_stay_in_hive", day_time, rain, thunder, None),
            Some(Value::Bool(true))
        )
    }
}

/// `WeatherAttributes.RAIN` and `THUNDER`.
///
/// Colour channels are the exact bytes `ARGB.as8BitChannel` then
/// `from8BitChannel` produce for Horizon's float literals, written as
/// byte constants: the single-owner conversion
/// (`horizon_core::color::as_8bit_channel`) is test-support-gated, and
/// the former `#[cfg(test)]`-only call made production weather colours
/// differ from the tested ones (unquantised pass-through). The literals
/// are fixed, so their bytes are too — 0.48→122, 0.5→127, 0.6→153,
/// 0.25→63, 0.3→76, 0.3125→79, 0.52734375→134 — pinned by test below;
/// no local copy of the conversion algorithm remains.
pub(crate) fn weather_maps() -> (AttributeMap, AttributeMap) {
    use crate::environment_attributes::attribute;
    // `Timelines.NIGHT_SKY_LIGHT_COLOR`: `colorFromFloat(1, 0.48, 0.48, 1)`.
    let night = [122.0 / 255.0, 122.0 / 255.0, 1.0];
    let map = |gray: (f32, f32), fog: u8, blue: u8, cloud: (f32, f32), alpha: f32, alpha_byte: u8| {
        let tint = [fog, fog, blue].map(|b| f32::from(b) / 255.0);
        let entries = [
            (
                "visual/sky_color",
                Entry::BlendToGray {
                    brightness: gray.0,
                    factor: gray.1,
                },
            ),
            ("visual/fog_color", Entry::Multiply(Value::Rgb(tint))),
            (
                "visual/cloud_color",
                Entry::BlendToGray {
                    brightness: cloud.0,
                    factor: cloud.1,
                },
            ),
            (
                "gameplay/sky_light_level",
                Entry::AlphaBlendFloat { value: 4.0, alpha },
            ),
            (
                "visual/sky_light_color",
                Entry::AlphaBlendColor([
                    night[0],
                    night[1],
                    night[2],
                    f32::from(alpha_byte) / 255.0,
                ]),
            ),
            (
                "visual/sky_light_factor",
                Entry::AlphaBlendFloat { value: 0.24, alpha },
            ),
            ("visual/star_brightness", Entry::Override(Value::Float(0.0))),
            (
                "visual/sunrise_sunset_color",
                Entry::Multiply(Value::Argb([tint[0], tint[1], tint[2], 1.0])),
            ),
            (
                "gameplay/bees_stay_in_hive",
                Entry::Override(Value::Bool(true)),
            ),
        ];
        AttributeMap::from_entries(
            entries
                .into_iter()
                .filter_map(|(id, e)| Some((attribute(id)?, e))),
        )
    };
    (
        map((0.6, 0.75), 127, 153, (0.24, 0.5), 0.3125, 79),
        map((0.24, 0.94), 63, 76, (0.095, 0.94), 0.527_343_75, 134),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment_attributes::attribute;

    /// `EnvironmentAttributeSystem.addDynamicLayers`: a dimension timeline's track for
    /// `audio/ambient_sounds` evaluates after the dimension and biome layers, stepping
    /// between keyframes (`AttributeType.ofNotInterpolated`), so a pack timeline
    /// keyframing it replaces the loop sound from its first keyframe on.
    #[test]
    fn a_timeline_track_replaces_the_ambient_sounds_from_its_keyframes() {
        let ambient = attribute("minecraft:audio/ambient_sounds").unwrap();
        let dimension = AttributeMap::parse(
            &serde_json::json!({"minecraft:audio/ambient_sounds": {"loop": "minecraft:nether"}}),
        )
        .unwrap();
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 200,
            "tracks": {"minecraft:audio/ambient_sounds": {"keyframes": [
                {"ticks": 0, "value": {"loop": "minecraft:base"}},
                {"ticks": 100, "value": {"loop": "minecraft:later"}}
            ]}}
        }))
        .unwrap();
        let build = |timed: bool| {
            let mut builder = Builder::default();
            builder.constant_layer(&dimension);
            if timed {
                builder.timeline_layer(&timeline);
            }
            builder.build()
        };
        let loop_at = |system: &System, ticks: i64| {
            let conditions = Conditions {
                rain: 0.0,
                thunder: 0.0,
                blend: None,
                biome: &|_| None,
                clock: &|_| ticks,
                post_blend: None,
                post_biome: None,
            };
            match system.value(ambient, &conditions) {
                Some(Value::Other(json)) => json["loop"].as_str().map(str::to_owned),
                other => panic!("ambient value: {other:?}"),
            }
        };
        let plain = build(false);
        assert!(!plain.has_timeline_layer(ambient));
        assert_eq!(loop_at(&plain, 0).as_deref(), Some("minecraft:nether"));
        let timed = build(true);
        assert!(timed.has_timeline_layer(ambient));
        assert_eq!(loop_at(&timed, 0).as_deref(), Some("minecraft:base"));
        assert_eq!(loop_at(&timed, 99).as_deref(), Some("minecraft:base"));
        assert_eq!(loop_at(&timed, 100).as_deref(), Some("minecraft:later"));
    }

    #[test]
    fn vanilla_system_owns_the_day_windows_and_weather() {
        let day = System::vanilla(true);
        assert_eq!(day.eyeblossom_open(12599), Some(false));
        assert_eq!(day.eyeblossom_open(12600), Some(true));
        assert_eq!(day.eyeblossom_open(23400), Some(true));
        assert_eq!(day.eyeblossom_open(23401), Some(false));
        assert_eq!(day.eyeblossom_open(12600 + 24000), Some(true));
        assert!(day.creaking_active(13000) && !day.creaking_active(6000));
        assert_eq!(day.turtle_egg_hatch_chance(21061), 0.002);
        assert_eq!(day.turtle_egg_hatch_chance(21062), 1.0);
        assert_eq!(day.turtle_egg_hatch_chance(21904), 1.0);
        assert_eq!(day.turtle_egg_hatch_chance(21905), 0.002);
        // Bees stay in at night (12542..23460) as well as in rain; the
        // weather-only sampler this replaced read clear nights as false.
        assert!(!day.bees_stay_in_hive(6000, 0.0, 0.0));
        assert!(!day.bees_stay_in_hive(12541, 0.0, 0.0));
        assert!(day.bees_stay_in_hive(12542, 0.0, 0.0));
        assert!(day.bees_stay_in_hive(23459, 0.0, 0.0));
        assert!(!day.bees_stay_in_hive(23460, 0.0, 0.0));
        assert!(day.bees_stay_in_hive(6000, 1.0, 0.0));
        // Monsters burn over the complementary window.
        let monsters_burn = attribute("gameplay/monsters_burn").unwrap();
        let burn_at = |ticks: i64| {
            let conditions = Conditions {
                rain: 0.0,
                thunder: 0.0,
                blend: None,
                biome: &|_| None,
                clock: &|_| ticks,
                post_blend: None,
                post_biome: None,
            };
            day.value(monsters_burn, &conditions)
        };
        assert_eq!(burn_at(6000), Some(Value::Bool(true)));
        assert_eq!(burn_at(12541), Some(Value::Bool(true)));
        assert_eq!(burn_at(12542), Some(Value::Bool(false)));
        assert_eq!(burn_at(23459), Some(Value::Bool(false)));
        assert_eq!(burn_at(23460), Some(Value::Bool(true)));
        // The dusk tracks are `or`, not override: a dimension that pins
        // monsters burning keeps them burning through the night.
        let pinned = AttributeMap::parse(
            &serde_json::json!({"minecraft:gameplay/monsters_burn": true}),
        )
        .unwrap();
        let mut builder = Builder::default();
        builder.constant_layer(&pinned);
        builder.builtin_layers(true);
        let pinned = builder.build();
        let conditions = Conditions {
            rain: 0.0,
            thunder: 0.0,
            blend: None,
            biome: &|_| None,
            clock: &|_| 18000,
            post_blend: None,
            post_biome: None,
        };
        assert_eq!(
            pinned.value(monsters_burn, &conditions),
            Some(Value::Bool(true))
        );
        let no_day = System::vanilla(false);
        assert_eq!(no_day.eyeblossom_open(13000), None);
        assert!(!no_day.creaking_active(13000));
        assert_eq!(no_day.turtle_egg_hatch_chance(21500), 0.002);
        assert!(!no_day.bees_stay_in_hive(18000, 0.0, 0.0));
        assert!(no_day.bees_stay_in_hive(18000, 1.0, 0.0));
        let swamp = AttributeMap::parse(
            &serde_json::json!({"minecraft:gameplay/increased_fire_burnout": true}),
        )
        .unwrap();
        assert!(day.increased_fire_burnout(Some(&swamp)));
        assert!(!day.increased_fire_burnout(None));
    }

    /// `addDynamicLayers`' biome layer covers every attribute a biome may
    /// set, not only the day-timeline ones: a biome keeping bees in the
    /// hive in clear weather reads true positionally, false as a dimension
    /// value, and weather still overrides it in rain. And the biome layer
    /// is single: `biome_layer` after `biome_layer_for` must not apply a
    /// modifier entry twice.
    #[test]
    fn builtin_biome_layer_covers_every_attribute_once() {
        let bees = attribute("gameplay/bees_stay_in_hive").unwrap();
        let biome = AttributeMap::parse(
            &serde_json::json!({"minecraft:gameplay/bees_stay_in_hive": true}),
        )
        .unwrap();
        let conditions = Conditions {
            rain: 0.0,
            thunder: 0.0,
            blend: None,
            biome: &|_| Some(&biome),
            clock: &|_| 6000,
            post_blend: None,
            post_biome: None,
        };
        let day = System::vanilla(true);
        assert_eq!(day.value(bees, &conditions), Some(Value::Bool(true)));
        assert_eq!(
            day.dimension_value(bees, &conditions),
            Some(Value::Bool(false))
        );

        let chance = attribute("gameplay/turtle_egg_hatch_chance").unwrap();
        let modifier = AttributeMap::parse(&serde_json::json!({
            "minecraft:gameplay/turtle_egg_hatch_chance":
                {"modifier": "add", "argument": 0.1}
        }))
        .unwrap();
        let mut builder = Builder::default();
        builder.biome_layer_for(chance);
        builder.biome_layer([&modifier]);
        builder.biome_layer([&modifier]);
        let system = builder.build();
        let conditions = Conditions {
            rain: 0.0,
            thunder: 0.0,
            blend: None,
            biome: &|_| Some(&modifier),
            clock: &|_| 6000,
            post_blend: None,
            post_biome: None,
        };
        match system.value(chance, &conditions) {
            Some(Value::Float(v)) => assert!((v - 0.102).abs() < 1e-6, "applied once: {v}"),
            other => panic!("hatch chance: {other:?}"),
        }
    }

    /// Weather colour channels are Horizon's byte-quantised values in
    /// production too, not only under `cfg(test)`, and a second
    /// `weather_layers` call does not blend the weather in twice.
    #[test]
    fn weather_maps_are_byte_quantised_and_weather_layer_is_single() {
        let (rain, thunder) = weather_maps();
        let fog = attribute("visual/fog_color").unwrap();
        assert_eq!(
            rain.get(fog),
            Some(&Entry::Multiply(Value::Rgb([
                127.0 / 255.0,
                127.0 / 255.0,
                153.0 / 255.0
            ])))
        );
        assert_eq!(
            thunder.get(fog),
            Some(&Entry::Multiply(Value::Rgb([
                63.0 / 255.0,
                63.0 / 255.0,
                76.0 / 255.0
            ])))
        );
        let sky_light = attribute("gameplay/sky_light_level").unwrap();
        let conditions = Conditions {
            rain: 1.0,
            thunder: 0.0,
            blend: None,
            biome: &|_| None,
            clock: &|_| 6000,
            post_blend: None,
            post_biome: None,
        };
        let once = {
            let mut builder = Builder::default();
            builder.weather_layers();
            builder.build().dimension_value(sky_light, &conditions)
        };
        let twice = {
            let mut builder = Builder::default();
            builder.weather_layers();
            builder.weather_layers();
            builder.build().dimension_value(sky_light, &conditions)
        };
        assert_eq!(once, twice);
        // Alpha-blended from the 15.0 default toward 4.0 at rain 1.0.
        match once {
            Some(Value::Float(v)) => assert!(v < 15.0 && v > 4.0, "weather applied: {v}"),
            other => panic!("sky light level: {other:?}"),
        }
    }

    /// `builtin_layers` is idempotent as a whole: the biome and weather
    /// layers already deduped, but a second `builtin_layers(true)` used
    /// to stack the day timeline a second time. A later call that turns
    /// the day timeline on still adds it, exactly once.
    #[test]
    fn builtin_layers_adds_the_day_timeline_once() {
        let track_layers = |system: &System| {
            system.samplers["gameplay/creaking_active"]
                .layers
                .iter()
                .filter(|l| matches!(l, Layer::Track { .. }))
                .count()
        };
        let mut builder = Builder::default();
        builder.builtin_layers(true);
        builder.builtin_layers(true);
        let system = builder.build();
        assert_eq!(track_layers(&system), 1);
        assert!(system.creaking_active(13000) && !system.creaking_active(6000));

        let mut builder = Builder::default();
        builder.builtin_layers(false);
        builder.builtin_layers(true);
        builder.builtin_layers(true);
        let system = builder.build();
        assert_eq!(track_layers(&system), 1);
        assert!(system.creaking_active(13000));
    }

    /// `at` reads the built sampler directly and resolves the attribute
    /// registry only on a miss: a system with no layers still reads each
    /// attribute's default (rain alone builds no weather layer), and a
    /// system holding some other attribute's sampler still defaults the
    /// ones it has no sampler for.
    #[test]
    fn at_reads_the_sampler_or_the_attribute_default() {
        let empty = Builder::default().build();
        assert_eq!(empty.eyeblossom_open(13000), None);
        assert!(!empty.creaking_active(13000));
        assert_eq!(empty.turtle_egg_hatch_chance(21500), 0.002);
        assert!(!empty.bees_stay_in_hive(18000, 1.0, 0.0));
        let swamp = AttributeMap::parse(
            &serde_json::json!({"minecraft:gameplay/increased_fire_burnout": true}),
        )
        .unwrap();
        assert!(!empty.increased_fire_burnout(Some(&swamp)));

        let pinned = AttributeMap::parse(
            &serde_json::json!({"minecraft:gameplay/creaking_active": true}),
        )
        .unwrap();
        let mut builder = Builder::default();
        builder.constant_layer(&pinned);
        let system = builder.build();
        assert!(system.creaking_active(6000));
        assert_eq!(system.turtle_egg_hatch_chance(21500), 0.002);
    }

    /// Zero-weight biome maps (the Gaussian kernel's last slice at an
    /// exact block centre) must not affect the blend: two of them seen
    /// first used to fold at `0 / 0` and NaN-poison every later map,
    /// and a lone zero-weight map overrode the base value outright.
    #[test]
    fn zero_weight_biome_maps_do_not_poison_the_blend() {
        let cloud_height = attribute("visual/cloud_height").unwrap();
        let map = |height: f64| {
            AttributeMap::parse(&serde_json::json!({"minecraft:visual/cloud_height": height}))
                .unwrap()
        };
        let (a, b, c) = (map(100.0), map(200.0), map(300.0));
        let base = Value::Float(50.0);

        let mut blend = BiomeBlend::default();
        blend.accumulate(0.0, &a);
        blend.accumulate(0.0, &b);
        blend.accumulate(1.0, &c);
        assert_eq!(blend.apply(cloud_height, &base), Value::Float(300.0));

        let mut blend = BiomeBlend::default();
        blend.accumulate(0.0, &a);
        assert_eq!(blend.apply(cloud_height, &base), base);

        // Positive weights still fold by their share of the total.
        let mut blend = BiomeBlend::default();
        blend.accumulate(1.0, &a);
        blend.accumulate(0.0, &b);
        blend.accumulate(3.0, &c);
        assert_eq!(blend.apply(cloud_height, &base), Value::Float(250.0));
    }

    /// Finite weights near `f64::MAX` must still fold by their share:
    /// summing two of them overflowed the running total to infinity,
    /// so the second map folded at alpha 0 and an equal-weight blend
    /// read as the first map alone. Scaling by the largest weight
    /// keeps the ratios (and ordinary weights) unchanged.
    #[test]
    fn huge_finite_biome_weights_fold_by_their_share() {
        let cloud_height = attribute("visual/cloud_height").unwrap();
        let map = |height: f64| {
            AttributeMap::parse(&serde_json::json!({"minecraft:visual/cloud_height": height}))
                .unwrap()
        };
        let (a, b) = (map(100.0), map(300.0));
        let base = Value::Float(50.0);

        let mut blend = BiomeBlend::default();
        blend.accumulate(1e308, &a);
        blend.accumulate(1e308, &b);
        assert_eq!(blend.apply(cloud_height, &base), Value::Float(200.0));

        // A 1:3 share at the same magnitude, and ordinary weights.
        let mut blend = BiomeBlend::default();
        blend.accumulate(5e307, &a);
        blend.accumulate(1.5e308, &b);
        assert_eq!(blend.apply(cloud_height, &base), Value::Float(250.0));
        let mut blend = BiomeBlend::default();
        blend.accumulate(1.0, &a);
        blend.accumulate(3.0, &b);
        assert_eq!(blend.apply(cloud_height, &base), Value::Float(250.0));
    }

    /// Weather levels are vanilla's clamped `[0, 1]` rain/thunder levels:
    /// an out-of-range level reads as the nearest end of that range
    /// instead of extrapolating the state-change lerp past the weather
    /// entry, and a NaN level applies no weather on its own channel
    /// without cancelling the other channel's known level.
    #[test]
    fn weather_levels_are_clamped_to_the_vanilla_range() {
        let sky_light = attribute("gameplay/sky_light_level").unwrap();
        let day = System::vanilla(true);
        let at = |rain: f32, thunder: f32| {
            let conditions = Conditions {
                rain,
                thunder,
                blend: None,
                biome: &|_| None,
                clock: &|_| 6000,
                post_blend: None,
                post_biome: None,
            };
            day.dimension_value(sky_light, &conditions)
        };
        // In-range weather still blends from the 15.0 default toward 4.0.
        match at(1.0, 0.0) {
            Some(Value::Float(v)) => assert!(v < 15.0 && v > 4.0, "full rain: {v}"),
            other => panic!("sky light level: {other:?}"),
        }
        assert_eq!(at(2.0, 0.0), at(1.0, 0.0), "rain above 1 is full rain");
        assert_eq!(
            at(1.0, -1.0),
            at(1.0, 0.0),
            "negative thunder does not inflate the rain-only level"
        );
        assert_eq!(at(1.0, 2.0), at(1.0, 1.0), "thunder above 1 is full thunder");
        assert_eq!(at(f32::NAN, f32::NAN), Some(Value::Float(15.0)));
        // A NaN level is no weather on that channel only: it must not
        // cancel the other channel (a NaN thunder level used to make
        // the rain-only level NaN and skip the rain entry too).
        assert_eq!(
            at(1.0, f32::NAN),
            at(1.0, 0.0),
            "NaN thunder does not cancel rain"
        );
        assert_eq!(
            at(f32::NAN, 1.0),
            at(0.0, 1.0),
            "NaN rain does not cancel thunder"
        );
    }

    /// At an exact block centre the kernel's last slice on every axis
    /// weighs 0: those 91 samples are skipped entirely (no biome
    /// lookup, no zero-weight accumulate), while the surviving 125
    /// keep their weights and coordinates. Off centre every slice
    /// weighs something and all 216 samples still run.
    #[test]
    fn gaussian_sample_skips_zero_weight_slices_at_a_block_centre() {
        let collect = |position: [f64; 3]| {
            let mut sampled = Vec::new();
            let mut accumulated = Vec::new();
            gaussian_sample(
                position,
                |x, y, z| {
                    sampled.push((x, y, z));
                    (x, y, z)
                },
                |weight, at| accumulated.push((weight, at)),
            );
            (sampled, accumulated)
        };

        let (sampled, accumulated) = collect([0.5, 0.5, 0.5]);
        assert_eq!(sampled.len(), 125, "5x5x5 nonzero slices");
        assert_eq!(accumulated.len(), 125);
        assert!(
            accumulated.iter().all(|(weight, _)| *weight > 0.0),
            "no zero-weight accumulate"
        );
        // Axis weights at a centre are 1, 4, 6, 4, 1 (sum 16), so the
        // accumulated weights still total 16^3, over coordinates -2..=2.
        let total: f64 = accumulated.iter().map(|(weight, _)| weight).sum();
        assert_eq!(total, 4096.0);
        assert!(
            sampled
                .iter()
                .all(|&(x, y, z)| (-2..=2).contains(&x)
                    && (-2..=2).contains(&y)
                    && (-2..=2).contains(&z)),
            "the zero-weight +3 slice is never sampled: {sampled:?}"
        );
        // Order is still z, then x, then y.
        assert_eq!(sampled.first(), Some(&(-2, -2, -2)));
        assert_eq!(sampled.last(), Some(&(2, 2, 2)));

        let (sampled, accumulated) = collect([0.75, 0.75, 0.75]);
        assert_eq!(sampled.len(), 216, "off centre nothing is skipped");
        assert!(accumulated.iter().all(|(weight, _)| *weight > 0.0));
    }

    /// A position whose kernel slices fall outside `i32` — non-finite,
    /// or near/past the `i32` ends — samples nothing instead of
    /// saturating the cast and overflowing `integral - 2 + slice`
    /// (a debug-build panic, wrapped coordinates and infinite/NaN
    /// weights in release). The extreme representable positions still
    /// sample their full nonzero kernel, reaching exactly
    /// `i32::MIN` / `i32::MAX` on the pushed axis.
    #[test]
    fn gaussian_sample_skips_unrepresentable_positions() {
        let collect = |position: [f64; 3]| {
            let mut sampled = Vec::new();
            gaussian_sample(
                position,
                |x, y, z| {
                    sampled.push((x, y, z));
                    (x, y, z)
                },
                |weight, _| assert!(weight.is_finite() && weight > 0.0, "weight {weight}"),
            );
            sampled
        };

        for position in [
            [f64::NAN, 0.5, 0.5],
            [0.5, f64::INFINITY, 0.5],
            [0.5, 0.5, f64::NEG_INFINITY],
            [3.0e9, 0.5, 0.5],
            [-3.0e9, 0.5, 0.5],
            // `p = i32::MAX`: the +3 slice would overflow.
            [f64::from(i32::MAX) + 0.5, 0.5, 0.5],
            // `p = i32::MIN + 1`: the -2 slice would overflow.
            [f64::from(i32::MIN) + 1.5, 0.5, 0.5],
        ] {
            assert!(collect(position).is_empty(), "no sampling at {position:?}");
        }

        // Highest representable slices: `p = i32::MAX - 3 + 0.25`, so
        // the +3 slice weighs 0.25 and reaches `i32::MAX` exactly,
        // nothing wrapping (6 x-slices, 5 each on the centred axes).
        let sampled = collect([f64::from(i32::MAX - 3) + 0.75, 0.5, 0.5]);
        assert_eq!(sampled.len(), 150);
        assert_eq!(sampled.iter().map(|&(x, _, _)| x).max(), Some(i32::MAX));

        // Lowest representable centre: `p = i32::MIN + 2`.
        let sampled = collect([f64::from(i32::MIN + 2) + 0.5, 0.5, 0.5]);
        assert_eq!(sampled.len(), 125);
        assert_eq!(sampled.iter().map(|&(x, _, _)| x).min(), Some(i32::MIN));
    }
}
