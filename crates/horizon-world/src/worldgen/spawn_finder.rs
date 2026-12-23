//! NoiseSpawnFinder: where a new world's spawn search starts.
//!
//! NoiseBasedChunkGenerator.getOrigin samples the noise settings'
//! `spawn_target` points (SpawnTargetPoint) around the world origin and keeps
//! the block whose climate fits them best, biased towards 0 0. The world spawn
//! search (MinecraftServer.setInitialSpawn) then spirals out from its chunk.
use super::climate::{Parameter, quantize};
use horizon_core::density::{DensitySampler, SampleError, SamplerContext};
use horizon_core::geometry::trig;
use std::sync::Arc;

const MAX_RADIUS: f32 = 2048.0;
/// `getSpawnPositionAndFitness` scales target fitness by 2048^2 so the
/// squared distance to 0 0 only breaks ties.
const FITNESS_SCALE: i64 = 2048 * 2048;
/// Bounds under which pruning below cannot change any decision: spawn
/// intervals decode within [-2, 2] (quantized +-20_000, the climate codec's
/// bound) and a climate sample beyond +-2.5 (quantized +-25_000) is not
/// a climate field. Inside them every distance is at most 45_000, so with
/// at most `MAX_PARAMETERS` parameters a target's summed squared distances
/// are at most 1024 * 45_000^2 = 2_073_600_000_000: non-negative, only
/// growing as parameters are added, and still below `i64::MAX` after
/// `fitness` scales them by `FITNESS_SCALE` (8_697_308_774_400_000_000,
/// with the search columns' distance bias far inside the headroom), so
/// the scaled fitness cannot wrap negative past a pruning ceiling.
/// Outside them pruning switches off and every target is summed in
/// full, wrapping like vanilla: an extreme interval disables it from
/// the start, and at any column that is sampled at all every density
/// the targets name is sampled before a pruning decision stands, so an
/// extreme sample there disables it whatever order the parameters and
/// targets are written in. Only a column skipped on its distance bias
/// alone still relies on the sample bound.
const PARAMETER_LIMIT: i64 = 20_000;
const SAMPLE_LIMIT: i64 = 25_000;
const MAX_PARAMETERS: usize = 1024;

/// Quantized values already sampled at one candidate column, keyed by the
/// density `Arc`'s data pointer: the compiler hands every target naming
/// one density the same `Arc`, and the targets outlive the search, so
/// pointer identity is object identity without an atomic refcount bump
/// per density per column. Cleared per column; the allocation is reused
/// for the whole search instead of one `Vec` per candidate column.
type SampledCache = Vec<(*const (), i64)>;

