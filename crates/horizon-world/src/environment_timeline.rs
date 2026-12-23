//! Timelines (`net.minecraft.world.timeline`): tracks of keyframes that change environment
//! attributes over a clock's ticks (`Timeline`, `AttributeTrack`, `AttributeTrackSampler`), and
//! the keyframe machinery under them (`KeyframeTrack`, `KeyframeTrackSampler`, `EasingType`,
//! `Ease`).
//!
//! Production caller: `environment_system` (`Builder::timeline_layer` and the
//! built-in `day_timeline`, sampled through `System::vanilla`). This file is
//! only the timeline/track/easing machinery: no datapack timeline registry
//! loader or `/time` command wiring lives here, and `current_ticks`,
//! `period_count` and `time_marker` have no production caller yet.
use crate::environment_attributes::{Attribute, Entry, Value, attribute};
use horizon_core::{geometry::trig, jmath};
use serde_json::Value as Json;

/// `Mth.square` / `Mth.cube`.
fn square(x: f32) -> f32 {
    x * x
}
fn cube(x: f32) -> f32 {
    x * x * x
}

/// `Ease.outBounce` (its `d1 = 2.75` is declared but unused).
fn out_bounce(x: f32) -> f32 {
    if x < 0.363_636_37 {
        7.5625 * square(x)
    } else if x < 0.727_272_75 {
        7.5625 * square(x - 0.545_454_56) + 0.75
    } else if f64::from(x) < 0.909_090_909_090_909_1 {
        7.5625 * square(x - 0.818_181_8) + 0.9375
    } else {
        7.5625 * square(x - 0.954_545_44) + 0.984_375
    }
}

const TWO_THIRDS_PI: f64 = (std::f64::consts::PI * 2.0 / 3.0) as f32 as f64;
const HALF_PI: f32 = std::f64::consts::FRAC_PI_2 as f32;
const PI: f32 = std::f64::consts::PI as f32;

/// `EasingType`'s named easings and `Ease`'s functions, with Java's float and double steps.
/// `Ease.inCirc`: `(float)(-Math.sqrt(1.0F - x * x)) + 1.0F`. Outside [-1, 1] the root is HotSpot's NaN (x86's
/// negative default NaN), which `-` makes positive and `+ 1.0F` keeps. LLVM may fold `-r + 1.0` into `1.0 - r`,
/// whose NaN keeps the root's sign, so the NaN is returned before the addition.
fn in_circ(x: f32) -> f32 {
    let radicand = f64::from(1.0 - x * x);
    if radicand < 0.0 {
        const IN_CIRC_NAN: u32 = if cfg!(target_arch = "aarch64") {
            0xffc0_0000
        } else {
            0x7fc0_0000
        };
        return f32::from_bits(IN_CIRC_NAN);
    }
    ((-radicand.sqrt()) as f32) + 1.0
}

fn out_circ(x: f32) -> f32 {
    let d = x - 1.0;
    let radicand = f64::from(1.0 - d * d);
    if radicand < 0.0 {
        const OUT_CIRC_NAN: u32 = if cfg!(target_arch = "aarch64") {
            0x7fc0_0000
        } else {
            0xffc0_0000
        };
        return f32::from_bits(OUT_CIRC_NAN);
    }
    radicand.sqrt() as f32
}

const EASINGS: [(&str, fn(f32) -> f32); 32] = [
    ("constant", |_| 0.0),
    ("linear", |x| x),
    ("in_back", |x| square(x) * (2.701_58 * x - 1.701_58)),
    ("in_bounce", |x| 1.0 - out_bounce(1.0 - x)),
    ("in_circ", in_circ),
    ("in_cubic", cube),
    ("in_elastic", |x| {
        if x == 0.0 {
            return 0.0;
        }
        if x == 1.0 {
            return 1.0;
        }
        let x = f64::from(x);
        (-jmath::pow(2.0, 10.0 * x - 10.0) * jmath::sin((x * 10.0 - 10.75) * TWO_THIRDS_PI)) as f32
    }),
    ("in_expo", |x| {
        if x == 0.0 {
            0.0
        } else {
            jmath::pow(2.0, 10.0 * f64::from(x) - 10.0) as f32
        }
    }),
    ("in_quad", |x| x * x),
    ("in_quart", |x| square(square(x))),
    ("in_quint", |x| square(square(x)) * x),
    ("in_sine", |x| 1.0 - trig::cos(f64::from(x * HALF_PI))),
    ("in_out_back", |x| {
        if x < 0.5 {
            4.0 * x * x * (7.189_819 * x - 2.594_909_4) / 2.0
        } else {
            let dt = 2.0 * x - 2.0;
            (dt * dt * (3.594_909_4 * dt + 2.594_909_4) + 2.0) / 2.0
        }
    }),
    ("in_out_bounce", |x| {
        if x < 0.5 {
            (1.0 - out_bounce(1.0 - 2.0 * x)) / 2.0
        } else {
            (1.0 + out_bounce(2.0 * x - 1.0)) / 2.0
        }
    }),
    ("in_out_circ", |x| {
        let x = f64::from(x);
        if x < 0.5 {
            ((1.0 - (1.0 - jmath::pow(2.0 * x, 2.0)).sqrt()) / 2.0) as f32
        } else {
            (((1.0 - jmath::pow(-2.0 * x + 2.0, 2.0)).sqrt() + 1.0) / 2.0) as f32
        }
    }),
    ("in_out_cubic", |x| {
        if x < 0.5 {
            4.0 * cube(x)
        } else {
            (1.0 - jmath::pow(-2.0 * f64::from(x) + 2.0, 3.0) / 2.0) as f32
        }
    }),
    ("in_out_elastic", |x| {
        if x == 0.0 {
            return 0.0;
        }
        if x == 1.0 {
            return 1.0;
        }
        let xd = f64::from(x);
        // The bytecode multiplies by the float `c5 = (float) PI * 4 / 9`, widened.
        let sin = jmath::sin((20.0 * xd - 11.125) * f64::from(PI * 4.0 / 9.0));
        if x < 0.5 {
            (-(jmath::pow(2.0, 20.0 * xd - 10.0) * sin) / 2.0) as f32
        } else {
            (jmath::pow(2.0, -20.0 * xd + 10.0) * sin / 2.0 + 1.0) as f32
        }
    }),
    ("in_out_expo", |x| {
        let xd = f64::from(x);
        if x < 0.5 {
            if x == 0.0 {
                0.0
            } else {
                (jmath::pow(2.0, 20.0 * xd - 10.0) / 2.0) as f32
            }
        } else if x == 1.0 {
            1.0
        } else {
            ((2.0 - jmath::pow(2.0, -20.0 * xd + 10.0)) / 2.0) as f32
        }
    }),
    ("in_out_quad", |x| {
        if x < 0.5 {
            2.0 * square(x)
        } else {
            (1.0 - jmath::pow(-2.0 * f64::from(x) + 2.0, 2.0) / 2.0) as f32
        }
    }),
    ("in_out_quart", |x| {
        if x < 0.5 {
            8.0 * square(square(x))
        } else {
            (1.0 - jmath::pow(-2.0 * f64::from(x) + 2.0, 4.0) / 2.0) as f32
        }
    }),
    ("in_out_quint", |x| {
        if f64::from(x) < 0.5 {
            16.0 * x * x * x * x * x
        } else {
            (1.0 - jmath::pow(-2.0 * f64::from(x) + 2.0, 5.0) / 2.0) as f32
        }
    }),
    ("in_out_sine", |x| {
        -(trig::cos(f64::from(PI * x)) - 1.0) / 2.0
    }),
    ("out_back", |x| {
        1.0 + 2.701_58 * cube(x - 1.0) + 1.701_58 * square(x - 1.0)
    }),
    ("out_bounce", out_bounce),
    ("out_circ", out_circ),
    ("out_cubic", |x| 1.0 - cube(1.0 - x)),
    ("out_elastic", |x| {
        if x == 0.0 {
            return 0.0;
        }
        if x == 1.0 {
            return 1.0;
        }
        let x = f64::from(x);
        (jmath::pow(2.0, -10.0 * x) * jmath::sin((x * 10.0 - 0.75) * TWO_THIRDS_PI) + 1.0) as f32
    }),
    ("out_expo", |x| {
        if x == 1.0 {
            1.0
        } else {
            1.0 - jmath::pow(2.0, -10.0 * f64::from(x)) as f32
        }
    }),
    ("out_quad", |x| 1.0 - square(1.0 - x)),
    ("out_quart", |x| 1.0 - square(square(1.0 - x))),
    ("out_quint", |x| {
        1.0 - jmath::pow(1.0 - f64::from(x), 5.0) as f32
    }),
    ("out_sine", |x| trig::sin(f64::from(x * HALF_PI))),
];

