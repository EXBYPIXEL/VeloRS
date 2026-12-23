//! live48: Bedrock boundary wrappers over vendored Horizon
//! worldgen. Mounted ≠ live: a module counts as wired only when a
//! production caller in worldgen/features/dimensions/density/
//! biome_params consumes it and the local duplicate is deleted
//! (docs/LIVE48_INTEGRATOR_QUEUE.md). `generator` IS declared
//! (lane group C): it is a mounted tripwire whose verdict the
//! live pipeline checks in `worldgen::generate_chunk_options`;
//! mounting it does NOT wire the vendored Java `OverworldGenerator`
//! (still blocked, see its header). `long_set` IS declared
//! (lane group D): its §4.2 visibility blocker was cleared at
//! the owner by the narrow vendored re-export
//! `long_set_iteration_order`, the copied algorithm was deleted
//! in favour of delegation, and `generator_structures::
//! references` is its caller in source (still not live
//! generation: that module's B1/B2/B3 blockers stand).

// مرحلهٔ A — برگ‌های بدون وابستگی crate:: (فقط horizon_* + std)
pub mod decoration;
pub mod delta;
pub mod end_gateway;
pub mod end_podium;
pub mod end_spike;
pub mod feature_region; // index authority live (worldgen/dimensions); resident region compiled-not-live: bridge inputs ندارد (§4.5)
pub mod fluid_predicate;
pub mod long_set;       // delegation به re-export باریک vendored؛ caller: generator_structures::references (هنوز live generation نیست)
pub mod router;
pub mod settings;
pub mod underwater_magma;
pub mod weighted;
pub mod rule_test;      // † بعد از اسنپ‌شات صف فرود آمد
pub mod material_stage; // †

// مرحلهٔ B — بنیان بایوم/چگالی (وابسته به biome_params/vanilla_noise)
pub mod biome;
pub mod biome_predicate;
pub mod biome_source;
pub mod spawn_finder;
pub mod terrain;        // †

// مرحلهٔ C — بدنه‌های فیچر (از دیسپچر features.rs می‌گذرند)
pub(crate) mod bamboo;
pub(crate) mod block_blob;
pub(crate) mod block_column;
pub(crate) mod block_pile;
pub(crate) mod blue_ice;
pub mod disk;
pub mod material_extensions;
pub mod replace_blobs;
pub mod root_system;
pub mod sculk;
pub mod simple_block;
pub mod tree;
pub mod vines;
pub mod bonus_chest;    // †
pub mod iceberg;        // †
pub mod projected;      // †
pub mod snow_freeze;    // †
pub mod speleothem;     // †
pub mod spike;          // †
pub mod spring;         // †
pub mod vegetation;     // †
pub mod dripstone;      // †

// مرحلهٔ D — زمان‌بندی و کارور (وابسته به worldgen/features زنده)
pub mod cave;
pub mod feature_sort;
pub mod generator_decoration; // فقط Route A (§4.3)
pub mod carving;              // †
pub mod generator_structures; // †
pub mod generator; // tripwire only: verdict checked by worldgen, OverworldGenerator NOT wired
pub mod live; // bundle+bridge probe wired in server Game::new; NOT live: no bundle/adapter, local growers kept