/// One `spawn_target` entry: climate intervals over named density functions.
#[derive(Clone, Debug)]
pub struct SpawnTargetPoint {
    pub parameters: Vec<(Arc<dyn DensitySampler>, Parameter)>,
}
impl SpawnTargetPoint {
    /// SpawnTargetPoint.sampleFitness: the summed squared distances of the
    /// quantized samples to their intervals.
    pub fn sample_fitness(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<i64, SampleError> {
        // The public entry is the exact vanilla sum: no ceiling, no
        // pruning, and each parameter occurrence sampled as written.
        // The shared sample cache only pays off when several targets
        // are scored at one column (`fitness`); for a single target
        // it cost a fresh `Vec` allocation plus a pointer scan and
        // push per parameter on every call, for densities a target
        // point names once each.
        let mut fitness = 0i64;
        for (function, parameter) in &self.parameters {
            let value = quantize(function.sample_value(context, position)?);
            let distance = parameter.distance(value);
            fitness = fitness.wrapping_add(distance.wrapping_mul(distance));
        }
        Ok(fitness)
    }

    /// `sample_fitness` reusing `sampled`, the quantized values already taken
    /// at `position` in this candidate evaluation. Spawn target points name
    /// the same density functions (continentalness, erosion, ...), and the
    /// compiler hands every point the same `Arc` for one name, so without
    /// this each candidate column re-samples every shared field once per
    /// target point instead of once per column. Reuse is by `Arc` identity
    /// at one fixed position, so the summed fitness is unchanged.
    /// With `bounded` set, stops summing as soon as the partial sum
    /// reaches `ceiling`: the remaining squared distances are
    /// non-negative inside the bounds above, so this target can no
    /// longer beat the ceiling and its exact total cannot change the
    /// caller's minimum. The remaining densities are still sampled
    /// (into the shared cache) before that decision stands: an extreme
    /// value among them would make the exact sum wrap like vanilla and
    /// could beat the ceiling after all, so observing one clears
    /// `bounded`, disabling pruning from then on, and this target is
    /// summed in full instead.
    fn sample_fitness_sampled(
        &self,
        context: &mut SamplerContext,
        position: [i32; 3],
        sampled: &mut SampledCache,
        ceiling: i64,
        bounded: &mut bool,
    ) -> Result<i64, SampleError> {
        let mut fitness = 0i64;
        for (index, (function, parameter)) in self.parameters.iter().enumerate() {
            let value = sampled_value(context, position, sampled, function, index)?;
            if *bounded && value.unsigned_abs() > SAMPLE_LIMIT as u64 {
                *bounded = false;
            }
            let distance = parameter.distance(value);
            fitness = fitness.wrapping_add(distance.wrapping_mul(distance));
            if *bounded && fitness >= ceiling {
                if parameters_bounded(
                    context,
                    position,
                    sampled,
                    &self.parameters[index + 1..],
                    index + 1,
                )? {
                    return Ok(fitness);
                }
                *bounded = false;
            }
        }
        Ok(fitness)
    }
}

/// The quantized value of `function` at `position`, reusing the column's
/// cache so one density is sampled once per candidate column however
/// many targets name it. `hint` is the parameter's index within its
/// target: targets name the shared densities in the same order, and the
/// first target fills the cache in that order, so the hinted slot is
/// usually this density and the lookup is one pointer comparison
/// instead of a scan over every density sampled at the column, once
/// per parameter per target. The slot is only trusted when its pointer
/// matches; a target naming densities in another order (or repeating
/// one) falls back to the scan, so the value returned is unchanged.
fn sampled_value(
    context: &mut SamplerContext,
    position: [i32; 3],
    sampled: &mut SampledCache,
    function: &Arc<dyn DensitySampler>,
    hint: usize,
) -> Result<i64, SampleError> {
    let key = Arc::as_ptr(function) as *const ();
    if let Some((seen, value)) = sampled.get(hint) {
        if *seen == key {
            return Ok(*value);
        }
    }
    if let Some((_, value)) = sampled.iter().find(|(seen, _)| *seen == key) {
        return Ok(*value);
    }
    let value = quantize(function.sample_value(context, position)?);
    sampled.push((key, value));
    Ok(value)
}

/// Whether every density in `parameters` stays inside the sample bound
/// at `position`, sampling (and caching for the other targets) the ones
/// not sampled there yet. A pruning decision may only stand once this
/// is known: an extreme sample makes the exact fitness wrap like
/// vanilla, which no partial sum can rule out.
fn parameters_bounded(
    context: &mut SamplerContext,
    position: [i32; 3],
    sampled: &mut SampledCache,
    parameters: &[(Arc<dyn DensitySampler>, Parameter)],
    first_hint: usize,
) -> Result<bool, SampleError> {
    for (offset, (function, _)) in parameters.iter().enumerate() {
        if sampled_value(context, position, sampled, function, first_hint + offset)?
            .unsigned_abs()
            > SAMPLE_LIMIT as u64
        {
            return Ok(false);
        }
    }
    Ok(true)
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    x: i32,
    z: i32,
    fitness: i64,
}

/// NoiseSpawnFinder.findSpawnPosition: the best block column (x, z) of a
/// coarse then a fine radial search around the best of the two.
pub fn find_spawn_position(
    targets: &[SpawnTargetPoint],
    context: &mut SamplerContext,
) -> Result<[i32; 2], SampleError> {
    let mut sampled = SampledCache::new();
    let mut bounded = targets.iter().all(|target| {
        target.parameters.len() <= MAX_PARAMETERS
            && target.parameters.iter().all(|(_, parameter)| {
                parameter.min.unsigned_abs() <= PARAMETER_LIMIT as u64
                    && parameter.max.unsigned_abs() <= PARAMETER_LIMIT as u64
            })
    });
    let mut best = fitness(targets, context, 0, 0, None, &mut sampled, &mut bounded)?
        .expect("the origin column is never pruned");
    radial_search(
        targets,
        context,
        &mut best,
        MAX_RADIUS,
        512.0,
        &mut sampled,
        &mut bounded,
    )?;
    radial_search(
        targets,
        context,
        &mut best,
        512.0,
        32.0,
        &mut sampled,
        &mut bounded,
    )?;
    Ok([best.x, best.z])
}

/// NoiseSpawnFinder.radialSearch: rings `increment` apart around the best
/// position so far, sampled every `increment` blocks along each ring.
fn radial_search(
    targets: &[SpawnTargetPoint],
    context: &mut SamplerContext,
    best: &mut Candidate,
    max_radius: f32,
    increment: f32,
    sampled: &mut SampledCache,
    bounded: &mut bool,
) -> Result<(), SampleError> {
    // Inside the bounds a candidate's fitness is a non-negative target
    // fitness scaled plus a non-negative distance bias, so a best
    // fitness of zero (an exact fit at 0 0) cannot be beaten: every
    // ring candidate would be pruned on its bias alone, and walking
    // both radial searches only to prune them is wasted work. Outside
    // the bounds an extreme sample can still wrap below zero, so the
    // search continues there.
    if *bounded && best.fitness == 0 {
        return Ok(());
    }
    let mut angle = 0f32;
    let mut radius = increment;
    // The angle step only changes with the radius, once per ring;
    // dividing for every candidate on the ring was pure loop overhead,
    // most of it on bias-pruned columns that are never sampled. The
    // step value is identical, so the angle sequence, and with it
    // every candidate column, is unchanged.
    let mut step = increment / radius;
    let (origin_x, origin_z) = (best.x, best.z);
    while radius <= max_radius {
        let [dx, dz] = ring_offset(angle, radius);
        let x = origin_x.wrapping_add(dx);
        let z = origin_z.wrapping_add(dz);
        // A candidate only wins below the current best fitness; inside
        // the bounds that is a hard ceiling `fitness` prunes against.
        let limit = if *bounded && best.fitness >= 0 {
            Some(best.fitness)
        } else {
            None
        };
        if let Some(candidate) = fitness(targets, context, x, z, limit, sampled, bounded)? {
            if candidate.fitness < best.fitness {
                *best = candidate;
            }
        }
        angle += step;
        if f64::from(angle) > std::f64::consts::PI * 2.0 {
            angle = 0.0;
            radius += increment;
            step = increment / radius;
        }
    }
    Ok(())
}

/// Vanilla radialSearch offsets use `Mth.sin`/`Mth.cos` (the quantized
/// sine table) in float precision, not `Math.sin`: at radius 2048 the
/// table and StrictMath already truncate to different columns.
fn ring_offset(angle: f32, radius: f32) -> [i32; 2] {
    [
        (trig::sin(f64::from(angle)) * radius) as i32,
        (trig::cos(f64::from(angle)) * radius) as i32,
    ]
}

/// NoiseSpawnFinder.getSpawnPositionAndFitness: the best target's fitness at
/// the column's quart corner, scaled so the squared distance to 0 0 only
/// breaks ties between equally fitting columns.
/// `limit` is the fitness a candidate must stay below to win. Inside the
/// bounds the target fitness is non-negative, so a column whose distance
/// bias alone reaches `limit` cannot win and is not sampled at all
/// (`None`); otherwise the limit caps the target fitness worth computing
/// exactly, and each target is pruned against the better of that cap and
/// the best target so far. Most fine-search columns die on the bias once
/// a fitting column near 0 0 is known.
fn fitness(
    targets: &[SpawnTargetPoint],
    context: &mut SamplerContext,
    x: i32,
    z: i32,
    limit: Option<i64>,
    sampled: &mut SampledCache,
    bounded: &mut bool,
) -> Result<Option<Candidate>, SampleError> {
    let bias = i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z);
    if let Some(limit) = limit {
        if bias >= limit {
            return Ok(None);
        }
    }
    // Winning needs target * FITNESS_SCALE + bias < limit, i.e. the
    // target fitness below this ceiling; `bias < limit` keeps it >= 1.
    let limit_ceiling = match limit {
        Some(limit) => (limit - bias - 1) / FITNESS_SCALE + 1,
        None => i64::MAX,
    };
    let quart = [(x >> 2) << 2, 0, (z >> 2) << 2];
    let mut best = i64::MAX;
    // One shared sample cache for this column only: every target is scored
    // at the same quart corner, so a density named by several targets is
    // sampled once here, never carried to the next candidate column.
    sampled.clear();
    for (index, target) in targets.iter().enumerate() {
        if *bounded && best == 0 {
            // An exact fit cannot be beaten inside the bounds, but a
            // later target sampling an extreme value would wrap below
            // zero like vanilla: only stop once every density the
            // remaining targets name is known to stay inside them.
            let mut remaining_bounded = true;
            for remaining in &targets[index..] {
                if !parameters_bounded(context, quart, sampled, &remaining.parameters, 0)? {
                    remaining_bounded = false;
                    break;
                }
            }
            if remaining_bounded {
                break;
            }
            *bounded = false;
        }
        let ceiling = best.min(limit_ceiling);
        best = best.min(target.sample_fitness_sampled(
            context,
            quart,
            sampled,
            ceiling,
            bounded,
        )?);
    }
    Ok(Some(Candidate {
        x,
        z,
        fitness: best.wrapping_mul(FITNESS_SCALE).wrapping_add(bias),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Gradient;
    impl DensitySampler for Gradient {
        fn sample_value(&self, _: &mut SamplerContext, p: [i32; 3]) -> Result<f32, SampleError> {
            Ok(p[0] as f32 / 1000.0)
        }
    }

    #[test]
    fn the_closest_fitting_column_wins() {
        // x / 1000 must reach 0.1: every column from x = 100 on fits equally,
        // so the distance bias picks the fitting column nearest to 0 0.
        let targets = [SpawnTargetPoint {
            parameters: vec![(Arc::new(Gradient), Parameter::new(1000, 10_000))],
        }];
        let [x, z] = find_spawn_position(&targets, &mut SamplerContext::default()).unwrap();
        assert!(x >= 100, "{x} {z}");
        assert!(x * x + z * z < 160 * 160, "{x} {z}");
    }

    #[derive(Debug)]
    struct Counting {
        samples: std::sync::atomic::AtomicUsize,
    }
    impl DensitySampler for Counting {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            self.samples
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(0.25)
        }
    }

    #[test]
    fn a_density_shared_by_targets_is_sampled_once_per_column() {
        // Both target points name the same density (the same `Arc`, as the
        // compiler returns for one name): scoring one candidate column must
        // sample it once, not once per target, and the fitness must stay
        // the best target's: 0.25 quantizes to 2500, inside the second
        // target's interval, so only the 8^2 + 8^2 distance bias remains.
        let shared = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        let targets = [
            SpawnTargetPoint {
                parameters: vec![(
                    shared.clone() as Arc<dyn DensitySampler>,
                    Parameter::new(0, 0),
                )],
            },
            SpawnTargetPoint {
                parameters: vec![(
                    shared.clone() as Arc<dyn DensitySampler>,
                    Parameter::new(2500, 2500),
                )],
            },
        ];
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            8,
            -8,
            None,
            &mut Vec::new(),
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(candidate.fitness, 128);
        assert_eq!(
            shared.samples.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
    }

    fn counting_targets() -> (Arc<Counting>, [SpawnTargetPoint; 1]) {
        let shared = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        let targets = [SpawnTargetPoint {
            parameters: vec![(
                shared.clone() as Arc<dyn DensitySampler>,
                Parameter::new(2500, 2500),
            )],
        }];
        (shared, targets)
    }

    #[test]
    fn sample_fitness_sums_each_occurrence_without_a_cache() {
        // The public single-target entry is the exact vanilla sum:
        // 0.25 quantizes to 2500, so the first occurrence misses its
        // interval by 2500 and the second fits exactly. Each
        // occurrence is sampled as written (no shared-cache dedupe
        // on this path), and the total is still the exact sum.
        let shared = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        let target = SpawnTargetPoint {
            parameters: vec![
                (
                    shared.clone() as Arc<dyn DensitySampler>,
                    Parameter::new(0, 0),
                ),
                (
                    shared.clone() as Arc<dyn DensitySampler>,
                    Parameter::new(2500, 2500),
                ),
            ],
        };
        let fitness = target
            .sample_fitness(&mut SamplerContext::default(), [0, 0, 0])
            .unwrap();
        assert_eq!(fitness, 2500 * 2500);
        assert_eq!(shared.samples.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    #[test]
    fn a_column_whose_bias_cannot_win_is_not_sampled() {
        // The target fits exactly (0.25 -> 2500), so at 8 -8 the candidate
        // fitness would be the 128 bias alone: a limit of 128 cannot be
        // beaten and the column must not be sampled; 129 can, and is.
        let (shared, targets) = counting_targets();
        let pruned = fitness(
            &targets,
            &mut SamplerContext::default(),
            8,
            -8,
            Some(128),
            &mut Vec::new(),
            &mut true,
        )
        .unwrap();
        assert!(pruned.is_none());
        assert_eq!(shared.samples.load(std::sync::atomic::Ordering::Relaxed), 0);
        let kept = fitness(
            &targets,
            &mut SamplerContext::default(),
            8,
            -8,
            Some(129),
            &mut Vec::new(),
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(kept.fitness, 128);
        assert_eq!(shared.samples.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn a_target_that_cannot_beat_the_best_still_loses() {
        // First target: distance 100, fitness 10_000. Second target's first
        // parameter alone is 2500^2, past that ceiling, so it is not summed
        // further and the winner stays 10_000. Its second density is still
        // sampled once, into the cache, to prove it stays inside the
        // sample bound before the pruning decision stands.
        let first = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        let second = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        // 0.25 quantizes to 2500: the first target misses by 100.
        let targets = [
            SpawnTargetPoint {
                parameters: vec![(
                    first.clone() as Arc<dyn DensitySampler>,
                    Parameter::new(2600, 2600),
                )],
            },
            SpawnTargetPoint {
                parameters: vec![
                    (first.clone() as Arc<dyn DensitySampler>, Parameter::new(0, 0)),
                    (
                        second.clone() as Arc<dyn DensitySampler>,
                        Parameter::new(2500, 2500),
                    ),
                ],
            },
        ];
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            None,
            &mut Vec::new(),
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(candidate.fitness, 10_000 * FITNESS_SCALE);
        assert_eq!(first.samples.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(second.samples.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn the_reused_sample_cache_does_not_leak_across_columns() {
        // One cache buffer for both columns: x = 0 samples the gradient at
        // 0, x = 200 must sample again (0.2 -> 2000, an exact fit), not
        // reuse the first column's value.
        let targets = [SpawnTargetPoint {
            parameters: vec![(Arc::new(Gradient), Parameter::new(2000, 2000))],
        }];
        let mut sampled = Vec::new();
        let origin = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            None,
            &mut sampled,
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(origin.fitness, 2000 * 2000 * FITNESS_SCALE);
        let shifted = fitness(
            &targets,
            &mut SamplerContext::default(),
            200,
            0,
            None,
            &mut sampled,
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(shifted.fitness, 200 * 200);
    }

    #[derive(Debug)]
    struct Extreme;
    impl DensitySampler for Extreme {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            Ok(60.0)
        }
    }

    #[test]
    fn an_extreme_sample_disables_pruning_before_fitness_can_wrap() {
        // 60.0 quantizes to 600_000. Seven parameters at that distance sum
        // to 7 * 600_000^2, whose scaled fitness wraps negative in i64, so
        // under the exact (wrapping) sum this column beats a limit of 1.
        // Pruning must switch off when the extreme sample is observed
        // instead of stopping at the first parameter's partial sum, whose
        // scaled fitness is positive and would wrongly lose.
        let shared: Arc<dyn DensitySampler> = Arc::new(Extreme);
        let targets = [SpawnTargetPoint {
            parameters: (0..7)
                .map(|_| (shared.clone(), Parameter::new(0, 0)))
                .collect(),
        }];
        let mut bounded = true;
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            Some(1),
            &mut Vec::new(),
            &mut bounded,
        )
        .unwrap()
        .unwrap();
        assert!(!bounded);
        assert_eq!(
            candidate.fitness,
            (7 * 600_000i64 * 600_000).wrapping_mul(FITNESS_SCALE)
        );
        assert!(candidate.fitness < 1);
    }

    #[test]
    fn an_extreme_parameter_after_the_prune_point_still_disables_pruning() {
        // Same wrapping sum as above, but the extreme parameters come
        // after a first parameter whose 2500^2 alone already reaches the
        // ceiling a limit of 1 allows: pruning there must not stand
        // until the remaining densities are known to stay inside the
        // sample bound, or the exact fitness, which wraps negative and
        // beats the limit, is missed and `bounded` wrongly stays on.
        let first: Arc<dyn DensitySampler> = Arc::new(Counting {
            samples: std::sync::atomic::AtomicUsize::new(0),
        });
        let extreme: Arc<dyn DensitySampler> = Arc::new(Extreme);
        let mut parameters = vec![(first, Parameter::new(0, 0))];
        parameters.extend((0..7).map(|_| (extreme.clone(), Parameter::new(0, 0))));
        let targets = [SpawnTargetPoint { parameters }];
        let mut bounded = true;
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            Some(1),
            &mut Vec::new(),
            &mut bounded,
        )
        .unwrap()
        .unwrap();
        assert!(!bounded);
        assert_eq!(
            candidate.fitness,
            (2500i64 * 2500 + 7 * 600_000i64 * 600_000).wrapping_mul(FITNESS_SCALE)
        );
        assert!(candidate.fitness < 1);
    }

    #[derive(Debug)]
    struct Huge;
    impl DensitySampler for Huge {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            Ok(400_000.0)
        }
    }

    #[test]
    fn an_extreme_target_after_an_exact_fit_still_disables_pruning() {
        // The first target fits exactly, so inside the bounds no later
        // target could beat it. The second target's sample quantizes to
        // 4_000_000_000, whose square wraps negative, so the exact
        // minimum is below zero: stopping at the exact fit without
        // sampling the remaining densities would miss it.
        let targets = [
            SpawnTargetPoint {
                parameters: vec![(
                    Arc::new(Counting {
                        samples: std::sync::atomic::AtomicUsize::new(0),
                    }) as Arc<dyn DensitySampler>,
                    Parameter::new(2500, 2500),
                )],
            },
            SpawnTargetPoint {
                parameters: vec![(Arc::new(Huge), Parameter::new(0, 0))],
            },
        ];
        let mut bounded = true;
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            None,
            &mut Vec::new(),
            &mut bounded,
        )
        .unwrap()
        .unwrap();
        assert!(!bounded);
        assert_eq!(
            candidate.fitness,
            4_000_000_000i64
                .wrapping_mul(4_000_000_000)
                .wrapping_mul(FITNESS_SCALE)
        );
        assert!(candidate.fitness < 0);
    }

    #[derive(Debug)]
    struct Fixed {
        value: f32,
        samples: std::sync::atomic::AtomicUsize,
    }
    impl DensitySampler for Fixed {
        fn sample_value(&self, _: &mut SamplerContext, _: [i32; 3]) -> Result<f32, SampleError> {
            self.samples
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(self.value)
        }
    }

    #[test]
    fn a_shuffled_target_reads_its_own_cached_values_not_the_hinted_slot() {
        // A, B, C quantize to 1000, 2000, 3000. The first target fills
        // the column cache in A B C order; the second names them C A B,
        // so every hinted slot holds a different density. It must fall
        // back to the scan and still fit exactly, sampling nothing
        // twice: trusting the hinted slot would score it against the
        // wrong values and the first target's 3 * 100^2 would win.
        let fixed = |value: f32| {
            Arc::new(Fixed {
                value,
                samples: std::sync::atomic::AtomicUsize::new(0),
            })
        };
        let (a, b, c) = (fixed(0.1), fixed(0.2), fixed(0.3));
        let arc = |density: &Arc<Fixed>| density.clone() as Arc<dyn DensitySampler>;
        let targets = [
            SpawnTargetPoint {
                parameters: vec![
                    (arc(&a), Parameter::new(1100, 1100)),
                    (arc(&b), Parameter::new(2100, 2100)),
                    (arc(&c), Parameter::new(3100, 3100)),
                ],
            },
            SpawnTargetPoint {
                parameters: vec![
                    (arc(&c), Parameter::new(3000, 3000)),
                    (arc(&a), Parameter::new(1000, 1000)),
                    (arc(&b), Parameter::new(2000, 2000)),
                ],
            },
        ];
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            None,
            &mut Vec::new(),
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(candidate.fitness, 0);
        for density in [&a, &b, &c] {
            assert_eq!(
                density.samples.load(std::sync::atomic::Ordering::Relaxed),
                1
            );
        }

        // The same shuffled order behind a prune point: the second
        // target's first parameter alone (1000^2) passes the first
        // target's 10^2 ceiling, so its remaining C B parameters are
        // only checked for the sample bound, through hinted slots
        // holding B and C. The pruned target still loses and nothing
        // is sampled twice at this column either.
        let targets = [
            SpawnTargetPoint {
                parameters: vec![
                    (arc(&a), Parameter::new(1010, 1010)),
                    (arc(&b), Parameter::new(2000, 2000)),
                    (arc(&c), Parameter::new(3000, 3000)),
                ],
            },
            SpawnTargetPoint {
                parameters: vec![
                    (arc(&a), Parameter::new(0, 0)),
                    (arc(&c), Parameter::new(3000, 3000)),
                    (arc(&b), Parameter::new(2000, 2000)),
                ],
            },
        ];
        let candidate = fitness(
            &targets,
            &mut SamplerContext::default(),
            0,
            0,
            None,
            &mut Vec::new(),
            &mut true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(candidate.fitness, 100 * FITNESS_SCALE);
        for density in [&a, &b, &c] {
            assert_eq!(
                density.samples.load(std::sync::atomic::Ordering::Relaxed),
                2
            );
        }
    }

    #[test]
    fn an_exact_fit_at_the_origin_ends_the_search() {
        // 0.25 quantizes to 2500, an exact fit at the origin: fitness
        // zero cannot be beaten inside the bounds (the target fitness
        // and the distance bias are both non-negative), so neither
        // radial search may sample another column.
        let (shared, targets) = counting_targets();
        let position = find_spawn_position(&targets, &mut SamplerContext::default()).unwrap();
        assert_eq!(position, [0, 0]);
        assert_eq!(shared.samples.load(std::sync::atomic::Ordering::Relaxed), 1);
        let mut best = Candidate {
            x: 0,
            z: 0,
            fitness: 0,
        };
        radial_search(
            &targets,
            &mut SamplerContext::default(),
            &mut best,
            MAX_RADIUS,
            512.0,
            &mut Vec::new(),
            &mut true,
        )
        .unwrap();
        assert_eq!([best.x, best.z, best.fitness as i32], [0, 0, 0]);
        assert_eq!(shared.samples.load(std::sync::atomic::Ordering::Relaxed), 1);

        // Outside the bounds the early exit must not fire: an extreme
        // sample wraps below zero and still beats an exact-fit best.
        let targets = [SpawnTargetPoint {
            parameters: vec![(Arc::new(Huge), Parameter::new(0, 0))],
        }];
        radial_search(
            &targets,
            &mut SamplerContext::default(),
            &mut best,
            512.0,
            512.0,
            &mut Vec::new(),
            &mut false,
        )
        .unwrap();
        assert!(best.fitness < 0, "{}", best.fitness);
        assert_ne!([best.x, best.z], [0, 0]);
    }

    #[test]
    fn ring_offsets_use_the_vanilla_sine_table() {
        // StrictMath would give z = 77 and x = -1040 for these rings.
        assert_eq!(ring_offset(0.0, 512.0), [0, 512]);
        assert_eq!(ring_offset(4.75, 2048.0)[1], 76);
        assert_eq!(ring_offset(5.75, 2048.0)[0], -1041);
    }
}