/// `EasingType.CubicBezier.CubicCurve`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Curve {
    a: f32,
    b: f32,
    c: f32,
}

impl Curve {
    /// `EasingType.CubicBezier.curveFromControls`.
    fn from_controls(v1: f32, v2: f32) -> Self {
        Self {
            a: 3.0 * v1 - 3.0 * v2 + 1.0,
            b: -6.0 * v1 + 3.0 * v2,
            c: 3.0 * v1,
        }
    }
    /// `EasingType.CubicBezier.CubicCurve.sample`.
    fn sample(self, t: f32) -> f32 {
        ((self.a * t + self.b) * t + self.c) * t
    }
    /// `EasingType.CubicBezier.CubicCurve.sampleGradient`.
    fn gradient(self, t: f32) -> f32 {
        (3.0 * self.a * t + 2.0 * self.b) * t + self.c
    }
}

/// `EasingType`: a named easing or a cubic Bézier.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Easing {
    Named(fn(f32) -> f32),
    CubicBezier { x: Curve, y: Curve },
}

impl Easing {
    pub(crate) const LINEAR: Self = Self::Named(|x| x);
    const CONSTANT: Self = Self::Named(|_| 0.0);

    /// `EasingType.CODEC`: a name, or `{"cubic_bezier": [x1, y1, x2, y2]}` with x1 and x2 in
    /// 0-1 (`EasingType.CubicBezierControls.validate`).
    pub(crate) fn parse(json: &Json) -> Result<Self, String> {
        if let Some(name) = json.as_str() {
            // `Identifier.parse`: a bare path and the empty namespace both
            // default to `minecraft:`, so `linear`, `:linear` and
            // `minecraft:linear` are the one registered easing.
            let id = horizon_core::identifier::Identifier::parse(name)
                .map_err(|e| format!("unknown easing {name}: {e}"))?;
            if id.namespace() != "minecraft" {
                return Err(format!("unknown easing {name}"));
            }
            return EASINGS
                .iter()
                .find(|e| e.0 == id.path())
                .map(|e| Self::Named(e.1))
                .ok_or_else(|| format!("unknown easing {name}"));
        }
        let controls = json
            .get("cubic_bezier")
            .and_then(Json::as_array)
            .filter(|c| c.len() == 4);
        let controls = controls.ok_or_else(|| format!("not an easing: {json}"))?;
        let mut c = [0.0f32; 4];
        for (slot, value) in c.iter_mut().zip(controls) {
            *slot = codec_float(value).ok_or("cubic_bezier needs numbers")?;
        }
        let [x1, y1, x2, y2] = c;
        if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
            return Err("cubic_bezier x1 and x2 must be in [0; 1]".into());
        }
        Ok(Self::CubicBezier {
            x: Curve::from_controls(x1, x2),
            y: Curve::from_controls(y1, y2),
        })
    }

    /// `EasingType.apply`.
    pub(crate) fn apply(&self, x: f32) -> f32 {
        match *self {
            Self::Named(f) => f(x),
            Self::CubicBezier { x: xc, y: yc } => yc.sample(solve_t(xc, x)),
        }
    }
}

/// `EasingType.CubicBezier.solveT`: 4 Newton-Raphson steps, then the bisection.
fn solve_t(curve: Curve, x: f32) -> f32 {
    let mut t = x;
    for _ in 0..4 {
        let error = curve.sample(t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        let gradient = curve.gradient(t);
        if gradient < 1.0e-5 {
            break;
        }
        // `Mth.clamp(float)`.
        let step = error / gradient;
        t -= if step < -0.25 {
            -0.25
        } else if step.is_nan() {
            step
        } else {
            step.min(0.25)
        };
    }
    solve_t_bisect(curve, x, t)
}

/// `EasingType.CubicBezier.solveTBisect`: halves 0-1 from `t` until the curve is within 1e-5.
fn solve_t_bisect(curve: Curve, x: f32, mut t: f32) -> f32 {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    while t0 < t1 {
        let error = curve.sample(t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        if error < 0.0 {
            t0 = t;
        } else {
            t1 = t;
        }
        t = (t1 + t0) / 2.0;
    }
    t
}

/// `Codec.INT` of a JSON number (`Number.intValue`: truncated), as in
/// `environment_attributes`: a decimal/exponent literal goes through
/// `(int) Double.parseDouble` and saturates, an integer literal keeps only
/// the low 32 bits and wraps. Reading these fields with `as_i64` plus an
/// `i32` range check rejected spellings vanilla decodes (`24000.0`, `6e3`,
/// `4294991296`), dropping the whole timeline instead of sampling it.
fn codec_int(json: &Json) -> Option<i32> {
    let n = json.as_number()?;
    n.as_i64()
        .map(|i| i as i32)
        .or_else(|| n.as_u64().map(|i| i as i32))
        .or_else(|| n.as_f64().map(|f| f as i32))
}

/// `Codec.FLOAT` of a JSON number (`Number.floatValue`): Gson keeps the
/// literal and `Float.parseFloat` rounds it straight to `f32`. An integer
/// literal is exact in serde_json too, so parse its digits directly —
/// going through `f64` double-rounds integers past 2^53 (1152921573326323713
/// sits just past an `f32` midpoint, but its `f64` is the midpoint itself,
/// so the cast tied to the even neighbour below instead of rounding up).
/// A decimal/exponent literal is already an `f64` in serde_json, so cast
/// that, as `environment_attributes` does.
fn codec_float(json: &Json) -> Option<f32> {
    let n = json.as_number()?;
    if n.is_i64() || n.is_u64() {
        n.to_string().parse().ok()
    } else {
        n.as_f64().map(|f| f as f32)
    }
}

/// `AttributeTrack`: a modifier and the keyframes of its argument (`KeyframeTrack`).
pub struct Track {
    pub attribute: &'static Attribute,
    keyframes: Vec<(i32, Entry)>,
    easing: Easing,
}

impl Track {
    /// `AttributeTrack.createCodec`: `{"modifier"?, "keyframes": [{"ticks", "value"}],
    /// "ease"?}`, the modifier `override` by default, with `KeyframeTrack.validateKeyframes`.
    pub(crate) fn parse(attribute: &'static Attribute, json: &Json) -> Result<Self, String> {
        let op = json
            .get("modifier")
            .map_or(Some("override"), Json::as_str)
            .ok_or("modifier is not a string")?;
        let list = json
            .get("keyframes")
            .and_then(Json::as_array)
            .ok_or("no keyframes")?;
        let keyframes = list
            .iter()
            .map(|k| {
                let ticks = k
                    .get("ticks")
                    .and_then(codec_int)
                    .ok_or("keyframe without ticks")?;
                if ticks < 0 {
                    return Err("ticks must be non-negative".into());
                }
                let value = k.get("value").ok_or("keyframe without value")?;
                Ok((ticks, Entry::with_modifier(attribute, op, value)?))
            })
            .collect::<Result<Vec<_>, String>>()?;
        if keyframes.is_empty() {
            return Err("Keyframes must not be empty".into());
        }
        if keyframes.windows(2).any(|w| w[1].0 < w[0].0) {
            return Err("Keyframes must be ordered by ticks field".into());
        }
        // `KeyframeTrack.validateKeyframes`: at most 2 keyframes share a tick
        // (a step from the first to the second at that tick).
        let mut run = 1;
        for w in keyframes.windows(2) {
            run = if w[1].0 == w[0].0 { run + 1 } else { 1 };
            if run > 2 {
                return Err(format!("More than 2 keyframes on same tick: {}", w[1].0));
            }
        }
        let easing = json.get("ease").map_or(Ok(Easing::LINEAR), Easing::parse)?;
        Ok(Self {
            attribute,
            keyframes,
            easing,
        })
    }

    /// `KeyframeTrack.validatePeriod`: every keyframe within `[0; period]`.
    pub(crate) fn validate_period(&self, period: i32) -> Result<(), String> {
        match self.keyframes.iter().find(|k| k.0 < 0 || k.0 > period) {
            Some((ticks, _)) => Err(format!(
                "Keyframe at tick {ticks} must be in range [0; {period}]"
            )),
            None => Ok(()),
        }
    }

    /// `KeyframeTrackSampler.bakeSegments`: with a period, the last keyframe also leads into
    /// the first across the loop.
    pub(crate) fn sampler(&self, period: Option<i32>) -> TrackSampler {
        // `Timeline::parse` rejects a non-positive period; a direct caller
        // passing one gets a non-looping sampler instead of a `% 0` panic
        // in `TrackSampler::sample`.
        let period = period.filter(|p| *p > 0);
        let k = &self.keyframes;
        // Segment ticks are `i64`: the wrap segment ends at `first + period`,
        // which overflows `i32` for a period near `i32::MAX` (Java wraps it
        // negative and the segment never samples; Bedrock keeps the maths).
        let segment = |from: &(i32, Entry), from_ticks: i64, to: &(i32, Entry), to_ticks: i64| {
            Segment::new(self.easing, from.1.clone(), from_ticks, to.1.clone(), to_ticks)
        };
        // Exact segment count, so baking never reallocates: one constant
        // segment for a lone keyframe, else one per keyframe pair plus the
        // two wrap segments when looping.
        let capacity = if k.len() == 1 {
            1
        } else {
            k.len() - 1 + if period.is_some() { 2 } else { 0 }
        };
        let mut segments = Vec::with_capacity(capacity);
        // Segment end ticks in their own contiguous array: `sample` searches
        // only these, and probing them through the much larger `Segment`
        // stride touched a fresh cache line per binary-search step on
        // many-keyframe tracks.
        let mut end_ticks = Vec::with_capacity(capacity);
        if k.len() == 1 {
            segments.push(Segment::new(
                Easing::CONSTANT,
                k[0].1.clone(),
                0,
                k[0].1.clone(),
                0,
            ));
            end_ticks.push(0);
        } else {
            let (first, last) = (&k[0], &k[k.len() - 1]);
            if let Some(p) = period {
                segments.push(segment(
                    last,
                    i64::from(last.0) - i64::from(p),
                    first,
                    i64::from(first.0),
                ));
                end_ticks.push(i64::from(first.0));
            }
            self.add_segments_from_keyframes(&mut segments, &mut end_ticks);
            if let Some(p) = period {
                segments.push(segment(
                    last,
                    i64::from(last.0),
                    first,
                    i64::from(first.0) + i64::from(p),
                ));
                end_ticks.push(i64::from(first.0) + i64::from(p));
            }
        }
        // Recorded once at bake time so `sample` can binary-search instead
        // of scanning every segment per tick. A validated period always
        // bakes in non-decreasing end-tick order; a direct caller passing
        // a period shorter than the keyframe span can bake a wrap segment
        // ending before an earlier segment, and that sampler must keep the
        // original linear `find` choice.
        let segments_ordered = end_ticks.windows(2).all(|w| w[0] <= w[1]);
        TrackSampler {
            attribute: self.attribute,
            period,
            segments,
            end_ticks,
            segments_ordered,
        }
    }
}

impl Track {
    /// `KeyframeTrackSampler.addSegmentsFromKeyframes`: one segment per pair of keyframes.
    fn add_segments_from_keyframes(&self, out: &mut Vec<Segment>, end_ticks: &mut Vec<i64>) {
        for w in self.keyframes.windows(2) {
            out.push(Segment::new(
                self.easing,
                w[0].1.clone(),
                i64::from(w[0].0),
                w[1].1.clone(),
                i64::from(w[1].0),
            ));
            end_ticks.push(i64::from(w[1].0));
        }
    }
}

struct Segment {
    easing: Easing,
    from: Entry,
    from_ticks: i64,
    to: Entry,
    /// `(to_ticks - from_ticks) as f32`, baked once so `sample` skips the
    /// `i64` subtraction and conversion per tick. The value is bit-identical
    /// to computing it in `sample`, so alpha is unchanged.
    span: f32,
}

impl Segment {
    fn new(easing: Easing, from: Entry, from_ticks: i64, to: Entry, to_ticks: i64) -> Self {
        Self {
            easing,
            from,
            from_ticks,
            to,
            span: (to_ticks - from_ticks) as f32,
        }
    }
}

/// `AttributeTrackSampler` over a `KeyframeTrackSampler`: the track's modifier, with the
/// argument sampled at a clock's total ticks.
pub(crate) struct TrackSampler {
    pub(crate) attribute: &'static Attribute,
    period: Option<i32>,
    segments: Vec<Segment>,
    /// Each segment's end tick, parallel to `segments` (see `Track::sampler`).
    end_ticks: Vec<i64>,
    segments_ordered: bool,
}

impl TrackSampler {
    /// `KeyframeTrackSampler.sample`: the argument at `ticks`, looped by the period
    /// (`KeyframeTrackSampler.loopTicks`: Java's floor modulo).
    pub(crate) fn sample(&self, ticks: i64) -> Entry {
        // Already inside the period (the common case once a caller loops
        // ticks itself): skip the `i64` floor-modulo division entirely.
        let t = match self.period {
            Some(p) if ticks >= 0 && ticks < i64::from(p) => ticks,
            Some(p) => ticks.rem_euclid(i64::from(p)),
            None => ticks,
        };
        // First segment ending after `t`, else the last. On a long ordered
        // track `partition_point` finds that segment in O(log n) (duplicate
        // end ticks included: they are all `<= t` at a step); on a short
        // track (the built-in day track bakes three segments) scanning the
        // contiguous end ticks beats binary search branches, and it is
        // also the choice an unordered bake must keep.
        let index = if self.segments_ordered && self.end_ticks.len() > 16 {
            self.end_ticks
                .partition_point(|&end| end <= t)
                .min(self.segments.len() - 1)
        } else {
            self.end_ticks
                .iter()
                .position(|&end| t < end)
                .unwrap_or(self.segments.len() - 1)
        };
        let segment = &self.segments[index];
        if t <= segment.from_ticks {
            return segment.from.clone();
        }
        if t >= self.end_ticks[index] {
            return segment.to.clone();
        }
        let alpha = (t - segment.from_ticks) as f32 / segment.span;
        Entry::keyframe_lerp(
            self.attribute,
            segment.easing.apply(alpha),
            &segment.from,
            &segment.to,
        )
    }

    /// `AttributeTrackSampler.applyTimeBased`.
    pub(crate) fn apply(&self, base: &Value, ticks: i64) -> Value {
        self.sample(ticks).apply(base)
    }
}

/// `Timeline`: tracks on one clock, optionally looping every `period_ticks`.
pub struct Timeline {
    /// The `WorldClock` it reads.
    pub clock: String,
    pub period: Option<i32>,
    pub tracks: Vec<Track>,
    /// `time_markers`: named ticks within the period (`/time set <marker>`).
    pub time_markers: std::collections::BTreeMap<String, i32>,
}

impl Timeline {
    /// `Timeline.DIRECT_CODEC` with `Timeline.validateInternal`: time markers inside the
    /// period, and every track's keyframes within it. Tracks of attributes that aren't
    /// registered fail.
    pub fn parse(json: &Json) -> Result<Self, String> {
        let clock = json.get("clock").and_then(Json::as_str).ok_or("no clock")?;
        // The clock is a `WorldClock` identifier (`Identifier.parse`): a bare
        // path defaults to the `minecraft:` namespace, so store the canonical
        // form the clock lookup keys on instead of the verbatim spelling, and
        // reject spellings no identifier (or clock) can have.
        let clock = horizon_core::identifier::Identifier::parse(clock)
            .map_err(|e| format!("invalid clock {clock}: {e}"))?;
        if clock.path().is_empty() {
            return Err("invalid clock: empty path".into());
        }
        let clock = clock.to_string();
        let period = match json.get("period_ticks") {
            None => None,
            Some(p) => Some(
                codec_int(p)
                    .filter(|p| *p > 0)
                    .ok_or("period_ticks must be positive")?,
            ),
        };
        let tracks_json = match json.get("tracks") {
            None => None,
            Some(tracks) => Some(tracks.as_object().ok_or("tracks is not an object")?),
        };
        let mut tracks: Vec<Track> = Vec::new();
        for (id, track) in tracks_json.into_iter().flatten() {
            let attribute = attribute(id).ok_or_else(|| format!("unknown attribute {id}"))?;
            let track = Track::parse(attribute, track).map_err(|e| format!("{id}: {e}"))?;
            // `tracks` is a map keyed by the attribute identifier: spellings
            // of one attribute (`gameplay/...`, `:gameplay/...`,
            // `minecraft:gameplay/...`) are one entry, not several layers
            // applying the same modifier repeatedly.
            match tracks.iter_mut().find(|t| t.attribute.id == attribute.id) {
                Some(existing) => *existing = track,
                None => tracks.push(track),
            }
        }
        let markers_json = match json.get("time_markers") {
            None => None,
            Some(markers) => {
                Some(markers.as_object().ok_or("time_markers is not an object")?)
            }
        };
        let mut time_markers = std::collections::BTreeMap::new();
        for (id, marker) in markers_json.into_iter().flatten() {
            // Marker names are `Identifier`s too: canonicalise like the clock,
            // so `dawn`, `:dawn` and `minecraft:dawn` are one marker (not
            // three, with `:dawn` unreachable from `time_marker`), and reject
            // spellings no identifier can have.
            let id = horizon_core::identifier::Identifier::parse(id)
                .map_err(|e| format!("invalid time marker {id}: {e}"))?;
            if id.path().is_empty() {
                return Err("invalid time marker: empty path".into());
            }
            let id = id.to_string();
            let ticks = codec_int(marker)
                .or_else(|| marker.get("ticks").and_then(codec_int))
                .filter(|t| *t >= 0)
                .ok_or_else(|| format!("Time Marker {id} has no valid ticks"))?;
            if let Some(period) = period
                && ticks >= period
            {
                return Err(format!("Time Marker {id} must be in range [0; {period})"));
            }
            time_markers.insert(id.clone(), ticks);
        }
        if let Some(period) = period {
            for track in &tracks {
                track.validate_period(period)?;
            }
        }
        Ok(Self {
            clock,
            period,
            tracks,
            time_markers,
        })
    }

    /// `Timeline.getCurrentTicks`: the clock's total ticks, within the period when there is
    /// one (Java floor modulo, as `KeyframeTrackSampler.loopTicks` samples it).
    pub fn current_ticks(&self, total: i64) -> i64 {
        // Non-positive period (parse rejects it; fields are pub): no loop,
        // rather than a `% 0` panic.
        self.period
            .filter(|p| *p > 0)
            .map_or(total, |p| total.rem_euclid(i64::from(p)))
    }

    /// `Timeline.getPeriodCount`: whole periods the clock has run (floor division, so
    /// `period_count * period + current_ticks == total` even before tick 0).
    pub fn period_count(&self, total: i64) -> i32 {
        self.period
            .filter(|p| *p > 0)
            .map_or(0, |p| total.div_euclid(i64::from(p)) as i32)
    }

    /// A `time_markers` entry's tick, with or without the `minecraft:` namespace.
    pub fn time_marker(&self, id: &str) -> Option<i32> {
        // Stored canonicalised; canonicalise the lookup the same way, so
        // `:day` finds `minecraft:day` as `day` and `minecraft:day` do.
        let canonical = horizon_core::identifier::Identifier::parse(id)
            .ok()
            .filter(|parsed| !parsed.path().is_empty())
            .map(|parsed| parsed.to_string());
        canonical
            .as_deref()
            .and_then(|id| self.time_markers.get(id))
            .or_else(|| self.time_markers.get(id))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_domain_circ_easings_preserve_vanilla_nan_bits() {
        let expected_in = if cfg!(target_arch = "aarch64") {
            0xffc0_0000
        } else {
            0x7fc0_0000
        };
        let expected_out = if cfg!(target_arch = "aarch64") {
            0x7fc0_0000
        } else {
            0xffc0_0000
        };
        let in_circ = Easing::parse(&serde_json::json!("in_circ")).unwrap();
        let out_circ = Easing::parse(&serde_json::json!("out_circ")).unwrap();
        assert_eq!(in_circ.apply(1.2).to_bits(), expected_in);
        assert_eq!(out_circ.apply(-0.2).to_bits(), expected_out);
    }

    #[test]
    fn cubic_bezier_integer_controls_decode_as_codec_float_not_via_f64() {
        // `Codec.FLOAT` is `Number.floatValue`: `Float.parseFloat` on the
        // literal. 2^60 + 2^36 + 1 is just past the midpoint between the
        // f32s 2^60 and 2^60 + 2^37, so it rounds up; through `f64` it
        // first became the midpoint itself and tied down to 2^60.
        assert_eq!(
            codec_float(&serde_json::json!(1152921573326323713u64)),
            Some(1152921642045800448.0f32)
        );
        assert_eq!(
            codec_float(&serde_json::json!(-1152921573326323713i64)),
            Some(-1152921642045800448.0f32)
        );
        // Ordinary controls are unchanged, and non-numbers still fail.
        assert_eq!(codec_float(&serde_json::json!(0.1)), Some(0.1f32));
        assert_eq!(codec_float(&serde_json::json!(1)), Some(1.0f32));
        assert_eq!(codec_float(&serde_json::json!("0.1")), None);
        assert!(Easing::parse(&serde_json::json!({
            "cubic_bezier": [0, 1152921573326323713u64, 1, 0]
        }))
        .is_ok());
    }

    fn day() -> Timeline {
        Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 24000,
            "time_markers": {"minecraft:day": 1000, "noon": {"ticks": 6000}},
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "ease": "minecraft:constant",
                "keyframes": [
                    {"ticks": 21062, "value": 1.0},
                    {"ticks": 21905, "value": 0.002}
                ]
            }}
        }))
        .unwrap()
    }

    #[test]
    fn clock_is_canonicalised_and_validated_as_an_identifier() {
        // A bare path is the same clock as its `minecraft:` spelling; storing
        // it verbatim used to miss the canonical clock lookup entirely.
        for spelling in ["overworld", ":overworld", "minecraft:overworld"] {
            let timeline =
                Timeline::parse(&serde_json::json!({"clock": spelling})).unwrap();
            assert_eq!(timeline.clock, "minecraft:overworld", "{spelling}");
        }
        for bad in ["", "a:", "Overworld!", "not a clock"] {
            assert!(
                Timeline::parse(&serde_json::json!({"clock": bad})).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn markers_are_kept_and_current_ticks_floor_wraps() {
        let timeline = day();
        assert_eq!(timeline.time_marker("day"), Some(1000));
        assert_eq!(timeline.time_marker("minecraft:noon"), Some(6000));
        assert_eq!(timeline.time_marker("night"), None);
        assert_eq!(timeline.current_ticks(-1), 23999);
        assert_eq!(timeline.period_count(-1), -1);
        assert_eq!(timeline.current_ticks(24000 + 5), 5);
        assert_eq!(timeline.period_count(24000 + 5), 1);
        assert!(Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld", "period_ticks": 24000,
            "time_markers": {"minecraft:day": 24000}, "tracks": {}
        }))
        .is_err());
    }

    #[test]
    fn constant_track_steps_at_keyframes_and_wraps_the_period() {
        let timeline = day();
        let sampler = timeline.tracks[0].sampler(timeline.period);
        let at = |ticks: i64| match sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        assert_eq!(at(0), 0.002);
        assert_eq!(at(21061), 0.002);
        assert_eq!(at(21062), 1.0);
        assert_eq!(at(21904), 1.0);
        assert_eq!(at(21905), 0.002);
        // Looped by the period, including before tick 0.
        assert_eq!(at(24000 + 21500), 1.0);
        assert_eq!(at(21500 - 24000), 1.0);
    }

    #[test]
    fn many_segment_sampler_picks_the_same_segment_as_a_linear_scan() {
        // 64 keyframes bake 65 segments; sampling binary-searches them, so
        // pin every keyframe, midpoint, and the wrap segment against the
        // values a linear first-segment-ending-after-`t` scan would pick.
        let keyframes: Vec<serde_json::Value> = (0..64)
            .map(|i| {
                serde_json::json!({"ticks": i * 10, "value": f64::from(i) / 64.0})
            })
            .collect();
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 640,
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": keyframes
            }}
        }))
        .unwrap();
        let sampler = timeline.tracks[0].sampler(timeline.period);
        assert!(sampler.segments_ordered);
        let at = |ticks: i64| match sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        for i in 0..64i64 {
            assert_eq!(at(i * 10), i as f32 / 64.0, "keyframe {i}");
            if i < 63 {
                assert_eq!(at(i * 10 + 5), (i as f32 + 0.5) / 64.0, "mid {i}");
            }
        }
        // Wrap midpoint (63/64 back to 0) and looped spellings of a tick.
        assert_eq!(at(635), 63.0 / 128.0);
        assert_eq!(at(640 + 315), 31.5 / 64.0);
        assert_eq!(at(315 - 640), 31.5 / 64.0);

        // Duplicate end ticks are a step: at the shared tick the later
        // keyframe wins, one tick earlier the first segment still runs.
        let step = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [
                    {"ticks": 0, "value": 0.0},
                    {"ticks": 10, "value": 0.25},
                    {"ticks": 10, "value": 0.75},
                    {"ticks": 20, "value": 1.0}
                ]
            }}
        }))
        .unwrap();
        let step_sampler = step.tracks[0].sampler(step.period);
        let step_at = |ticks: i64| match step_sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        assert!((step_at(9) - 0.225).abs() < 1.0e-6);
        assert_eq!(step_at(10), 0.75);
        assert_eq!(step_at(20), 1.0);
        assert_eq!(step_at(100), 1.0);

        // An unvalidated period shorter than the keyframe span bakes
        // segments out of end-tick order; that sampler keeps the linear
        // scan's choice (the 0 -> 100 segment) instead of binary-searching
        // an unpartitioned slice.
        let span = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [
                    {"ticks": 0, "value": 0.0},
                    {"ticks": 100, "value": 1.0}
                ]
            }}
        }))
        .unwrap();
        let span_sampler = span.tracks[0].sampler(Some(10));
        assert!(!span_sampler.segments_ordered);
        let span_at = |ticks: i64| match span_sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        assert_eq!(span_at(0), 0.0);
        assert!((span_at(5) - 0.05).abs() < 1.0e-6);
        assert!((span_at(9) - 0.09).abs() < 1.0e-6);
    }

    #[test]
    fn short_track_scan_picks_the_same_segment_as_binary_search() {
        // 12 keyframes bake 13 segments, under the scan threshold: every
        // keyframe, midpoint, and the wrap segment must match the segment
        // `partition_point` would pick on a long track.
        let keyframes: Vec<serde_json::Value> = (0..12)
            .map(|i| {
                serde_json::json!({"ticks": i * 10, "value": f64::from(i) / 16.0})
            })
            .collect();
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 120,
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": keyframes
            }}
        }))
        .unwrap();
        let sampler = timeline.tracks[0].sampler(timeline.period);
        assert!(sampler.segments_ordered);
        assert_eq!(sampler.end_ticks.len(), 13);
        let at = |ticks: i64| match sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        for i in 0..12i64 {
            assert_eq!(at(i * 10), i as f32 / 16.0, "keyframe {i}");
            if i < 11 {
                assert_eq!(at(i * 10 + 5), (i as f32 + 0.5) / 16.0, "mid {i}");
            }
        }
        // Wrap midpoint (11/16 back to 0) and looped spellings of a tick.
        assert_eq!(at(115), 11.0 / 32.0);
        assert_eq!(at(120 + 55), 5.5 / 16.0);
        assert_eq!(at(55 - 120), 5.5 / 16.0);
    }

    #[test]
    fn baked_span_capacity_and_loop_fast_path_keep_exact_values() {
        // Baking reserves the exact segment count (pairs + two wraps when
        // looping, pairs alone otherwise, one for a lone keyframe).
        let timeline = day();
        let sampler = timeline.tracks[0].sampler(timeline.period);
        assert_eq!(sampler.segments.len(), 3);
        assert!(sampler.segments.capacity() >= 3);
        // The contiguous end ticks `sample` searches are exactly the baked
        // segments' ends: wrap into the first keyframe, the keyframe pair,
        // then the wrap out of the last (first + period).
        assert_eq!(sampler.end_ticks, [21062, 21905, 21062 + 24000]);
        assert_eq!(sampler.end_ticks.len(), sampler.segments.len());
        let unlooped = timeline.tracks[0].sampler(None);
        assert_eq!(unlooped.segments.len(), 1);
        assert!(unlooped.segments.capacity() >= 1);
        assert_eq!(unlooped.end_ticks, [21905]);
        // A lone keyframe bakes one constant segment ending at 0, and an
        // unvalidated short period keeps its out-of-order ends verbatim for
        // the linear-scan path.
        let lone = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 24000,
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [{"ticks": 100, "value": 0.5}]
            }}
        }))
        .unwrap();
        let lone_sampler = lone.tracks[0].sampler(lone.period);
        assert_eq!(lone_sampler.end_ticks, [0]);
        assert!(matches!(
            lone_sampler.sample(12345),
            Entry::Override(Value::Float(0.5))
        ));
        let span_sampler = timeline.tracks[0].sampler(Some(10));
        assert_eq!(span_sampler.end_ticks, [21062, 21905, 21062 + 10]);
        assert!(!span_sampler.segments_ordered);
        // In-period ticks take the no-division path; the boundaries around
        // it must agree with the floor-modulo spellings of the same tick.
        let at = |ticks: i64| match sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        assert_eq!(at(0), at(24000));
        assert_eq!(at(23999), at(-1));
        assert_eq!(at(23999), 0.002);
        assert_eq!(at(21500), at(21500 + 24000 * 1000));

        // The baked `span` is the same `f32` the per-sample subtraction and
        // conversion produced, even where the span rounds (i32::MAX as f32
        // is 2^31): alpha bits are unchanged.
        let wide = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [
                    {"ticks": 0, "value": 0.0},
                    {"ticks": i32::MAX, "value": 1.0}
                ]
            }}
        }))
        .unwrap();
        let wide_sampler = wide.tracks[0].sampler(wide.period);
        assert_eq!(wide_sampler.segments[0].span, i64::from(i32::MAX) as f32);
        let ticks = 123_456_789i64;
        let expected = ticks as f32 / (i64::from(i32::MAX) as f32);
        match wide_sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => assert_eq!(v.to_bits(), expected.to_bits()),
            other => panic!("sample: {other:?}"),
        }
    }

    #[test]
    fn three_keyframes_on_one_tick_are_rejected_wherever_they_sit() {
        let parse = |keyframes: serde_json::Value| {
            Timeline::parse(&serde_json::json!({
                "clock": "minecraft:overworld",
                "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                    "keyframes": keyframes
                }}
            }))
        };
        // A leading different tick used to hide the triple from the count.
        assert!(parse(serde_json::json!([
            {"ticks": 0, "value": 0.1}, {"ticks": 5, "value": 0.2},
            {"ticks": 5, "value": 0.3}, {"ticks": 5, "value": 0.4}
        ]))
        .is_err());
        // Two on one tick is the allowed step.
        assert!(parse(serde_json::json!([
            {"ticks": 0, "value": 0.1}, {"ticks": 5, "value": 0.2},
            {"ticks": 5, "value": 0.3}
        ]))
        .is_ok());
    }

    #[test]
    fn a_period_near_i32_max_wraps_without_overflowing_segment_ticks() {
        // `first + period` overflows i32 here; the wrap segment must still
        // sample (linear 10 -> 20, and the long wrap back to tick 10).
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": i32::MAX,
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [
                    {"ticks": 10, "value": 1.0},
                    {"ticks": 20, "value": 0.0}
                ]
            }}
        }))
        .unwrap();
        let sampler = timeline.tracks[0].sampler(timeline.period);
        let at = |ticks: i64| match sampler.sample(ticks) {
            Entry::Override(Value::Float(v)) => v,
            other => panic!("sample: {other:?}"),
        };
        assert_eq!(at(15), 0.5);
        assert_eq!(at(10), 1.0);
        assert_eq!(at(20), 0.0);
        // One tick before the loop restarts, the wrap segment has (in f32)
        // reached the first keyframe's value again.
        assert_eq!(at(i64::from(i32::MAX) - 1), 1.0);
    }

    #[test]
    fn a_non_positive_period_never_panics() {
        // Parse rejects it, but the pub fields / direct sampler call could
        // still hand one in; that used to panic on rem_euclid(0).
        let mut timeline = day();
        timeline.period = Some(0);
        assert_eq!(timeline.current_ticks(123), 123);
        assert_eq!(timeline.period_count(123), 0);
        for period in [Some(0), Some(-24000)] {
            let sampler = timeline.tracks[0].sampler(period);
            assert!(matches!(
                sampler.sample(21500),
                Entry::Override(Value::Float(1.0))
            ));
        }
    }

    #[test]
    fn non_object_tracks_and_time_markers_are_rejected_not_dropped() {
        for bad in [
            serde_json::json!({"clock": "minecraft:overworld", "tracks": []}),
            serde_json::json!({"clock": "minecraft:overworld", "tracks": "day"}),
            serde_json::json!({
                "clock": "minecraft:overworld", "period_ticks": 24000,
                "time_markers": [1000]
            }),
        ] {
            assert!(Timeline::parse(&bad).is_err(), "{bad}");
        }
        // Absent fields stay the codec defaults: no tracks, no markers.
        let bare = Timeline::parse(&serde_json::json!({"clock": "minecraft:overworld"}))
            .unwrap();
        assert!(bare.tracks.is_empty() && bare.time_markers.is_empty());
    }

    #[test]
    fn time_marker_ids_are_canonicalised_and_validated_as_identifiers() {
        // Every spelling of the same identifier is the same marker; stored
        // verbatim, `:dawn` used to be unreachable and `dawn` alongside
        // `minecraft:dawn` made two entries for one marker.
        for spelling in ["dawn", ":dawn", "minecraft:dawn"] {
            let timeline = Timeline::parse(&serde_json::json!({
                "clock": "minecraft:overworld",
                "time_markers": {spelling: 100}
            }))
            .unwrap();
            assert_eq!(
                timeline.time_markers.keys().collect::<Vec<_>>(),
                ["minecraft:dawn"],
                "{spelling}"
            );
            assert_eq!(timeline.time_marker("dawn"), Some(100), "{spelling}");
        }
        let dup = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "time_markers": {"dawn": 100, "minecraft:dawn": 200}
        }))
        .unwrap();
        assert_eq!(dup.time_markers.len(), 1);
        // A custom namespace stays its own marker, not a `minecraft:` one.
        let custom = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "time_markers": {"mypack:dawn": 100}
        }))
        .unwrap();
        assert_eq!(custom.time_marker("mypack:dawn"), Some(100));
        assert_eq!(custom.time_marker("dawn"), None);
        for bad in ["", "minecraft:", "Dawn!", "not a marker"] {
            assert!(
                Timeline::parse(&serde_json::json!({
                    "clock": "minecraft:overworld",
                    "time_markers": {bad: 100}
                }))
                .is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn easing_names_and_marker_lookups_canonicalise_the_empty_namespace() {
        for spelling in ["linear", ":linear", "minecraft:linear"] {
            let easing = Easing::parse(&serde_json::json!(spelling)).unwrap();
            assert_eq!(easing.apply(0.25), 0.25, "{spelling}");
        }
        for bad in ["mypack:linear", "minecraft:", "Linear!"] {
            assert!(Easing::parse(&serde_json::json!(bad)).is_err(), "{bad}");
        }
        assert_eq!(day().time_marker(":day"), Some(1000));
    }

    #[test]
    fn tick_fields_decode_as_codec_int_not_as_i64() {
        // `Codec.INT` through `JsonOps` is `Number.intValue`: decimal and
        // exponent literals truncate, integer literals wrap to the low 32
        // bits. `as_i64` + `i32::try_from` used to reject every spelling
        // below, so the timeline never reached `timeline_layer` at all.
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 24000.0,
            "time_markers": {"day": 1000.9, "noon": {"ticks": 6e3}},
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "ease": "constant",
                "keyframes": [
                    {"ticks": 21062.9, "value": 1.0},
                    {"ticks": 21905.0, "value": 0.002}
                ]
            }}
        }))
        .unwrap();
        assert_eq!(timeline.period, Some(24000));
        assert_eq!(timeline.time_marker("day"), Some(1000));
        assert_eq!(timeline.time_marker("noon"), Some(6000));
        assert_eq!(timeline.tracks[0].keyframes[0].0, 21062);
        let sampler = timeline.tracks[0].sampler(timeline.period);
        assert!(matches!(
            sampler.sample(21500),
            Entry::Override(Value::Float(1.0))
        ));
        // Integer literals past i32 wrap: 2^32 + 24000 is period 24000.
        let wrapped = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "period_ticks": 4294991296i64,
            "time_markers": {"day": 4294968296i64},
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [{"ticks": 4294988358i64, "value": 1.0}]
            }}
        }))
        .unwrap();
        assert_eq!(wrapped.period, Some(24000));
        assert_eq!(wrapped.time_marker("day"), Some(1000));
        assert_eq!(wrapped.tracks[0].keyframes[0].0, 21062);
        // Decimal literals past i32 saturate instead of wrapping.
        let saturated = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "time_markers": {"day": 1e300},
            "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                "keyframes": [{"ticks": 3000000000.0, "value": 1.0}]
            }}
        }))
        .unwrap();
        assert_eq!(saturated.time_marker("day"), Some(i32::MAX));
        assert_eq!(saturated.tracks[0].keyframes[0].0, i32::MAX);
        // The range checks still run on the decoded int.
        for bad in [
            serde_json::json!({"clock": "minecraft:overworld", "period_ticks": 0.5}),
            serde_json::json!({
                "clock": "minecraft:overworld",
                "time_markers": {"day": -2.0}
            }),
            serde_json::json!({
                "clock": "minecraft:overworld",
                "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                    "keyframes": [{"ticks": -1.5, "value": 1.0}]
                }}
            }),
            serde_json::json!({
                "clock": "minecraft:overworld",
                "tracks": {"minecraft:gameplay/turtle_egg_hatch_chance": {
                    "keyframes": [{"ticks": "21062", "value": 1.0}]
                }}
            }),
        ] {
            assert!(Timeline::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn one_attribute_spelled_two_ways_is_one_track_not_two_layers() {
        // The map key is the attribute identifier, so the two spellings are
        // one entry; two tracks would apply an `add` modifier twice.
        let timeline = Timeline::parse(&serde_json::json!({
            "clock": "minecraft:overworld",
            "tracks": {
                "gameplay/turtle_egg_hatch_chance": {
                    "modifier": "add",
                    "keyframes": [{"ticks": 0, "value": 0.1}]
                },
                "minecraft:gameplay/turtle_egg_hatch_chance": {
                    "modifier": "add",
                    "keyframes": [{"ticks": 0, "value": 0.2}]
                }
            }
        }))
        .unwrap();
        assert_eq!(timeline.tracks.len(), 1);
    }
}
