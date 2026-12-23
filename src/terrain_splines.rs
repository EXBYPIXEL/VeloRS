//! Vanilla terrain-shaper spline tables (offset/factor/jaggedness):
//! OFFSET 53 nodes/253 points, FACTOR 49/134, JAGGEDNESS 16/43.
//! The const asserts below the tables lock all of that plus the
//! tree shape: root 0 unreferenced, every other node referenced
//! exactly once (child refs = nodes-1), every node reachable from
//! the root, coordinate indices < 4, >= 2 points per node,
//! locations strictly increasing, all numbers finite, and the
//! dummy `value` of a child point exactly 0.0 (see below).
//!
//! Provenance, honestly: the values are a transcription of
//! Mojang's published datapack spline JSON, but no datapack
//! source, version pin, hash, or generator script is checked in,
//! so that provenance CANNOT be re-verified from this tree
//! (`NOTICE.md` classifies this file the same way: datapack
//! values, no Horizon code copied — evaluation below delegates
//! to vendored Horizon, it does not copy it). Treat the tables
//! as checked-in data: any value edit is a data change needing
//! an external datapack diff plus a golden-value update, and
//! the const asserts only prove internal shape, never that a
//! number matches vanilla.
//! Node: (coordinate index, points[(location, derivative, value, child_node|-1)])
//! Coordinates: 0=continents 1=erosion 2=ridges 3=ridges_folded.
//! A point with `child_node >= 0` takes its value from that child
//! spline; its own `value` field is ignored by both encodings
//! and is kept 0.0 in the tables (const-asserted). Only a leaf
//! point (`child_node == -1`) uses `value`, as a constant.
//!
//! Evaluation is a DIRECT Horizon call: each table is converted
//! once into Horizon's `CubicSpline` and compiled into its
//! `SplineSampler` (`horizon_core::density`, vendored Horizon,
//! LGPL-3.0-or-later; attribution in NOTICE.md), then sampled per
//! climate coordinate set. No local Hermite reimplementation
//! remains. Honest wiring state (grep across `src/`,
//! re-checked 2026-12-16 after the density lane's swap):
//! `density.rs` folds `*_CONST` in at its three
//! offset/factor/jaggedness sites and encodes those sites with
//! [`spline_json`] directly — its former local `d_spline`
//! workaround encoder is deleted — so the tables, constants,
//! and [`spline_json`] are live through the JSON path. The
//! `eval_*`/`SplineSampler` path still has no production
//! caller: `density.rs` imports `eval_spline_f32` under
//! `#[cfg(test)]` only (no re-export), and only its tests (and
//! this file's) call any `eval_*`; `eval_offset`/
//! `eval_factor`/`eval_jaggedness`/`horizon_spline` have no
//! caller outside this file at all. `eval_*` is the reference
//! encoding the drift guard checks the JSON against, not a live
//! worldgen fallback height; deleting it would break the guard,
//! wiring it into worldgen would double-evaluate the splines.
//!
//! Dual encoding: the density graph also needs these tables as
//! spline JSON for Horizon's `DensityRegistry`. That encoding
//! lives HERE as [`spline_json`] — root wrapper only, bare
//! child splines, per the vendored decoder contract proved in
//! its doc — and the drift-guard test below compiles the JSON
//! through Horizon's registry/compiler (the density path) and
//! asserts it samples identically to the `SplineSampler` path,
//! so the two encodings cannot silently diverge. Honest
//! wiring state: `density.rs` feeds its three
//! offset/factor/jaggedness sites from [`spline_json`]
//! directly; the local `d_spline` workaround encoder (added
//! when [`spline_json`] still wrapped every child and the
//! registry rejected it) has been deleted by the density lane,
//! byte-identical output on the valid tables, so no duplicate
//! encoder remains to drift.
//!
//! Production-path audit (2026-12-16, caller grep, no cargo):
//! the tables/constants/coordinate refs ARE live —
//! `density::build_cave_samplers` registers
//! `velors:density/{offset,factor,jaggedness}` as
//! `cache(add_const(spline_json(table), *_CONST))`, compiles them
//! through `BedrockRouter::compile_bedrock_overworld`'s shared
//! Horizon compiler, and they feed router `depth` (offset),
//! `sloped_cheese`/`initial_density` (depth x factor) and
//! `final_density` via `jagged_term`, hence
//! `worldgen::Gen::chunk_density`/`final_density_at` and the
//! router `chunk_surface_level` scan; `DensityEngine::column`
//! also samples the three compiled roots directly. Horizon's
//! router has no offset/factor/jaggedness slot (its eight
//! fields are temperature/vegetation/continents/erosion/depth/
//! ridges/chunk_surface_level/final_density), so internal
//! named roots are the correct home, not a missing router
//! binding. The duplicate-encoder gap recorded in the earlier
//! audit is closed: the density lane deleted `d_spline` and
//! its three production sites call [`spline_json`] (the PIN
//! string is still asserted identically in both files' tests);
//! older `density.rs` header notes claiming [`spline_json`]
//! wraps children are explicitly superseded there. What
//! remains reference-only is `eval_*`/`horizon_spline` (the
//! drift guard's other encoding), and nothing here is
//! phone-verified. Numeric exactness of the
//! dual encoding is pinned by test below: [`spline_json`]
//! emits each number as the f32 cast's `Display` (the same
//! cast [`horizon_spline`] makes), which parses back to
//! exactly that f32 under the vendored decoder's direct
//! text-to-f32 parse, so the JSON path cannot drift by a
//! rounding ulp. Emitting the f64 `Display` instead would
//! double-round at exact f32 midpoints (1 + 2^-24 casts
//! ties-to-even to 1.0, but its f64 text parses to the next
//! f32 up); for the checked-in tables the two formattings
//! are byte-identical on all 115 unique numbers, so this
//! changes no production JSON byte.

use horizon_core::density::{
    CubicSpline, DensitySampler, SampleError, SamplerContext, SplinePoint, SplineSampler,
};
use std::cell::Cell;
use std::sync::{Arc, OnceLock};

pub const OFFSET_CONST: f64 = -0.50375;
pub const OFFSET_ROOT: usize = 0;
pub static OFFSET_NODES: &[(usize, &[(f64, f64, f64, i32)])] = &[
    (0, &[(-1.1, 0.0, 0.044, -1), (-1.02, 0.0, -0.2222, -1), (-0.51, 0.0, -0.2222, -1), (-0.44, 0.0, -0.12, -1), (-0.18, 0.0, -0.12, -1), (-0.16, 0.0, 0.0, 1), (-0.15, 0.0, 0.0, 9), (-0.1, 0.0, 0.0, 17), (0.25, 0.0, 0.0, 25), (1.0, 0.0, 0.0, 39)]),
    (1, &[(-0.85, 0.0, 0.0, 2), (-0.7, 0.0, 0.0, 3), (-0.4, 0.0, 0.0, 4), (-0.35, 0.0, 0.0, 5), (-0.1, 0.0, 0.0, 6), (0.2, 0.0, 0.0, 7), (0.7, 0.0, 0.0, 8)]),
    (3, &[(-1.0, 0.38940096, -0.08880186, -1), (1.0, 0.38940096, 0.69000006, -1)]),
    (3, &[(-1.0, 0.37788022, -0.115760356, -1), (1.0, 0.37788022, 0.6400001, -1)]),
    (3, &[(-1.0, 0.0, -0.2222, -1), (-0.75, 0.0, -0.2222, -1), (-0.65, 0.0, 0.0, -1), (0.5954547, 0.0, 2.9802322e-08, -1), (0.6054547, 0.2534563, 2.9802322e-08, -1), (1.0, 0.2534563, 0.100000024, -1)]),
    (3, &[(-1.0, 0.5, -0.3, -1), (-0.4, 0.0, 0.05, -1), (0.0, 0.0, 0.05, -1), (0.4, 0.0, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.15, -1), (-0.4, 0.0, 0.0, -1), (0.0, 0.0, 0.0, -1), (0.4, 0.1, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.15, -1), (-0.4, 0.0, 0.0, -1), (0.0, 0.0, 0.0, -1), (0.4, 0.0, 0.0, -1), (1.0, 0.0, 0.0, -1)]),
    (3, &[(-1.0, 0.0, -0.02, -1), (-0.4, 0.0, -0.03, -1), (0.0, 0.0, -0.03, -1), (0.4, 0.06, 0.0, -1), (1.0, 0.0, 0.0, -1)]),
    (1, &[(-0.85, 0.0, 0.0, 10), (-0.7, 0.0, 0.0, 11), (-0.4, 0.0, 0.0, 12), (-0.35, 0.0, 0.0, 13), (-0.1, 0.0, 0.0, 14), (0.2, 0.0, 0.0, 15), (0.7, 0.0, 0.0, 16)]),
    (3, &[(-1.0, 0.38940096, -0.08880186, -1), (1.0, 0.38940096, 0.69000006, -1)]),
    (3, &[(-1.0, 0.37788022, -0.115760356, -1), (1.0, 0.37788022, 0.6400001, -1)]),
    (3, &[(-1.0, 0.0, -0.2222, -1), (-0.75, 0.0, -0.2222, -1), (-0.65, 0.0, 0.0, -1), (0.5954547, 0.0, 2.9802322e-08, -1), (0.6054547, 0.2534563, 2.9802322e-08, -1), (1.0, 0.2534563, 0.100000024, -1)]),
    (3, &[(-1.0, 0.5, -0.3, -1), (-0.4, 0.0, 0.05, -1), (0.0, 0.0, 0.05, -1), (0.4, 0.0, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.15, -1), (-0.4, 0.0, 0.0, -1), (0.0, 0.0, 0.0, -1), (0.4, 0.1, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.15, -1), (-0.4, 0.0, 0.0, -1), (0.0, 0.0, 0.0, -1), (0.4, 0.0, 0.0, -1), (1.0, 0.0, 0.0, -1)]),
    (3, &[(-1.0, 0.0, -0.02, -1), (-0.4, 0.0, -0.03, -1), (0.0, 0.0, -0.03, -1), (0.4, 0.06, 0.0, -1), (1.0, 0.0, 0.0, -1)]),
    (1, &[(-0.85, 0.0, 0.0, 18), (-0.7, 0.0, 0.0, 19), (-0.4, 0.0, 0.0, 20), (-0.35, 0.0, 0.0, 21), (-0.1, 0.0, 0.0, 22), (0.2, 0.0, 0.0, 23), (0.7, 0.0, 0.0, 24)]),
    (3, &[(-1.0, 0.38940096, -0.08880186, -1), (1.0, 0.38940096, 0.69000006, -1)]),
    (3, &[(-1.0, 0.37788022, -0.115760356, -1), (1.0, 0.37788022, 0.6400001, -1)]),
    (3, &[(-1.0, 0.0, -0.2222, -1), (-0.75, 0.0, -0.2222, -1), (-0.65, 0.0, 0.0, -1), (0.5954547, 0.0, 2.9802322e-08, -1), (0.6054547, 0.2534563, 2.9802322e-08, -1), (1.0, 0.2534563, 0.100000024, -1)]),
    (3, &[(-1.0, 0.5, -0.25, -1), (-0.4, 0.0, 0.05, -1), (0.0, 0.0, 0.05, -1), (0.4, 0.0, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.01, 0.001, -1), (0.0, 0.01, 0.003, -1), (0.4, 0.094000004, 0.05, -1), (1.0, 0.007000001, 0.060000002, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.02, -1), (-0.4, 0.0, -0.03, -1), (0.0, 0.0, -0.03, -1), (0.4, 0.12, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (1, &[(-0.85, 0.0, 0.0, 26), (-0.7, 0.0, 0.0, 27), (-0.4, 0.0, 0.0, 28), (-0.35, 0.0, 0.0, 29), (-0.1, 0.0, 0.0, 30), (0.2, 0.0, 0.0, 31), (0.4, 0.0, 0.0, 32), (0.45, 0.0, 0.0, 33), (0.55, 0.0, 0.0, 35), (0.58, 0.0, 0.0, 37), (0.7, 0.0, 0.0, 38)]),
    (3, &[(-1.0, 0.0, 0.20235021, -1), (0.0, 0.5138249, 0.7161751, -1), (1.0, 0.5138249, 1.23, -1)]),
    (3, &[(-1.0, 0.0, 0.2, -1), (0.0, 0.43317974, 0.44682026, -1), (1.0, 0.43317974, 0.88, -1)]),
    (3, &[(-1.0, 0.0, 0.2, -1), (0.0, 0.3917051, 0.30829495, -1), (1.0, 0.3917051, 0.70000005, -1)]),
    (3, &[(-1.0, 0.5, -0.25, -1), (-0.4, 0.0, 0.35, -1), (0.0, 0.0, 0.35, -1), (0.4, 0.0, 0.35, -1), (1.0, 0.049000014, 0.42000002, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.07, 0.0069999998, -1), (0.0, 0.07, 0.021, -1), (0.4, 0.658, 0.35, -1), (1.0, 0.049000014, 0.42000002, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.1, -1), (-0.4, 0.0, 0.0, 34), (0.0, 0.0, 0.17, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.1, -1), (-0.4, 0.0, 0.0, 36), (0.0, 0.0, 0.17, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.5, -0.1, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.02, -1), (-0.4, 0.0, -0.03, -1), (0.0, 0.0, -0.03, -1), (0.4, 0.12, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (1, &[(-0.85, 0.0, 0.0, 40), (-0.7, 0.0, 0.0, 41), (-0.4, 0.0, 0.0, 42), (-0.35, 0.0, 0.0, 43), (-0.1, 0.0, 0.0, 44), (0.2, 0.0, 0.0, 45), (0.4, 0.0, 0.0, 46), (0.45, 0.0, 0.0, 47), (0.55, 0.0, 0.0, 49), (0.58, 0.0, 0.0, 51), (0.7, 0.0, 0.0, 52)]),
    (3, &[(-1.0, 0.0, 0.34792626, -1), (0.0, 0.5760369, 0.9239631, -1), (1.0, 0.5760369, 1.5, -1)]),
    (3, &[(-1.0, 0.0, 0.2, -1), (0.0, 0.4608295, 0.5391705, -1), (1.0, 0.4608295, 1.0, -1)]),
    (3, &[(-1.0, 0.0, 0.2, -1), (0.0, 0.4608295, 0.5391705, -1), (1.0, 0.4608295, 1.0, -1)]),
    (3, &[(-1.0, 0.5, -0.2, -1), (-0.4, 0.0, 0.5, -1), (0.0, 0.0, 0.5, -1), (0.4, 0.0, 0.5, -1), (1.0, 0.070000015, 0.6, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.099999994, 0.01, -1), (0.0, 0.099999994, 0.03, -1), (0.4, 0.94, 0.5, -1), (1.0, 0.070000015, 0.6, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.05, -1), (-0.4, 0.0, 0.0, 48), (0.0, 0.0, 0.17, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.0, -0.05, -1), (-0.4, 0.0, 0.0, 50), (0.0, 0.0, 0.17, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.5, -0.05, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
    (3, &[(-1.0, 0.015, -0.02, -1), (-0.4, 0.0, 0.01, -1), (0.0, 0.0, 0.01, -1), (0.4, 0.04, 0.03, -1), (1.0, 0.049, 0.1, -1)]),
];

pub const FACTOR_CONST: f64 = 0.0;
pub const FACTOR_ROOT: usize = 0;
pub static FACTOR_NODES: &[(usize, &[(f64, f64, f64, i32)])] = &[
    (0, &[(-0.19, 0.0, 3.95, -1), (-0.15, 0.0, 0.0, 1), (-0.1, 0.0, 0.0, 12), (0.03, 0.0, 0.0, 23), (0.06, 0.0, 0.0, 34)]),
    (1, &[(-0.6, 0.0, 0.0, 2), (-0.5, 0.0, 0.0, 3), (-0.35, 0.0, 0.0, 4), (-0.25, 0.0, 0.0, 5), (-0.1, 0.0, 0.0, 6), (0.03, 0.0, 0.0, 7), (0.35, 0.0, 6.25, -1), (0.45, 0.0, 0.0, 8), (0.55, 0.0, 0.0, 10), (0.62, 0.0, 6.25, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 6.25, -1)]),
    (2, &[(-0.05, 0.0, 6.3, -1), (0.05, 0.0, 2.67, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 6.25, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 6.25, -1)]),
    (2, &[(-0.05, 0.0, 2.67, -1), (0.05, 0.0, 6.3, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 6.25, -1)]),
    (3, &[(-0.9, 0.0, 6.25, -1), (-0.69, 0.0, 0.0, 9)]),
    (2, &[(0.0, 0.0, 6.25, -1), (0.1, 0.0, 0.625, -1)]),
    (3, &[(-0.9, 0.0, 6.25, -1), (-0.69, 0.0, 0.0, 11)]),
    (2, &[(0.0, 0.0, 6.25, -1), (0.1, 0.0, 0.625, -1)]),
    (1, &[(-0.6, 0.0, 0.0, 13), (-0.5, 0.0, 0.0, 14), (-0.35, 0.0, 0.0, 15), (-0.25, 0.0, 0.0, 16), (-0.1, 0.0, 0.0, 17), (0.03, 0.0, 0.0, 18), (0.35, 0.0, 5.47, -1), (0.45, 0.0, 0.0, 19), (0.55, 0.0, 0.0, 21), (0.62, 0.0, 5.47, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.47, -1)]),
    (2, &[(-0.05, 0.0, 6.3, -1), (0.05, 0.0, 2.67, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.47, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.47, -1)]),
    (2, &[(-0.05, 0.0, 2.67, -1), (0.05, 0.0, 6.3, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.47, -1)]),
    (3, &[(-0.9, 0.0, 5.47, -1), (-0.69, 0.0, 0.0, 20)]),
    (2, &[(0.0, 0.0, 5.47, -1), (0.1, 0.0, 0.625, -1)]),
    (3, &[(-0.9, 0.0, 5.47, -1), (-0.69, 0.0, 0.0, 22)]),
    (2, &[(0.0, 0.0, 5.47, -1), (0.1, 0.0, 0.625, -1)]),
    (1, &[(-0.6, 0.0, 0.0, 24), (-0.5, 0.0, 0.0, 25), (-0.35, 0.0, 0.0, 26), (-0.25, 0.0, 0.0, 27), (-0.1, 0.0, 0.0, 28), (0.03, 0.0, 0.0, 29), (0.35, 0.0, 5.08, -1), (0.45, 0.0, 0.0, 30), (0.55, 0.0, 0.0, 32), (0.62, 0.0, 5.08, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.08, -1)]),
    (2, &[(-0.05, 0.0, 6.3, -1), (0.05, 0.0, 2.67, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.08, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.08, -1)]),
    (2, &[(-0.05, 0.0, 2.67, -1), (0.05, 0.0, 6.3, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 5.08, -1)]),
    (3, &[(-0.9, 0.0, 5.08, -1), (-0.69, 0.0, 0.0, 31)]),
    (2, &[(0.0, 0.0, 5.08, -1), (0.1, 0.0, 0.625, -1)]),
    (3, &[(-0.9, 0.0, 5.08, -1), (-0.69, 0.0, 0.0, 33)]),
    (2, &[(0.0, 0.0, 5.08, -1), (0.1, 0.0, 0.625, -1)]),
    (1, &[(-0.6, 0.0, 0.0, 35), (-0.5, 0.0, 0.0, 36), (-0.35, 0.0, 0.0, 37), (-0.25, 0.0, 0.0, 38), (-0.1, 0.0, 0.0, 39), (0.03, 0.0, 0.0, 40), (0.05, 0.0, 0.0, 41), (0.4, 0.0, 0.0, 43), (0.45, 0.0, 0.0, 45), (0.55, 0.0, 0.0, 47), (0.58, 0.0, 4.69, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (2, &[(-0.05, 0.0, 6.3, -1), (0.05, 0.0, 2.67, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (2, &[(-0.05, 0.0, 2.67, -1), (0.05, 0.0, 6.3, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (3, &[(0.45, 0.0, 0.0, 42), (0.7, 0.0, 1.56, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (3, &[(0.45, 0.0, 0.0, 44), (0.7, 0.0, 1.56, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (3, &[(-0.7, 0.0, 0.0, 46), (-0.15, 0.0, 1.37, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
    (3, &[(-0.7, 0.0, 0.0, 48), (-0.15, 0.0, 1.37, -1)]),
    (2, &[(-0.2, 0.0, 6.3, -1), (0.2, 0.0, 4.69, -1)]),
];

pub const JAGGEDNESS_CONST: f64 = 0.0;
pub const JAGGEDNESS_ROOT: usize = 0;
pub static JAGGEDNESS_NODES: &[(usize, &[(f64, f64, f64, i32)])] = &[
    (0, &[(-0.11, 0.0, 0.0, -1), (0.03, 0.0, 0.0, 1), (0.65, 0.0, 0.0, 8)]),
    (1, &[(-1.0, 0.0, 0.0, 2), (-0.78, 0.0, 0.0, 4), (-0.5775, 0.0, 0.0, 6), (-0.375, 0.0, 0.0, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, -1), (1.0, 0.0, 0.0, 3)]),
    (2, &[(-0.01, 0.0, 0.63, -1), (0.01, 0.0, 0.3, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, -1), (1.0, 0.0, 0.0, 5)]),
    (2, &[(-0.01, 0.0, 0.315, -1), (0.01, 0.0, 0.15, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, -1), (1.0, 0.0, 0.0, 7)]),
    (2, &[(-0.01, 0.0, 0.315, -1), (0.01, 0.0, 0.15, -1)]),
    (1, &[(-1.0, 0.0, 0.0, 9), (-0.78, 0.0, 0.0, 12), (-0.5775, 0.0, 0.0, 14), (-0.375, 0.0, 0.0, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, 10), (1.0, 0.0, 0.0, 11)]),
    (2, &[(-0.01, 0.0, 0.63, -1), (0.01, 0.0, 0.3, -1)]),
    (2, &[(-0.01, 0.0, 0.63, -1), (0.01, 0.0, 0.3, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, -1), (1.0, 0.0, 0.0, 13)]),
    (2, &[(-0.01, 0.0, 0.63, -1), (0.01, 0.0, 0.3, -1)]),
    (3, &[(0.19999999, 0.0, 0.0, -1), (0.44999996, 0.0, 0.0, -1), (1.0, 0.0, 0.0, 15)]),
    (2, &[(-0.01, 0.0, 0.63, -1), (0.01, 0.0, 0.3, -1)]),
];


// Table shape is part of the datapack transcription contract:
// a silent node/point drop, duplication, or child-index shift
// must fail at compile time, not change terrain. These asserts
// prove internal shape only — never vanilla correctness of the
// numbers (see the provenance note in the module header).
const fn count_points(nodes: &[(usize, &[(f64, f64, f64, i32)])]) -> usize {
    let mut total = 0;
    let mut i = 0;
    while i < nodes.len() {
        total += nodes[i].1.len();
        i += 1;
    }
    total
}

/// Tree-shape check for one table (<= 64 nodes): coordinate
/// indices < 4, >= 2 points per node, locations strictly
/// increasing, all numbers finite, child refs in range with a
/// dummy 0.0 value, root unreferenced, every other node
/// referenced exactly once, and every node reachable from root
/// (the exactly-once rule alone would still allow a detached
/// cycle, so reachability is walked explicitly).
const fn table_is_tree(nodes: &[(usize, &[(f64, f64, f64, i32)])], root: usize) -> bool {
    if nodes.is_empty() || nodes.len() > 64 || root >= nodes.len() {
        return false;
    }
    let mut refs = [0usize; 64];
    let mut i = 0;
    while i < nodes.len() {
        let (coordinate, points) = nodes[i];
        if coordinate >= 4 || points.len() < 2 {
            return false;
        }
        let mut j = 0;
        while j < points.len() {
            let (location, derivative, value, child) = points[j];
            // Finite check that also rejects NaN in const context.
            if !(location > f64::NEG_INFINITY && location < f64::INFINITY)
                || !(derivative > f64::NEG_INFINITY && derivative < f64::INFINITY)
                || !(value > f64::NEG_INFINITY && value < f64::INFINITY)
            {
                return false;
            }
            if j > 0 && !(points[j - 1].0 < location) {
                return false;
            }
            if child == -1 {
                // Leaf: `value` is the constant, nothing to check.
            } else if child < 0 || child as usize >= nodes.len() || value != 0.0 {
                return false;
            } else {
                refs[child as usize] += 1;
            }
            j += 1;
        }
        i += 1;
    }
    if refs[root] != 0 {
        return false;
    }
    let mut i = 0;
    while i < nodes.len() {
        if i != root && refs[i] != 1 {
            return false;
        }
        i += 1;
    }
    // Reachability walk; total pushes are bounded by the
    // exactly-once child refs (nodes-1) plus the root seed.
    let mut seen = [false; 64];
    let mut stack = [0usize; 64];
    let mut sp = 1;
    stack[0] = root;
    while sp > 0 {
        sp -= 1;
        let node = stack[sp];
        if seen[node] {
            continue;
        }
        seen[node] = true;
        let points = nodes[node].1;
        let mut j = 0;
        while j < points.len() {
            let child = points[j].3;
            if child >= 0 {
                stack[sp] = child as usize;
                sp += 1;
            }
            j += 1;
        }
    }
    let mut i = 0;
    while i < nodes.len() {
        if !seen[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Full-table fingerprint (FNV-1a 64 over node count, each
/// coordinate/point count, every location/derivative/value as
/// exact f64 bits, and every child index). The shape asserts
/// and golden probes alone would let a silent edit to an
/// unprobed table number change land height; pinning this
/// makes ANY table-data edit a compile error until the pin is
/// deliberately updated alongside an external datapack diff
/// (see the provenance note in the module header — the pin
/// proves the data did not drift from what was checked in,
/// never that it matches vanilla).
const fn table_fingerprint(nodes: &[(usize, &[(f64, f64, f64, i32)])]) -> u64 {
    const fn mix(mut hash: u64, value: u64) -> u64 {
        let mut shift = 0;
        while shift < 64 {
            hash ^= (value >> shift) & 0xff;
            hash = hash.wrapping_mul(1_099_511_628_211);
            shift += 8;
        }
        hash
    }
    let mut hash = 14_695_981_039_346_656_037u64;
    hash = mix(hash, nodes.len() as u64);
    let mut i = 0;
    while i < nodes.len() {
        let (coordinate, points) = nodes[i];
        hash = mix(hash, coordinate as u64);
        hash = mix(hash, points.len() as u64);
        let mut j = 0;
        while j < points.len() {
            let (location, derivative, value, child) = points[j];
            hash = mix(hash, location.to_bits());
            hash = mix(hash, derivative.to_bits());
            hash = mix(hash, value.to_bits());
            hash = mix(hash, child as i64 as u64);
            j += 1;
        }
        i += 1;
    }
    hash
}

const _: () = assert!(table_fingerprint(OFFSET_NODES) == 0xffc0_b89f_8844_5ac1);
const _: () = assert!(table_fingerprint(FACTOR_NODES) == 0x9eab_7a43_1fc3_21ab);
const _: () = assert!(table_fingerprint(JAGGEDNESS_NODES) == 0xe2df_2d10_785c_7272);
const _: () = assert!(OFFSET_NODES.len() == 53 && count_points(OFFSET_NODES) == 253);
const _: () = assert!(FACTOR_NODES.len() == 49 && count_points(FACTOR_NODES) == 134);
const _: () = assert!(JAGGEDNESS_NODES.len() == 16 && count_points(JAGGEDNESS_NODES) == 43);
const _: () = assert!(table_is_tree(OFFSET_NODES, OFFSET_ROOT));
const _: () = assert!(table_is_tree(FACTOR_NODES, FACTOR_ROOT));
const _: () = assert!(table_is_tree(JAGGEDNESS_NODES, JAGGEDNESS_ROOT));
const _: () = assert!(OFFSET_ROOT == 0 && FACTOR_ROOT == 0 && JAGGEDNESS_ROOT == 0);
// Datapack constants folded in by both the density JSON path
// and `eval_offset`/`eval_factor`/`eval_jaggedness`; pinning
// them here makes a silent constant edit a compile error.
const _: () = assert!(OFFSET_CONST == -0.50375);
const _: () = assert!(FACTOR_CONST == 0.0 && JAGGEDNESS_CONST == 0.0);

/// Convert one node table into Horizon's own spline type.
/// Point values with a child node become that child spline
/// (the point's own `value` field is ignored); leaf points
/// become `CubicSpline::Constant`, exactly as Horizon's
/// datapack decoder builds them.
///
/// Caller contract: `node` and every reachable child index must
/// be in range (the checked-in tables are const-asserted trees;
/// ad-hoc tables are the caller's responsibility). Panics on an
/// out-of-range index, on a child index below -1 (only -1 means
/// leaf; a more negative value is malformed, not a constant),
/// on a node with zero points (Horizon rejects it), on a
/// non-finite location, derivative, or leaf value, and on
/// locations that are not strictly increasing after the f32
/// cast both encodings sample (a duplicate, decreasing, or
/// f64-distinct-but-f32-collapsed pair is a zero-width Hermite
/// segment, sampled as a division by that width) — the same
/// rejection [`spline_json`] makes, so the two encodings cannot
/// diverge on a malformed number (this path used to convert a
/// NaN/inf table into a sampler that silently sampled garbage
/// while the JSON path panicked). A child point's dummy
/// `value` is ignored here exactly as there, and a finite
/// number beyond f32 range still converts to the infinite f32
/// the JSON text parses to.
/// Nesting is bounded at Horizon's own 256-level limit
/// (`CubicSpline::multipoint` rejects depth > 256, vendored
/// `crates/horizon-core/src/density/spline.rs`, counting only
/// multipoint levels; the datapack decoder's `spline()` also
/// rejects depth > 256, `crates/horizon-world/src/worldgen/
/// density.rs`, but counts a leaf constant as a level too, so
/// its node bound is one lower — see [`spline_json`]): the bound
/// is checked on the way DOWN, so a cyclic or over-deep ad-hoc
/// table panics at level 257 instead of recursing until the
/// stack overflows before `multipoint` could ever reject it.
/// A coordinate index >= 4 converts fine here and only fails
/// later, when a sampler is compiled from it.
///
/// A child node referenced by several points (a DAG-shaped
/// ad-hoc table, in range per the contract above) is converted
/// ONCE and shared by `Arc` clone — the sharing Horizon's own
/// spline compiler already dedups on (`seen_nodes` keyed by
/// `Arc` pointer, vendored `spline.rs`). Reconverting per
/// reference made conversion exponential in the sharing depth
/// (two points per node naming the next node is 2^levels
/// conversions for `levels` nodes), hanging/OOMing on a small
/// in-contract table. The checked-in tables are trees, so this
/// changes no production conversion. A node enters the cache
/// only after its conversion completes, so a cyclic table
/// still hits the depth bound above instead of reusing a
/// half-built node, and the depth assert runs before the
/// cache lookup, so reuse cannot smuggle a node past level
/// 256 (a reused subtree that pushes an ancestor past 256 is
/// still rejected by `multipoint`'s own depth check).
/// One point location as the f32 both encodings sample: the
/// cast [`horizon_spline`] stores and the value
/// [`spline_json`]'s emitted text parses back to. Panics on a
/// non-finite location and on a cast that does not strictly
/// increase past `previous` (the prior point's cast in the
/// same node), so neither encoding builds a zero-width
/// segment — including from f64 locations that are distinct
/// but collapse to one f32, which an f64-only order check
/// (like `table_is_tree`'s, on the checked-in tables) misses.
fn checked_location32(location: f64, previous: Option<f32>) -> f32 {
    assert!(
        location.is_finite(),
        "terrain spline location {location} is not finite"
    );
    let cast = location as f32;
    if let Some(previous) = previous {
        assert!(
            previous < cast,
            "terrain spline locations {previous} then {cast} are not \
             strictly increasing after the f32 cast"
        );
    }
    cast
}

pub fn horizon_spline(nodes: &[(usize, &[(f64, f64, f64, i32)])], node: usize) -> CubicSpline {
    let mut converted = vec![None; nodes.len()];
    horizon_spline_at_depth(nodes, node, 1, &mut converted)
}

/// [`horizon_spline`] at nesting `depth` (root = 1); see its
/// doc for the 256-level Horizon bound this enforces and the
/// per-node `converted` cache that keeps shared children
/// linear instead of exponential.
fn horizon_spline_at_depth(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    depth: usize,
    converted: &mut [Option<CubicSpline>],
) -> CubicSpline {
    assert!(
        depth <= 256,
        "terrain spline nesting exceeds Horizon's 256 levels"
    );
    if let Some(spline) = &converted[node] {
        return spline.clone();
    }
    let (coordinate, points) = nodes[node];
    let mut converted_points = Vec::with_capacity(points.len());
    let mut previous_location = None;
    for &(location, derivative, value, child) in points {
        // Same finite-number and location-order rejection as
        // `spline_json` (see `horizon_spline`'s doc): without
        // it a NaN/inf table converted and sampled silently
        // here while the JSON encoding panicked, and a
        // zero-width segment sampled as a division by its
        // width in both. The child dummy `value` stays
        // unchecked, as in the JSON encoding.
        let location32 = checked_location32(location, previous_location);
        previous_location = Some(location32);
        assert!(
            derivative.is_finite(),
            "terrain spline derivative {derivative} is not finite"
        );
        converted_points.push(SplinePoint {
            location: location32,
            value: match child {
                0.. => horizon_spline_at_depth(nodes, child as usize, depth + 1, converted),
                -1 => {
                    assert!(
                        value.is_finite(),
                        "terrain spline value {value} is not finite"
                    );
                    CubicSpline::Constant(value as f32)
                }
                _ => panic!("terrain spline child index {child} is below -1"),
            },
            derivative: derivative as f32,
        });
    }
    let spline = CubicSpline::multipoint(coordinate, converted_points)
        .expect("terrain spline table is non-empty and shallow");
    converted[node] = Some(spline.clone());
    spline
}

/// Named density-graph roots for the four spline coordinates,
/// in table coordinate order. The density graph registers its
/// climate roots under exactly these names.
pub const SPLINE_COORDINATE_REFS: [&str; 4] = [
    "velors:density/continents",
    "velors:density/erosion",
    "velors:density/ridges",
    "velors:density/ridges_folded",
];

/// Upper bound on one emitted spline JSON document. JSON has
/// no sharing, so a shared-child (DAG) ad-hoc table expands
/// once per reference: the 64-node DAG `horizon_spline`
/// converts in linear time (shared children are `Arc`-cached)
/// would emit 2^64 nodes here and hang/OOM instead of
/// failing. This is a local amplification guard, not a
/// Horizon limit (Horizon bounds nesting depth, not total
/// size): 4 MiB is ~280x the largest checked-in table
/// (OFFSET, ~14.9 KB), so no checked-in or plausible
/// datapack terrain spline approaches it, while a runaway
/// expansion panics after writing a bounded buffer.
const MAX_SPLINE_JSON_BYTES: usize = 4 * 1024 * 1024;

/// One terrain-shaper spline table as density-graph spline
/// JSON: coordinate indices map to [`SPLINE_COORDINATE_REFS`],
/// a point with a child node becomes that child spline, a leaf
/// point its constant value — the same conversion
/// [`horizon_spline`] makes into Horizon's `CubicSpline`, in
/// the JSON encoding Horizon's `DensityRegistry` decodes.
///
/// Shape contract (decoder proof, vendored
/// `crates/horizon-world/src/worldgen/density.rs`): only the
/// ROOT carries the `{"type":"spline","spline":{..}}`
/// density-function wrapper — the type dispatch unwraps it via
/// `self.spline(required(&object, "spline")?, ..)` — while
/// `spline()` itself, at every depth including child points,
/// requires the BARE spline object: it reads `coordinate` and
/// `points` directly off the object it is handed and recurses
/// on each point's `value` with no `type`/`spline` unwrap. A
/// wrapped child therefore fails with `Field("coordinate")`
/// and rejects the whole registry. So child points emit
/// `{"coordinate":..,"points":[..]}` bare; the wrapper exists
/// exactly once, at the root returned here.
///
/// Caller contract: same in-range requirements as
/// [`horizon_spline`], plus every coordinate index must be < 4
/// (it indexes [`SPLINE_COORDINATE_REFS`] and panics otherwise).
/// Like [`horizon_spline`], this panics on a node with zero
/// points and on a child index below -1 instead of emitting
/// JSON the decoder would reject (empty `points`) or silently
/// reading a malformed child as a leaf constant; it likewise
/// panics on a non-finite emitted number (location, derivative,
/// or leaf value), whose `NaN`/`inf` text is not JSON at all.
/// Locations must likewise be strictly increasing after the
/// f32 cast the decoder parses them to (see
/// [`horizon_spline`]): a duplicate, decreasing, or
/// f32-collapsed pair panics here instead of emitting JSON
/// whose segment has zero width in the sampled spline.
/// A child point's `value` field is not emitted at all, so a
/// non-finite dummy there is ignored, as in [`horizon_spline`].
/// Nesting past 255 nodes panics here on the way down instead
/// of recursing until the stack overflows on a cyclic ad-hoc
/// table, or emitting JSON the decoder can only reject. The
/// bound is one below [`horizon_spline`]'s 256 because the
/// decoder counts differently: its `spline()` recurses on
/// EVERY point `value` and checks depth > 256 before the
/// constant case, so a leaf under the 256th node is decoded
/// at depth 257 and rejected even as a top-level density
/// function (embedding the document deeper only lowers the
/// decodable node count further; the checked-in tables nest
/// far shallower). `multipoint` counts only multipoint
/// levels, so the sampler encoding still accepts 256.
/// Total emitted size is likewise bounded
/// (`MAX_SPLINE_JSON_BYTES`): a shared-child table expands
/// per reference in JSON, so emission panics once the output
/// passes the bound instead of expanding exponentially
/// until the process hangs or runs out of memory.
///
/// Emission writes into ONE output buffer: the previous
/// recursive form built a `String` per number, per point, and
/// per node (a `Vec<String>` join plus a `format!` copy at
/// every level), so encoding OFFSET cost roughly a thousand
/// allocations and re-copied each subtree once per ancestor.
/// The buffer is pre-sized from the node/point counts
/// ([`spline_json_capacity`]) and capped, so an ad-hoc root
/// in a huge table cannot force a huge reserve; output bytes
/// are unchanged.
pub fn spline_json(nodes: &[(usize, &[(f64, f64, f64, i32)])], node: usize) -> String {
    let mut out = String::with_capacity(spline_json_capacity(nodes));
    out.push_str("{\"type\":\"spline\",\"spline\":");
    spline_json_node(nodes, node, 1, &mut out);
    out.push('}');
    // Final bound check: the per-point checks in
    // `spline_json_node` run before each point is written, so
    // a document crossing the bound only in its last point
    // and the closing brackets after it would otherwise be
    // returned oversized instead of panicking as documented.
    check_spline_json_size(&out);
    out
}

/// Reserve estimate for [`spline_json`]'s output buffer:
/// 56 bytes per node (the `{"coordinate":..,"points":[..]}`
/// wrapper around a coordinate ref) plus 48 bytes per point
/// (point syntax, separators, and typical number text), on
/// top of the root wrapper. That covers all three checked-in
/// tables in one allocation with under 1 KiB to spare; the
/// previous 288-bytes-per-node reserve sized only for OFFSET
/// (the point-heaviest table) and over-allocated FACTOR and
/// JAGGEDNESS by several KiB of retained `String` capacity.
/// Capped at 16 KiB so an ad-hoc root in a huge table cannot
/// force a huge reserve, and counting stops at the cap (each
/// node adds at least 56, so at most ~293 nodes are scanned)
/// instead of walking the whole table. An ad-hoc table whose
/// numbers run longer than the estimate, or whose shared
/// children expand past it, simply grows the buffer as
/// before — the estimate sizes the first allocation, it
/// never bounds the output (`MAX_SPLINE_JSON_BYTES` does).
fn spline_json_capacity(nodes: &[(usize, &[(f64, f64, f64, i32)])]) -> usize {
    const CAP: usize = 16_384;
    // Root wrapper `{"type":"spline","spline":` plus `}`.
    let mut estimate = 32usize;
    for (_, points) in nodes {
        estimate = estimate
            .saturating_add(56)
            .saturating_add(points.len().saturating_mul(48));
        if estimate >= CAP {
            return CAP;
        }
    }
    estimate
}

/// One emitted spline number as JSON text that Horizon's
/// decoder (`float()` in vendored density.rs: direct
/// text-to-f32 parse) reads back as exactly the f32
/// [`horizon_spline`]'s cast produces. Formatting the f64
/// instead double-rounds at exact f32 midpoints: 1 + 2^-24
/// casts ties-to-even to 1.0, but its f64 `Display`
/// (`1.0000000596046448`) parses to the next f32 up, so the
/// two encodings would differ by one ulp. The f32 `Display`
/// round-trips the cast bit for bit. A finite f64 beyond
/// f32 range keeps its f64 text, which the decoder parses
/// to the same infinite f32 the cast yields; a non-finite
/// input panics, as its `NaN`/`inf` text is not JSON.
#[cfg(all(test, feature = "core-tests"))]
fn spline_json_number(value: f64) -> String {
    let mut out = String::new();
    write_spline_json_number(&mut out, value);
    out
}

/// The number formatting above, appending to `out` — the
/// production path, so each emitted number costs no
/// allocation. (`spline_json_number` is its test-only
/// `String` form; one logic, no duplicate rounding rule.)
fn write_spline_json_number(out: &mut String, value: f64) {
    use std::fmt::Write as _;
    assert!(
        value.is_finite(),
        "terrain spline number {value} is not finite"
    );
    let cast = value as f32;
    if cast == 0.0 {
        // Fast path: 402 of the 1175 numbers the three
        // checked-in tables emit are zero (mostly derivatives),
        // and routing each through the f32 `Display` formatter
        // is the emission hot spot. Byte-identical to that
        // formatter, sign included: `-0.0` displays as `-0`,
        // and a tiny finite f64 underflowing the cast keeps
        // its sign in the zero it casts to.
        out.push_str(if cast.is_sign_negative() { "-0" } else { "0" });
    } else if cast == 1.0 {
        // Same fast path for the next most emitted values:
        // `1`, `-1`, and `0.5` are another 128 of the 1175
        // numbers, so together with zero they keep 530 numbers
        // off the formatter (773 formatter calls down to 645).
        // Judged on the cast, exactly as the formatter branch
        // below formats the cast, so an f64 that rounds to
        // one of these (e.g. the 1 + 2^-24 midpoint) emits the
        // same bytes the formatter would.
        out.push('1');
    } else if cast == -1.0 {
        out.push_str("-1");
    } else if cast == 0.5 {
        out.push_str("0.5");
    } else if cast == -0.4 {
        // Next most emitted cast values in the checked-in
        // tables, in frequency order: `-0.4` (37), `0.01`
        // (34), `0.4` (31), `0.2` (29), and `6.3` (28) are
        // another 159 of the 1175 emitted numbers, taking
        // formatter calls from 645 down to 486. Same rule as
        // above: judged on the cast, byte-identical to the
        // f32 `Display` formatter (pinned by test below,
        // including f64 inputs that only round onto these
        // casts and one-f32-step near misses).
        out.push_str("-0.4");
    } else if cast == 0.01 {
        out.push_str("0.01");
    } else if cast == 0.4 {
        out.push_str("0.4");
    } else if cast == 0.2 {
        out.push_str("0.2");
    } else if cast == 6.3 {
        out.push_str("6.3");
    } else if cast == 0.1 {
        // Next most emitted cast values, in frequency order:
        // `0.1` (22), `-0.1` (21), `0.05` (21), `0.03` (21),
        // and `-0.2` (21) are another 106 of the 1175 emitted
        // numbers, taking formatter calls from 486 down to
        // 380. Same rule as above: judged on the cast,
        // byte-identical to the f32 `Display` formatter
        // (pinned by test below, including f64 inputs that
        // only round onto these casts and one-f32-step near
        // misses).
        out.push_str("0.1");
    } else if cast == -0.1 {
        out.push_str("-0.1");
    } else if cast == 0.05 {
        out.push_str("0.05");
    } else if cast == 0.03 {
        out.push_str("0.03");
    } else if cast == -0.2 {
        out.push_str("-0.2");
    } else if cast.is_finite() {
        // Writing to a String cannot fail.
        let _ = write!(out, "{cast}");
    } else {
        let _ = write!(out, "{value}");
    }
}

/// Panic if the JSON emitted so far passed
/// `MAX_SPLINE_JSON_BYTES` (see its doc: DAG expansion
/// guard). Checked once per point (before that point is
/// written, bounding the buffer during a runaway expansion)
/// and once on the finished document in [`spline_json`], so
/// crossing the bound in the final point or the closing
/// brackets after the last per-point check still panics
/// instead of returning an oversized document.
fn check_spline_json_size(out: &str) {
    assert!(
        out.len() <= MAX_SPLINE_JSON_BYTES,
        "terrain spline JSON exceeds {MAX_SPLINE_JSON_BYTES} bytes \
         (shared-child expansion?)"
    );
}

/// One spline node as the bare `{"coordinate":..,"points":[..]}`
/// object Horizon's `spline()` decoder reads at every depth
/// (see [`spline_json`] for the contract proof), appended to
/// `out`. Child points recurse through here, never through
/// the root wrapper. `depth` is the nesting level (root = 1),
/// bounded at 255 nodes (see [`spline_json`] for why the JSON
/// bound is one below [`horizon_spline`]'s 256). The
/// coordinate index is resolved before recursing, so an
/// out-of-range coordinate panics before any child is walked
/// (both were always panics under the caller contract).
fn spline_json_node(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    depth: usize,
    out: &mut String,
) {
    assert!(
        depth <= 255,
        "terrain spline JSON nesting exceeds 255 nodes \
         (the decoder counts a leaf constant as a level)"
    );
    let (coordinate, points) = nodes[node];
    assert!(
        !points.is_empty(),
        "terrain spline node {node} has zero points"
    );
    out.push_str("{\"coordinate\":\"");
    out.push_str(SPLINE_COORDINATE_REFS[coordinate]);
    out.push_str("\",\"points\":[");
    let mut previous_location = None;
    for (index, &(location, derivative, value, child)) in points.iter().enumerate() {
        check_spline_json_size(out);
        // Same location check as `horizon_spline`: the emitted
        // text parses to this cast, so order is judged on it,
        // not on the f64 table values.
        previous_location = Some(checked_location32(location, previous_location));
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"location\":");
        write_spline_json_number(out, location);
        out.push_str(",\"derivative\":");
        write_spline_json_number(out, derivative);
        out.push_str(",\"value\":");
        match child {
            0.. => spline_json_node(nodes, child as usize, depth + 1, out),
            -1 => write_spline_json_number(out, value),
            _ => panic!("terrain spline child index {child} is below -1"),
        }
        out.push('}');
    }
    out.push_str("]}");
}

thread_local! {
    /// Climate coordinates for the in-flight `eval_spline_f32`
    /// call on this thread, read by `CoordSampler`. Saved and
    /// restored around sampling so a nested call cannot corrupt
    /// an outer one.
    static COORDS: Cell<[f32; 4]> = const { Cell::new([0.0; 4]) };
}

/// Horizon density input that yields one climate coordinate of
/// the current evaluation. Lets the three compiled
/// `SplineSampler`s be cached process-wide instead of recompiling
/// Horizon's spline graph on every column.
#[derive(Debug)]
struct CoordSampler(usize);

impl DensitySampler for CoordSampler {
    fn sample_value(
        &self,
        _context: &mut SamplerContext,
        _position: [i32; 3],
    ) -> Result<f32, SampleError> {
        Ok(COORDS.with(|coords| coords.get()[self.0]))
    }
    // No `pointwise_inputs` override: the value comes from the
    // thread-local climate set, not from the sample position, so
    // the conservative default (`None`) is the honest answer and
    // keeps Horizon's pointwise/lattice reuse away from it.
}

fn compile_sampler(nodes: &[(usize, &[(f64, f64, f64, i32)])], root: usize) -> SplineSampler {
    let inputs: Vec<Arc<dyn DensitySampler>> = (0..4)
        .map(|coordinate| Arc::new(CoordSampler(coordinate)) as Arc<dyn DensitySampler>)
        .collect();
    SplineSampler::new(&horizon_spline(nodes, root), &inputs)
        .expect("terrain spline coordinates 0..4 are all supplied")
}

/// The cached compiled Horizon sampler for a known table/root,
/// or `None` for an ad-hoc table (compiled fresh by the caller).
fn cached_sampler(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    root: usize,
) -> Option<&'static SplineSampler> {
    static OFFSET: OnceLock<SplineSampler> = OnceLock::new();
    static FACTOR: OnceLock<SplineSampler> = OnceLock::new();
    static JAGGEDNESS: OnceLock<SplineSampler> = OnceLock::new();
    let same = |table: &[(usize, &[(f64, f64, f64, i32)])]| {
        std::ptr::eq(nodes, table) && root == 0
    };
    if same(OFFSET_NODES) {
        Some(OFFSET.get_or_init(|| compile_sampler(OFFSET_NODES, OFFSET_ROOT)))
    } else if same(FACTOR_NODES) {
        Some(FACTOR.get_or_init(|| compile_sampler(FACTOR_NODES, FACTOR_ROOT)))
    } else if same(JAGGEDNESS_NODES) {
        Some(JAGGEDNESS.get_or_init(|| compile_sampler(JAGGEDNESS_NODES, JAGGEDNESS_ROOT)))
    } else {
        None
    }
}

/// Restores the thread-local climate coordinates on drop, so a
/// panic while compiling/sampling an ad-hoc table cannot leak
/// this call's coordinates into an outer evaluation.
struct CoordsGuard([f32; 4]);

impl Drop for CoordsGuard {
    fn drop(&mut self) {
        COORDS.with(|cell| cell.set(self.0));
    }
}

/// Evaluate a spline node tree through Horizon's `SplineSampler`:
/// coordinates cast to f32, Horizon's compiled vanilla Hermite
/// evaluation, result widened to f64.
/// `coords` is `[continents, erosion, ridges, ridges_folded]` —
/// index order is the table coordinate order, and each entry is
/// read only by nodes naming that coordinate (OFFSET never
/// reads ridges, index 2). Extrapolation outside a node's
/// location range is Horizon's Hermite form, not clamping.
///
/// Caller contract: same in-range requirements as
/// [`horizon_spline`] (cyclic/over-deep tables panic at its
/// 256-level bound, non-finite table numbers panic there
/// too), plus coordinate indices < 4 (compiling
/// an ad-hoc sampler panics on a missing coordinate). The three
/// checked-in tables at root 0 take the cached sampler; any
/// other table/root — including a copy of a checked-in table —
/// compiles fresh on every call, so ad-hoc evaluation is not a
/// hot path. Non-finite `coords` are cast and passed through
/// unchecked; the result is then whatever Horizon's f32
/// arithmetic yields, not a validated finite height. The
/// thread-local coordinates are restored even on panic
/// (`CoordsGuard`), and interleaved calls on one thread do not
/// leak coordinates into each other.
pub fn eval_spline_f32(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    coords: [f64; 4],
) -> f64 {
    let coords32 = coords.map(|coord| coord as f32);
    let _guard = CoordsGuard(COORDS.with(|cell| cell.replace(coords32)));
    let result = match cached_sampler(nodes, node) {
        Some(sampler) => sampler.sample_value(&mut SamplerContext::default(), [0, 0, 0]),
        // Ad-hoc table: same compiled Horizon sampler and the
        // same thread-local coordinates as the cached path —
        // one evaluation path, no duplicate encoding of coords.
        None => compile_sampler(nodes, node)
            .sample_value(&mut SamplerContext::default(), [0, 0, 0]),
    };
    result.expect("constant/coordinate spline inputs cannot fail") as f64
}

/// Back-compat name; the same direct Horizon evaluation.
pub fn eval_spline(
    nodes: &[(usize, &[(f64, f64, f64, i32)])],
    node: usize,
    coords: [f64; 4],
) -> f64 {
    eval_spline_f32(nodes, node, coords)
}

/// Offset spline plus its datapack constant, mirroring how
/// `density.rs` combines them in the graph (reference only;
/// production evaluates the JSON encoding, not this).
pub fn eval_offset(coords: [f64; 4]) -> f64 {
    OFFSET_CONST + eval_spline_f32(OFFSET_NODES, OFFSET_ROOT, coords)
}

/// Factor spline plus its datapack constant.
pub fn eval_factor(coords: [f64; 4]) -> f64 {
    FACTOR_CONST + eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, coords)
}

/// Jaggedness spline plus its datapack constant.
pub fn eval_jaggedness(coords: [f64; 4]) -> f64 {
    JAGGEDNESS_CONST + eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, coords)
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn bh_lane6_tables_well_formed() {
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            assert!(!nodes.is_empty());
            for (coord, pts) in nodes {
                assert!(*coord < 4, "coord {coord}");
                assert!(pts.len() >= 2);
                for w in pts.windows(2) {
                    assert!(w[0].0 < w[1].0, "locations not increasing: {w:?}");
                }
                for p in *pts {
                    assert!(p.0.is_finite() && p.1.is_finite() && p.2.is_finite());
                    assert!(p.3 == -1 || (p.3 >= 0 && (p.3 as usize) < nodes.len()),
                        "child {} out of range", p.3);
                }
            }
        }
    }

    #[test]
    fn bh_lane6_eval_endpoints_and_extrapolation() {
        // Deep-ocean continents: offset spline first point value.
        let deep = eval_spline(OFFSET_NODES, OFFSET_ROOT, [-1.1, 0.0, 0.0, 0.0]);
        assert!((deep - 0.044).abs() < 1e-6, "{deep}");
        // Finite and continuous-ish across the whole climate cube.
        for ci in -10..=10 {
            for ei in -10..=10 {
                let coords = [ci as f64 / 10.0, ei as f64 / 10.0, 0.3, -0.2];
                for (nodes, root) in [(OFFSET_NODES, OFFSET_ROOT),
                                      (FACTOR_NODES, FACTOR_ROOT),
                                      (JAGGEDNESS_NODES, JAGGEDNESS_ROOT)] {
                    let v = eval_spline(nodes, root, coords);
                    assert!(v.is_finite(), "{coords:?} -> {v}");
                    assert_eq!(v, eval_spline_f32(nodes, root, coords));
                }
            }
        }
        // Factor stays positive inland (density slope sign).
        assert!(eval_spline(FACTOR_NODES, FACTOR_ROOT, [0.5, 0.0, 0.0, 0.0]) > 0.0);
    }

    #[test]
    fn bh_terrain_splines_horizon_golden_values() {
        // Golden values from Horizon's vanilla Hermite form on
        // these tables (f32 arithmetic, widened to f64).
        let cases: &[(&[(usize, &[(f64, f64, f64, i32)])], [f64; 4], f64)] = &[
            (OFFSET_NODES, [-1.1, 0.0, 0.0, 0.0], 0.044),
            (OFFSET_NODES, [0.0, 0.0, 0.0, 0.0], 0.007458158),
            (OFFSET_NODES, [0.5, -0.5, 0.3, -0.2], 0.32104838),
            (OFFSET_NODES, [2.0, -1.0, 0.0, 0.5], 1.2119815),
            (OFFSET_NODES, [0.03, -0.9, 0.0, 0.8], 0.7725234),
            (FACTOR_NODES, [-1.1, 0.0, 0.0, 0.0], 3.95),
            (FACTOR_NODES, [0.0, 0.0, 0.0, 0.0], 5.5499005),
            (FACTOR_NODES, [1.0, 1.0, 1.0, 1.0], 4.69),
            (FACTOR_NODES, [0.03, -0.9, 0.0, 0.8], 5.69),
            (JAGGEDNESS_NODES, [2.0, -1.0, 0.0, 0.5], 0.465),
            (JAGGEDNESS_NODES, [0.03, -0.9, 0.0, 0.8], 0.25499925),
            (JAGGEDNESS_NODES, [0.0, 0.0, 0.0, 0.0], 0.0),
        ];
        for (nodes, coords, expected) in cases {
            let value = eval_spline_f32(nodes, 0, *coords);
            assert!((value - expected).abs() < 1e-5,
                "{coords:?} -> {value}, expected {expected}");
        }
        // Constants are folded in by the convenience evaluators.
        assert!((eval_offset([-1.1, 0.0, 0.0, 0.0]) - (OFFSET_CONST + 0.044)).abs() < 1e-6);
        assert_eq!(eval_factor([0.0; 4]),
                   FACTOR_CONST + eval_spline_f32(FACTOR_NODES, FACTOR_ROOT, [0.0; 4]));
        assert_eq!(eval_jaggedness([0.0; 4]),
                   JAGGEDNESS_CONST + eval_spline_f32(JAGGEDNESS_NODES, JAGGEDNESS_ROOT, [0.0; 4]));
    }

    #[test]
    fn bh_terrain_splines_horizon_conversion_and_adhoc_table() {
        // Conversion yields Horizon's multipoint type at the root
        // with the table's coordinate index.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            assert!(matches!(horizon_spline(nodes, 0), CubicSpline::Multipoint(_)));
            assert!(cached_sampler(nodes, 0).is_some());
            let count = cached_sampler(nodes, 0).unwrap().coordinate_count();
            assert!((1..=4).contains(&count), "coordinate_count {count}");
        }
        // Ad-hoc (uncached) table takes the compile_sampler path.
        // Zero-derivative Hermite 0->2 over continents 0->1 is a
        // smoothstep, not linear: 2*(3a^2-2a^3) at a=1/4 is 0.3125.
        static ADHOC: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 2.0, -1)])];
        assert!(cached_sampler(ADHOC, 0).is_none());
        assert!((eval_spline(ADHOC, 0, [0.25, 9.0, 9.0, 9.0]) - 0.3125).abs() < 1e-6);
        // Derivative extrapolation past the last point.
        static SLOPED: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(1, &[(0.0, 0.0, 1.0, -1), (1.0, 0.5, 2.0, -1)])];
        assert!((eval_spline(SLOPED, 0, [0.0, 3.0, 0.0, 0.0]) - 3.0).abs() < 1e-6);
        // Cached path is repeatable and coordinate-isolated:
        // interleaved calls do not leak coordinates.
        let a = eval_offset([0.5, -0.5, 0.3, -0.2]);
        let _ = eval_factor([-1.0, 1.0, 1.0, 1.0]);
        assert_eq!(a, eval_offset([0.5, -0.5, 0.3, -0.2]));
    }

    #[test]
    fn bh_terrain_splines_json_drift_guard_vs_density_path() {
        // Format pin: root wrapper only; the child point value
        // is the BARE spline object. Proof: vendored
        // `crates/horizon-world/src/worldgen/density.rs`
        // `spline()` reads `coordinate`/`points` directly off
        // the object at every depth and recurses on point
        // `value` with no `type`/`spline` unwrap (only the
        // root type dispatch unwraps `required(&object,
        // "spline")`), so a wrapped child is rejected with
        // `Field("coordinate")`. Values below are unchanged
        // from the old pin; only the child wrapper is gone.
        static PIN: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(-1.1, 0.0, 0.044, -1), (0.25, 0.0, 0.0, 1)]),
            (3, &[(-1.0, 0.5, -0.3, -1), (1.0, 0.007000001, 0.060000002, -1)]),
        ];
        assert_eq!(
            spline_json(PIN, 0),
            "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
             \"velors:density/continents\",\"points\":[\
             {\"location\":-1.1,\"derivative\":0,\"value\":0.044},\
             {\"location\":0.25,\"derivative\":0,\"value\":\
             {\"coordinate\":\"velors:density/ridges_folded\",\
             \"points\":[\
             {\"location\":-1,\"derivative\":0.5,\"value\":-0.3},\
             {\"location\":1,\"derivative\":0.007000001,\
             \"value\":0.060000002}]}}]}}"
        );
        // Structural pin for all three tables, not just PIN:
        // exactly one root wrapper, one bare `coordinate`
        // object per node, one `location` per point — a child
        // wrapper creeping back in breaks the first count.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            let json = spline_json(nodes, 0);
            assert_eq!(json.matches("\"type\":\"spline\"").count(), 1);
            assert_eq!(json.matches("\"coordinate\":").count(), nodes.len());
            assert_eq!(
                json.matches("\"location\":").count(),
                nodes.iter().map(|(_, pts)| pts.len()).sum::<usize>()
            );
        }
        // Negative control against the vendored decoder: the
        // same PIN table with a WRAPPED child must be rejected
        // by Horizon's registry (its `spline()` requires
        // `coordinate` where the wrapper puts `type`), with the
        // coordinate roots registered so the wrapper is the
        // only possible cause.
        {
            use std::collections::BTreeMap;
            let wrapped = "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
                \"velors:density/continents\",\"points\":[\
                {\"location\":0.25,\"derivative\":0,\"value\":\
                {\"type\":\"spline\",\"spline\":{\"coordinate\":\
                \"velors:density/ridges_folded\",\"points\":[\
                {\"location\":-1,\"derivative\":0.5,\"value\":-0.3},\
                {\"location\":1,\"derivative\":0,\"value\":0.06}]}}}]}}";
            let densities: BTreeMap<String, String> = SPLINE_COORDINATE_REFS
                .iter()
                .map(|name| (name.to_string(), "0".to_string()))
                .chain([("velors:density/wrapped".to_string(), wrapped.to_string())])
                .collect();
            assert!(
                horizon_world::worldgen::density::DensityRegistry::from_json(
                    &BTreeMap::new(),
                    &densities,
                )
                .is_err(),
                "wrapped child spline must be rejected by Horizon decoder"
            );
        }
        // Drift guard: compile all three tables' JSON through
        // Horizon's DensityRegistry + DensityCompiler exactly as
        // density.rs does (coordinate roots as constants here),
        // and assert the JSON encoding samples identically to
        // the live SplineSampler encoding at every probe.
        use std::collections::BTreeMap;
        let tables: [(&str, &[(usize, &[(f64, f64, f64, i32)])], usize); 3] = [
            ("velors:density/offset", OFFSET_NODES, OFFSET_ROOT),
            ("velors:density/factor", FACTOR_NODES, FACTOR_ROOT),
            ("velors:density/jaggedness", JAGGEDNESS_NODES, JAGGEDNESS_ROOT),
        ];
        // Interior probes plus exact node-location boundaries
        // on every coordinate (continents -0.19/-0.16/-0.15/
        // 0.03/0.25/0.65, erosion -0.85/-0.5775/-0.375/0.45/
        // 0.62, ridges -0.05/0.01/0.1, ridges_folded
        // 0.19999999/0.44999996/0.5954547/0.6054547), where
        // Horizon's binary search picks the segment to the
        // right of the point — a boundary off-by-one in either
        // encoding shows up here, not just in the interior.
        let probes: [[f64; 4]; 14] = [
            [-1.1, 0.0, 0.0, 0.0],
            [-0.8, 0.0, 0.0, 1.0],
            [-0.16, -0.4, 0.3, -0.2],
            [0.0, 0.0, 0.0, 0.0],
            [0.03, -0.9, 0.0, 0.8],
            [0.5, -0.5, 0.3, -0.2],
            [1.0, 1.0, 1.0, 1.0],
            [2.0, -1.0, 0.0, 0.5],
            [-0.19, -0.85, -0.05, -1.0],
            [-0.15, -0.5775, 0.01, 0.5954547],
            [0.25, 0.45, 0.1, 0.6054547],
            [0.65, -0.375, -0.01, 0.44999996],
            [-0.11, 0.62, 0.2, 0.19999999],
            [0.06, 0.58, 0.05, 0.7],
        ];
        for coords in probes {
            let mut densities: BTreeMap<String, String> = SPLINE_COORDINATE_REFS
                .iter()
                .zip(coords)
                .map(|(name, coord)| {
                    // Graph coordinate roots yield f32, as does
                    // eval_spline_f32's cast.
                    (name.to_string(), format!("{}", coord as f32))
                })
                .collect();
            for (name, nodes, root) in tables {
                densities.insert(name.to_string(), spline_json(nodes, root));
            }
            let registry = horizon_world::worldgen::density::DensityRegistry::from_json(
                &BTreeMap::new(),
                &densities,
            )
            .expect("spline JSON decodes in Horizon registry");
            let ids: Vec<_> = tables
                .iter()
                .map(|(name, _, _)| registry.value(name).expect("spline root registered"))
                .collect();
            let mut compiler =
                horizon_core::density::graph::DensityCompiler::new_seeded(
                    registry.into_graph(),
                    0,
                    false,
                );
            for ((name, nodes, root), id) in tables.iter().zip(ids) {
                let sampler = compiler
                    .get_sampler(id)
                    .expect("spline JSON compiles in Horizon graph");
                let via_json = sampler
                    .sample_value(&mut SamplerContext::default(), [0, 0, 0])
                    .expect("constant coordinates cannot fail") as f64;
                let via_sampler = eval_spline_f32(nodes, *root, coords);
                assert!(
                    (via_json - via_sampler).abs() < 1e-6,
                    "{name} {coords:?}: JSON {via_json} vs SplineSampler {via_sampler}"
                );
            }
        }
    }

    #[test]
    fn bh_terrain_splines_json_numbers_parse_to_sampler_f32_exactly() {
        // Horizon's decoder parses each emitted number's text
        // directly to f32 (`float()` in vendored density.rs),
        // while the SplineSampler encoding casts the f64 table
        // value to f32. `spline_json` therefore emits the
        // cast's f32 `Display`: pin that every checked-in
        // location/derivative/value parses back to exactly
        // the cast, so production (`spline_json` via
        // density.rs) and the reference sampler agree bit for
        // bit on spline constants, not just within 1e-6.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            for (_, points) in nodes {
                for &(location, derivative, value, _) in *points {
                    for number in [location, derivative, value] {
                        let parsed: f32 = spline_json_number(number)
                            .parse()
                            .expect("emitted number is valid JSON number text");
                        assert_eq!(
                            parsed.to_bits(),
                            (number as f32).to_bits(),
                            "{number} via JSON text vs cast"
                        );
                    }
                }
            }
        }
        // Regression: exact f32 midpoints. 1 + 2^-24 casts
        // ties-to-even to 1.0, but the old f64-`Display`
        // emission (`1.0000000596046448`) parsed to the next
        // f32 up — one ulp of drift between the encodings.
        // The negative midpoint mirrors it. Both must now
        // emit the cast itself, in the helper and in a whole
        // spline, matching what `eval_spline_f32` samples.
        for midpoint in [1.000000059604644775390625, -1.000000059604644775390625] {
            let via_f64_text: f32 = format!("{midpoint}").parse().unwrap();
            assert_ne!(
                via_f64_text.to_bits(),
                (midpoint as f32).to_bits(),
                "midpoint {midpoint} must expose the old double-rounding"
            );
            let parsed: f32 = spline_json_number(midpoint).parse().unwrap();
            assert_eq!(parsed.to_bits(), (midpoint as f32).to_bits());
        }
        static MIDPOINT: &[(usize, &[(f64, f64, f64, i32)])] = &[(
            0,
            &[
                (0.0, 0.0, 1.000000059604644775390625, -1),
                (1.0, 0.0, 2.0, -1),
            ],
        )];
        assert!(
            spline_json(MIDPOINT, 0).contains("\"value\":1}"),
            "midpoint leaf must emit the f32 cast: {}",
            spline_json(MIDPOINT, 0)
        );
        assert_eq!(eval_spline_f32(MIDPOINT, 0, [0.0; 4]), 1.0);
        // Zero fast path in `write_spline_json_number`: it
        // bypasses the f32 `Display` formatter for the many
        // zero derivatives, so pin byte-identity with that
        // formatter where it could diverge — signed zero and
        // a tiny finite f64 underflowing the cast to a signed
        // zero. Dropping the sign would still parse to a zero
        // of equal value but different bits than the sampler
        // encoding's cast, and different production bytes.
        for (number, expected) in
            [(0.0, "0"), (-0.0, "-0"), (1e-50, "0"), (-1e-50, "-0")]
        {
            assert_eq!(spline_json_number(number), expected, "{number}");
            assert_eq!(expected, format!("{}", number as f32), "{number}");
            assert_eq!(
                spline_json_number(number).parse::<f32>().unwrap().to_bits(),
                (number as f32).to_bits(),
                "{number} via JSON text vs cast"
            );
        }
        // The same signed zero through a whole spline, not
        // just the helper: a `-0.0` derivative emits `-0`.
        static SIGNED_ZERO_DERIVATIVE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, -0.0, 1.0, -1), (1.0, 0.0, 2.0, -1)])];
        assert!(
            spline_json(SIGNED_ZERO_DERIVATIVE, 0).contains("\"derivative\":-0"),
            "signed-zero derivative must emit -0: {}",
            spline_json(SIGNED_ZERO_DERIVATIVE, 0)
        );
    }

    #[test]
    fn bh_terrain_splines_json_common_numbers_fast_path_byte_identical() {
        // `write_spline_json_number` bypasses the f32 `Display`
        // formatter for the cast values `1`, `-1`, and `0.5`
        // (128 of the 1175 numbers the checked-in tables emit),
        // so pin byte-identity with that formatter — including
        // f64 inputs that only round to a fast-path value at
        // the cast (the exact midpoints 1 + 2^-24 and
        // 0.5 + 2^-25 cast ties-to-even onto `1`/`0.5`), where
        // judging the f64 instead of the cast would emit the
        // long midpoint text and drift from the sampler cast.
        for (number, expected) in [
            (1.0, "1"),
            (-1.0, "-1"),
            (0.5, "0.5"),
            (1.000000059604644775390625, "1"),
            (-1.000000059604644775390625, "-1"),
            (0.5000000298023223876953125, "0.5"),
        ] {
            assert_eq!(spline_json_number(number), expected, "{number}");
            assert_eq!(expected, format!("{}", number as f32), "{number}");
            assert_eq!(
                spline_json_number(number).parse::<f32>().unwrap().to_bits(),
                (number as f32).to_bits(),
                "{number} via JSON text vs cast"
            );
        }
        // Near misses one f32 step away must not collapse onto
        // a fast-path string: they still emit the formatter's
        // text for their own cast.
        for number in [
            0.999999940395355224609375,
            1.00000011920928955078125,
            -1.00000011920928955078125,
            0.500000059604644775390625,
        ] {
            assert_eq!(
                spline_json_number(number),
                format!("{}", number as f32),
                "{number}"
            );
            assert!(
                !["1", "-1", "0.5"].contains(&spline_json_number(number).as_str()),
                "{number} must not emit a fast-path string"
            );
        }
        // The same values through a whole spline, not just the
        // helper: locations -1/1, derivative 0.5, leaf value 1.
        static COMMON: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(-1.0, 0.5, 1.0, -1), (1.0, 0.0, -1.0, -1)])];
        assert_eq!(
            spline_json(COMMON, 0),
            "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
             \"velors:density/continents\",\"points\":[\
             {\"location\":-1,\"derivative\":0.5,\"value\":1},\
             {\"location\":1,\"derivative\":0,\"value\":-1}]}}"
        );
    }

    #[test]
    fn bh_terrain_splines_json_next_common_numbers_fast_path_byte_identical() {
        // `write_spline_json_number` also bypasses the f32
        // `Display` formatter for the next most emitted cast
        // values (`-0.4`/`0.01`/`0.4`/`0.2`/`6.3`, 159 of the
        // 1175 numbers the checked-in tables emit), so pin
        // byte-identity with that formatter — including f64
        // inputs offset from the cast value by less than half
        // an f32 ulp, which only round onto the fast-path
        // value at the cast: judging the f64 instead of the
        // cast would emit their long text and drift from the
        // sampler cast.
        for (number, expected) in [
            (-0.4, "-0.4"),
            (0.01, "0.01"),
            (0.4, "0.4"),
            (0.2, "0.2"),
            (6.3, "6.3"),
            (-0.400000001, "-0.4"),
            (0.0100000001, "0.01"),
            (0.399999999, "0.4"),
            (0.200000001, "0.2"),
            (6.30000001, "6.3"),
        ] {
            assert_eq!(spline_json_number(number), expected, "{number}");
            assert_eq!(expected, format!("{}", number as f32), "{number}");
            assert_eq!(
                spline_json_number(number).parse::<f32>().unwrap().to_bits(),
                (number as f32).to_bits(),
                "{number} via JSON text vs cast"
            );
        }
        // Near misses one f32 step away must not collapse onto
        // a fast-path string: they still emit the formatter's
        // text for their own cast.
        for cast in [-0.4f32, 0.01, 0.4, 0.2, 6.3] {
            for step in [-1i64, 1] {
                let near = f32::from_bits((cast.to_bits() as i64 + step) as u32);
                let number = near as f64;
                assert_eq!(
                    spline_json_number(number),
                    format!("{near}"),
                    "{number} one f32 step from {cast}"
                );
                assert!(
                    !["-0.4", "0.01", "0.4", "0.2", "6.3"]
                        .contains(&spline_json_number(number).as_str()),
                    "{number} must not emit a fast-path string"
                );
            }
        }
        // The same values through a whole spline, not just the
        // helper: locations -0.4/0.4, derivatives 0.01/6.3,
        // leaf values 0.2/6.3.
        static NEXT_COMMON: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(-0.4, 0.01, 0.2, -1), (0.4, 6.3, 6.3, -1)])];
        assert_eq!(
            spline_json(NEXT_COMMON, 0),
            "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
             \"velors:density/continents\",\"points\":[\
             {\"location\":-0.4,\"derivative\":0.01,\"value\":0.2},\
             {\"location\":0.4,\"derivative\":6.3,\"value\":6.3}]}}"
        );
    }

    #[test]
    fn bh_terrain_splines_json_third_common_numbers_fast_path_byte_identical() {
        // `write_spline_json_number` also bypasses the f32
        // `Display` formatter for the next most emitted cast
        // values (`0.1`/`-0.1`/`0.05`/`0.03`/`-0.2`, 106 of
        // the 1175 numbers the checked-in tables emit), so pin
        // byte-identity with that formatter — including f64
        // inputs offset from the cast value by less than half
        // an f32 ulp, which only round onto the fast-path
        // value at the cast: judging the f64 instead of the
        // cast would emit their long text and drift from the
        // sampler cast.
        for (number, expected) in [
            (0.1, "0.1"),
            (-0.1, "-0.1"),
            (0.05, "0.05"),
            (0.03, "0.03"),
            (-0.2, "-0.2"),
            (0.100000001, "0.1"),
            (-0.099999999, "-0.1"),
            (0.0500000005, "0.05"),
            (0.0300000001, "0.03"),
            (-0.200000001, "-0.2"),
        ] {
            assert_eq!(spline_json_number(number), expected, "{number}");
            assert_eq!(expected, format!("{}", number as f32), "{number}");
            assert_eq!(
                spline_json_number(number).parse::<f32>().unwrap().to_bits(),
                (number as f32).to_bits(),
                "{number} via JSON text vs cast"
            );
        }
        // Near misses one f32 step away must not collapse onto
        // any fast-path string: they still emit the formatter's
        // text for their own cast.
        for cast in [0.1f32, -0.1, 0.05, 0.03, -0.2] {
            for step in [-1i64, 1] {
                let near = f32::from_bits((cast.to_bits() as i64 + step) as u32);
                let number = near as f64;
                assert_eq!(
                    spline_json_number(number),
                    format!("{near}"),
                    "{number} one f32 step from {cast}"
                );
                assert!(
                    ![
                        "0", "-0", "1", "-1", "0.5", "-0.4", "0.01", "0.4", "0.2",
                        "6.3", "0.1", "-0.1", "0.05", "0.03", "-0.2",
                    ]
                    .contains(&spline_json_number(number).as_str()),
                    "{number} must not emit a fast-path string"
                );
            }
        }
        // The same values through a whole spline, not just the
        // helper: locations -0.2/0.1, derivatives 0.03/-0.1,
        // leaf values 0.05/-0.2.
        static THIRD_COMMON: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(-0.2, 0.03, 0.05, -1), (0.1, -0.1, -0.2, -1)])];
        assert_eq!(
            spline_json(THIRD_COMMON, 0),
            "{\"type\":\"spline\",\"spline\":{\"coordinate\":\
             \"velors:density/continents\",\"points\":[\
             {\"location\":-0.2,\"derivative\":0.03,\"value\":0.05},\
             {\"location\":0.1,\"derivative\":-0.1,\"value\":-0.2}]}}"
        );
    }

    #[test]
    fn bh_terrain_splines_malformed_tables_panic_in_both_encodings() {
        // Zero points: Horizon's multipoint/decoder reject it,
        // so both encodings panic here instead of one emitting
        // registry-rejecting JSON. Child below -1: malformed,
        // never silently a leaf constant in either encoding.
        static EMPTY: &[(usize, &[(f64, f64, f64, i32)])] = &[(0, &[])];
        static BAD_CHILD: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0, -2), (1.0, 0.0, 2.0, -1)])];
        for table in [EMPTY, BAD_CHILD] {
            assert!(std::panic::catch_unwind(|| horizon_spline(table, 0)).is_err());
            assert!(std::panic::catch_unwind(|| spline_json(table, 0)).is_err());
        }
        // Non-finite numbers panic in BOTH encodings: `NaN`/
        // `inf` text is not JSON, so `spline_json` panics
        // instead of returning a string Horizon's registry
        // can only reject — and `horizon_spline`/`eval_spline`
        // must panic too, not convert the table into a sampler
        // that silently samples garbage (the divergence this
        // pins). A child point's dummy `value` is never
        // emitted or converted, so a NaN dummy is ignored by
        // both encodings.
        static NAN_LOCATION: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(f64::NAN, 0.0, 1.0, -1), (1.0, 0.0, 2.0, -1)])];
        static INF_DERIVATIVE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, f64::INFINITY, 1.0, -1), (1.0, 0.0, 2.0, -1)])];
        static NEG_INF_VALUE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, f64::NEG_INFINITY, -1), (1.0, 0.0, 2.0, -1)])];
        for table in [NAN_LOCATION, INF_DERIVATIVE, NEG_INF_VALUE] {
            assert!(std::panic::catch_unwind(|| spline_json(table, 0)).is_err());
            assert!(std::panic::catch_unwind(|| horizon_spline(table, 0)).is_err());
            assert!(
                std::panic::catch_unwind(|| eval_spline(table, 0, [0.0; 4])).is_err()
            );
        }
        static NAN_DUMMY: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, f64::NAN, 1), (1.0, 0.0, 2.0, -1)]),
            (1, &[(0.0, 0.0, 4.0, -1), (1.0, 0.0, 4.0, -1)]),
        ];
        static ZERO_DUMMY: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 0.0, 1), (1.0, 0.0, 2.0, -1)]),
            (1, &[(0.0, 0.0, 4.0, -1), (1.0, 0.0, 4.0, -1)]),
        ];
        assert_eq!(spline_json(NAN_DUMMY, 0), spline_json(ZERO_DUMMY, 0));
        // The NaN dummy is ignored by the sampler encoding
        // too: identical evaluation to the zero dummy.
        for coords in [[0.0; 4], [0.5, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]] {
            assert_eq!(
                eval_spline(NAN_DUMMY, 0, coords),
                eval_spline(ZERO_DUMMY, 0, coords),
                "coords {coords:?}"
            );
        }
        // A finite value beyond f32 range still emits valid
        // JSON number text (its f64 form, which the decoder
        // parses to the infinite f32 the cast yields) — never
        // the invalid token `inf` — and still converts in the
        // sampler encoding: the finite check must not
        // over-reject what both encodings represent as the
        // same infinite f32.
        static HUGE_VALUE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1e40, -1), (1.0, 0.0, 2.0, -1)])];
        let huge = spline_json(HUGE_VALUE, 0);
        assert!(!huge.contains("inf") && !huge.contains("NaN"), "{huge}");
        assert_eq!(
            spline_json_number(1e40).parse::<f32>().unwrap().to_bits(),
            (1e40f64 as f32).to_bits()
        );
        assert!(matches!(
            horizon_spline(HUGE_VALUE, 0),
            CubicSpline::Multipoint(_)
        ));
    }

    #[test]
    fn bh_wave5_table_shape_counts_and_coordinates() {
        // Runtime mirror of the const asserts, with the exact
        // transcription fingerprint: nodes/points/child refs and
        // which coordinates each table actually reads (OFFSET
        // never reads ridges, index 2 — only ridges_folded).
        let shape = |nodes: &[(usize, &[(f64, f64, f64, i32)])]| {
            let points: usize = nodes.iter().map(|(_, pts)| pts.len()).sum();
            let child_refs = nodes
                .iter()
                .flat_map(|(_, pts)| pts.iter())
                .filter(|point| point.3 >= 0)
                .count();
            let mut coordinates: Vec<usize> =
                nodes.iter().map(|(coordinate, _)| *coordinate).collect();
            coordinates.sort_unstable();
            coordinates.dedup();
            (nodes.len(), points, child_refs, coordinates)
        };
        assert_eq!(shape(OFFSET_NODES), (53, 253, 52, vec![0, 1, 3]));
        assert_eq!(shape(FACTOR_NODES), (49, 134, 48, vec![0, 1, 2, 3]));
        assert_eq!(shape(JAGGEDNESS_NODES), (16, 43, 15, vec![0, 1, 2, 3]));
        assert!(table_is_tree(OFFSET_NODES, OFFSET_ROOT));
        // The const check itself rejects the failure modes it
        // claims to lock: detached cycle, duplicate reference,
        // non-increasing locations, non-dummy child value.
        static DETACHED: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 1.0, -1)]),
            (0, &[(0.0, 0.0, 0.0, 2), (1.0, 0.0, 1.0, -1)]),
            (0, &[(0.0, 0.0, 0.0, 1), (1.0, 0.0, 1.0, -1)]),
        ];
        assert!(!table_is_tree(DETACHED, 0));
        static DUPLICATE: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 0.0, 1), (1.0, 0.0, 0.0, 1)]),
            (0, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 1.0, -1)]),
        ];
        assert!(!table_is_tree(DUPLICATE, 0));
        static FLAT: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 0.0, -1), (0.0, 0.0, 1.0, -1)])];
        assert!(!table_is_tree(FLAT, 0));
        static NON_DUMMY: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 9.0, 1), (1.0, 0.0, 1.0, -1)]),
            (0, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 1.0, -1)]),
        ];
        assert!(!table_is_tree(NON_DUMMY, 0));
    }

    #[test]
    fn bh_wave5_eval_coordinate_order_and_child_dummy_value() {
        // Each coordinate index reads its own `coords` entry:
        // a 0->2 smoothstep on coordinate k, probed at 0.25 on
        // that entry and junk elsewhere, is 0.3125 for every k.
        static BY_COORDINATE: [&[(usize, &[(f64, f64, f64, i32)])]; 4] = [
            &[(0, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 2.0, -1)])],
            &[(1, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 2.0, -1)])],
            &[(2, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 2.0, -1)])],
            &[(3, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 2.0, -1)])],
        ];
        for (coordinate, table) in BY_COORDINATE.iter().enumerate() {
            let mut coords = [9.0; 4];
            coords[coordinate] = 0.25;
            assert!(
                (eval_spline(table, 0, coords) - 0.3125).abs() < 1e-6,
                "coordinate {coordinate}"
            );
        }
        // A child point's `value` field is ignored by BOTH
        // encodings: changing it changes neither eval nor JSON.
        static DUMMY_A: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 0.0, 1), (1.0, 0.0, 2.0, -1)]),
            (1, &[(0.0, 0.0, 4.0, -1), (1.0, 0.0, 4.0, -1)]),
        ];
        static DUMMY_B: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 99.0, 1), (1.0, 0.0, 2.0, -1)]),
            (1, &[(0.0, 0.0, 4.0, -1), (1.0, 0.0, 4.0, -1)]),
        ];
        assert_eq!(
            eval_spline(DUMMY_A, 0, [0.0, 0.5, 0.0, 0.0]),
            eval_spline(DUMMY_B, 0, [0.0, 0.5, 0.0, 0.0])
        );
        assert_eq!(spline_json(DUMMY_A, 0), spline_json(DUMMY_B, 0));
    }

    #[test]
    fn bh_wave5_eval_panic_restores_coordinates() {
        // Malformed ad-hoc table (coordinate 9 has no supplied
        // input) panics while compiling its sampler; the
        // thread-local coordinates must be restored to the
        // outer value, not leak this call's coords.
        static BAD_COORDINATE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(9, &[(0.0, 0.0, 0.0, -1), (1.0, 0.0, 1.0, -1)])];
        let sentinel = [7.0f32, 8.0, 9.0, 10.0];
        COORDS.with(|cell| cell.set(sentinel));
        let outcome = std::panic::catch_unwind(|| {
            eval_spline(BAD_COORDINATE, 0, [0.25, 0.0, 0.0, 0.0])
        });
        assert!(outcome.is_err(), "coordinate 9 must panic");
        assert_eq!(COORDS.with(|cell| cell.get()), sentinel);
        // And the cached path still evaluates correctly after.
        assert!((eval_offset([-1.1, 0.0, 0.0, 0.0]) - (OFFSET_CONST + 0.044)).abs() < 1e-6);
        assert_eq!(COORDS.with(|cell| cell.get()), sentinel);
    }

    #[test]
    fn bh_terrain_splines_coordinate_refs_pinned_to_density_roots() {
        // `density.rs` registers the four climate roots under
        // literal names (it does not read this constant outside
        // its tests), so a rename/reorder here would silently
        // point every spline node at an unregistered or wrong
        // coordinate and only fail when the registry compiles.
        // Pin the exact names in table coordinate order, and
        // that FACTOR (the one table reading all four
        // coordinates) emits each of them.
        assert_eq!(
            SPLINE_COORDINATE_REFS,
            [
                "velors:density/continents",
                "velors:density/erosion",
                "velors:density/ridges",
                "velors:density/ridges_folded",
            ]
        );
        let factor_json = spline_json(FACTOR_NODES, FACTOR_ROOT);
        for name in SPLINE_COORDINATE_REFS {
            assert!(
                factor_json.contains(&format!("\"coordinate\":\"{name}\"")),
                "factor JSON missing coordinate {name}"
            );
        }
        // OFFSET never reads ridges (index 2): its JSON must
        // not reference that root at all.
        assert!(
            !spline_json(OFFSET_NODES, OFFSET_ROOT)
                .contains("\"coordinate\":\"velors:density/ridges\""),
            "offset JSON must not reference ridges"
        );
    }

    #[test]
    fn bh_terrain_splines_table_fingerprint_is_sensitive() {
        // Runtime mirror of the const pins, plus sensitivity:
        // a one-ulp value change, a derivative change, and a
        // child-index change must each move the fingerprint,
        // so the const assert cannot be vacuous.
        assert_eq!(table_fingerprint(OFFSET_NODES), 0xffc0_b89f_8844_5ac1);
        assert_eq!(table_fingerprint(FACTOR_NODES), 0x9eab_7a43_1fc3_21ab);
        assert_eq!(table_fingerprint(JAGGEDNESS_NODES), 0xe2df_2d10_785c_7272);
        static BASE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0, -1), (1.0, 0.5, 2.0, -1)])];
        static VALUE_ULP: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0000000000000002, -1), (1.0, 0.5, 2.0, -1)])];
        static DERIVATIVE: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0, -1), (1.0, 0.5000000000000001, 2.0, -1)])];
        static CHILD: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0, 0), (1.0, 0.5, 2.0, -1)])];
        for mutated in [VALUE_ULP, DERIVATIVE, CHILD] {
            assert_ne!(table_fingerprint(BASE), table_fingerprint(mutated));
        }
    }

    #[test]
    fn bh_terrain_splines_nesting_bounded_at_horizon_256() {
        // Horizon rejects spline nesting past 256 levels in
        // both `CubicSpline::multipoint` (depth > 256, counting
        // only multipoint levels) and the datapack decoder's
        // `spline()` (depth > 256, counting a leaf constant as
        // a level too). Both encodings here must enforce their
        // bound on the way down: exactly 256 nested nodes
        // convert, 257 panic; JSON emits at most 255 (the
        // decoder test below proves 255 decodes and 256 was
        // emitted-but-undecodable); and a cyclic ad-hoc table
        // panics instead of recursing until the stack overflows
        // (an abort `catch_unwind` could not contain).
        let chain = |levels: usize| -> Vec<(usize, &'static [(f64, f64, f64, i32)])> {
            (0..levels)
                .map(|node| {
                    let child = if node + 1 < levels {
                        (node + 1) as i32
                    } else {
                        -1
                    };
                    let points: &'static [(f64, f64, f64, i32)] = Box::leak(
                        vec![(0.0, 0.0, 0.0, child), (1.0, 0.0, 1.0, -1)]
                            .into_boxed_slice(),
                    );
                    (0, points)
                })
                .collect()
        };
        let at_limit = chain(256);
        assert!(matches!(
            horizon_spline(&at_limit, 0),
            CubicSpline::Multipoint(_)
        ));
        assert!(std::panic::catch_unwind(|| spline_json(&at_limit, 0)).is_err());
        assert_eq!(
            spline_json(&chain(255), 0).matches("\"coordinate\":").count(),
            255
        );
        let over_limit = chain(257);
        assert!(std::panic::catch_unwind(|| horizon_spline(&over_limit, 0)).is_err());
        assert!(std::panic::catch_unwind(|| spline_json(&over_limit, 0)).is_err());
        static CYCLIC: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 0.0, 0), (1.0, 0.0, 1.0, -1)])];
        assert!(std::panic::catch_unwind(|| horizon_spline(CYCLIC, 0)).is_err());
        assert!(std::panic::catch_unwind(|| spline_json(CYCLIC, 0)).is_err());
        assert!(std::panic::catch_unwind(|| eval_spline(CYCLIC, 0, [0.0; 4])).is_err());
    }

    #[test]
    fn bh_terrain_splines_json_255_nodes_decode_256_panics() {
        // Regression: `spline_json` used `horizon_spline`'s
        // 256-node bound, but Horizon's decoder counts a leaf
        // constant as a nesting level (`spline()` recurses on
        // every point `value` and checks depth > 256 before
        // the constant case), so the emitted 256-node document
        // was rejected by the registry even decoded as a
        // top-level density function — emitted JSON the
        // decoder can only reject, which this file's contract
        // panics on instead. 255 nodes must decode through
        // the real registry path; 256 must panic at emission.
        let chain = |levels: usize| -> Vec<(usize, &'static [(f64, f64, f64, i32)])> {
            (0..levels)
                .map(|node| {
                    let child = if node + 1 < levels {
                        (node + 1) as i32
                    } else {
                        -1
                    };
                    let points: &'static [(f64, f64, f64, i32)] = Box::leak(
                        vec![(0.0, 0.0, 0.0, child), (1.0, 0.0, 1.0, -1)]
                            .into_boxed_slice(),
                    );
                    (0, points)
                })
                .collect()
        };
        use std::collections::BTreeMap;
        let densities: BTreeMap<String, String> = SPLINE_COORDINATE_REFS
            .iter()
            .map(|name| (name.to_string(), "0".to_string()))
            .collect();
        let mut registry = horizon_world::worldgen::density::DensityRegistry::from_json(
            &BTreeMap::new(),
            &densities,
        )
        .expect("coordinate roots register");
        let at_json_limit = spline_json(&chain(255), 0);
        registry
            .decode_functions(&[&at_json_limit])
            .expect("255-node spline JSON decodes at top level");
        assert!(
            std::panic::catch_unwind(|| spline_json(&chain(256), 0)).is_err(),
            "256-node spline JSON must panic, not emit undecodable JSON"
        );
        // The sampler encoding keeps Horizon's multipoint
        // bound: 256 nodes still convert there.
        assert!(matches!(
            horizon_spline(&chain(256), 0),
            CubicSpline::Multipoint(_)
        ));
    }

    #[test]
    fn bh_terrain_splines_shared_child_converted_once_not_exponentially() {
        // Regression: a DAG-shaped ad-hoc table (every node's
        // two points both name the next node) is in contract —
        // every child index is in range — but per-reference
        // reconversion made `horizon_spline` (and therefore
        // `eval_spline`'s sampler compile) do 2^levels
        // conversions for `levels` nodes: this 64-node table
        // hung/OOMed instead of converting. Shared children
        // must convert once and be `Arc`-shared, which is also
        // what Horizon's compiler dedups on. The leaf is the
        // constant 3 with zero derivatives throughout, so the
        // whole spline evaluates to exactly 3 at any input.
        const LEVELS: usize = 64;
        let dag: Vec<(usize, &'static [(f64, f64, f64, i32)])> = (0..LEVELS)
            .map(|node| {
                let points: &'static [(f64, f64, f64, i32)] = if node + 1 < LEVELS {
                    let child = (node + 1) as i32;
                    Box::leak(
                        vec![(0.0, 0.0, 0.0, child), (1.0, 0.0, 0.0, child)]
                            .into_boxed_slice(),
                    )
                } else {
                    Box::leak(
                        vec![(0.0, 0.0, 3.0, -1), (1.0, 0.0, 3.0, -1)].into_boxed_slice(),
                    )
                };
                (0, points)
            })
            .collect();
        assert!(matches!(
            horizon_spline(&dag, 0),
            CubicSpline::Multipoint(_)
        ));
        for continents in [-2.0, 0.0, 0.5, 1.0, 2.0] {
            assert_eq!(
                eval_spline(&dag, 0, [continents, 0.0, 0.0, 0.0]),
                3.0,
                "continents {continents}"
            );
        }
    }

    #[test]
    fn bh_terrain_splines_json_shared_child_written_per_reference() {
        // Regression for the single-buffer `spline_json`
        // writer: it must emit a shared (DAG) child once per
        // referencing point — JSON has no sharing to dedupe
        // into — with byte-identical output to the old
        // recursive `format!`/`join` form, commas included.
        // A writer that memoised, truncated, or misplaced a
        // separator around the second reference fails here;
        // the checked-in tables are trees, so no existing pin
        // covered a repeated child in JSON.
        static SHARED: &[(usize, &[(f64, f64, f64, i32)])] = &[
            (0, &[(0.0, 0.0, 0.0, 1), (1.0, 0.0, 0.0, 1)]),
            (3, &[(-1.0, 0.5, -0.3, -1), (1.0, 0.0, 0.06, -1)]),
        ];
        let child = "{\"coordinate\":\"velors:density/ridges_folded\",\
            \"points\":[{\"location\":-1,\"derivative\":0.5,\"value\":-0.3},\
            {\"location\":1,\"derivative\":0,\"value\":0.06}]}";
        assert_eq!(
            spline_json(SHARED, 0),
            format!(
                "{{\"type\":\"spline\",\"spline\":\
                 {{\"coordinate\":\"velors:density/continents\",\"points\":[\
                 {{\"location\":0,\"derivative\":0,\"value\":{child}}},\
                 {{\"location\":1,\"derivative\":0,\"value\":{child}}}]}}}}"
            )
        );
        assert_eq!(spline_json(SHARED, 0).matches("\"coordinate\":").count(), 3);
    }

    #[test]
    fn bh_terrain_splines_json_dag_expansion_bounded_not_exponential() {
        // Regression: the same 64-node shared-child DAG that
        // `horizon_spline` converts once per node (Arc cache)
        // expands per reference in JSON — 2^64 emitted nodes.
        // `spline_json` must panic at the size guard after a
        // bounded buffer instead of hanging/OOMing on an
        // in-contract table. The checked-in tables stay far
        // under the guard, so production bytes are unchanged.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            assert!(spline_json(nodes, 0).len() < MAX_SPLINE_JSON_BYTES);
        }
        const LEVELS: usize = 64;
        let dag: Vec<(usize, &'static [(f64, f64, f64, i32)])> = (0..LEVELS)
            .map(|node| {
                let points: &'static [(f64, f64, f64, i32)] = if node + 1 < LEVELS {
                    let child = (node + 1) as i32;
                    Box::leak(
                        vec![(0.0, 0.0, 0.0, child), (1.0, 0.0, 0.0, child)]
                            .into_boxed_slice(),
                    )
                } else {
                    Box::leak(
                        vec![(0.0, 0.0, 3.0, -1), (1.0, 0.0, 3.0, -1)].into_boxed_slice(),
                    )
                };
                (0, points)
            })
            .collect();
        assert!(matches!(
            horizon_spline(&dag, 0),
            CubicSpline::Multipoint(_)
        ));
        assert!(std::panic::catch_unwind(|| spline_json(&dag, 0)).is_err());
    }

    #[test]
    fn bh_terrain_splines_locations_strictly_increasing_after_f32_cast() {
        // Regression: neither encoding checked location order
        // for ad-hoc tables, so a duplicate or decreasing pair
        // built a zero-width Hermite segment sampled as a
        // division by that width. The subtle case is f64
        // locations that ARE strictly increasing but collapse
        // to one f32 (1.0 and 1 + 2^-30): an f64-only order
        // check passes them, yet both encodings sample the
        // same f32 location twice. All must panic in both
        // encodings (and through `eval_spline`), like the
        // other malformed-table rejections above.
        assert!(1.0f64 < 1.000000000931322574615478515625);
        assert_eq!(
            (1.0f64 as f32).to_bits(),
            (1.000000000931322574615478515625f64 as f32).to_bits(),
            "collapsed pair must share one f32, or this test is vacuous"
        );
        static DUPLICATE: &[(usize, &[(f64, f64, f64, i32)])] = &[(
            0,
            &[(0.0, 0.0, 0.0, -1), (0.0, 0.0, 1.0, -1), (1.0, 0.0, 2.0, -1)],
        )];
        static DECREASING: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(1.0, 0.0, 0.0, -1), (0.0, 0.0, 1.0, -1)])];
        static COLLAPSED: &[(usize, &[(f64, f64, f64, i32)])] = &[(
            0,
            &[
                (1.0, 0.0, 0.0, -1),
                (1.000000000931322574615478515625, 0.0, 1.0, -1),
            ],
        )];
        static SIGNED_ZERO: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(-0.0, 0.0, 0.0, -1), (0.0, 0.0, 1.0, -1)])];
        for table in [DUPLICATE, DECREASING, COLLAPSED, SIGNED_ZERO] {
            assert!(std::panic::catch_unwind(|| horizon_spline(table, 0)).is_err());
            assert!(std::panic::catch_unwind(|| spline_json(table, 0)).is_err());
            assert!(
                std::panic::catch_unwind(|| eval_spline(table, 0, [0.0; 4])).is_err()
            );
        }
        // Close but distinct after the cast (1.0 and the next
        // f32 up, 1 + 2^-23) still converts, emits, and
        // evaluates: the check rejects zero width, not narrow
        // segments.
        static CLOSE: &[(usize, &[(f64, f64, f64, i32)])] = &[(
            0,
            &[(1.0, 0.0, 0.0, -1), (1.00000011920928955078125, 0.0, 1.0, -1)],
        )];
        assert!(matches!(
            horizon_spline(CLOSE, 0),
            CubicSpline::Multipoint(_)
        ));
        assert!(spline_json(CLOSE, 0).contains("\"coordinate\":"));
        assert!(eval_spline(CLOSE, 0, [1.0, 0.0, 0.0, 0.0]).is_finite());
        // The checked-in tables satisfy the cast order too, so
        // production conversion/emission is unchanged.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            assert!(matches!(
                horizon_spline(nodes, 0),
                CubicSpline::Multipoint(_)
            ));
            assert!(spline_json(nodes, 0).contains("\"coordinate\":"));
        }
    }

    #[test]
    fn bh_terrain_splines_json_reserve_covers_checked_tables_tightly() {
        // Regression: the output buffer was reserved at
        // 288 bytes/node (capped at 16 KiB), sized for OFFSET
        // alone, so FACTOR and JAGGEDNESS retained several
        // KiB of unused `String` capacity in every emitted
        // document. The node/point estimate must still cover
        // each checked-in table's whole output (one
        // allocation, no growth copy) with under 1 KiB to
        // spare, and stay capped for a huge ad-hoc table.
        for nodes in [OFFSET_NODES, FACTOR_NODES, JAGGEDNESS_NODES] {
            let json = spline_json(nodes, 0);
            let reserve = spline_json_capacity(nodes);
            assert!(
                reserve >= json.len(),
                "reserve {reserve} under-covers {} emitted bytes",
                json.len()
            );
            assert!(
                reserve - json.len() <= 1024,
                "reserve {reserve} over-allocates {} emitted bytes",
                json.len()
            );
            assert!(reserve <= 16_384, "reserve {reserve} past cap");
        }
        // A huge ad-hoc table hits the cap instead of forcing
        // a reserve proportional to its size (the helper only
        // sizes the buffer; these nodes are never emitted).
        let huge: Vec<(usize, &[(f64, f64, f64, i32)])> = vec![(0, &[]); 100_000];
        assert_eq!(spline_json_capacity(&huge), 16_384);
        // A small ad-hoc table is not reserved at the cap.
        static SMALL: &[(usize, &[(f64, f64, f64, i32)])] =
            &[(0, &[(0.0, 0.0, 1.0, -1), (1.0, 0.0, 2.0, -1)])];
        assert!(spline_json_capacity(SMALL) < 16_384);
        assert!(spline_json_capacity(SMALL) >= spline_json(SMALL, 0).len());
    }

    #[test]
    fn bh_terrain_splines_json_size_bound_checked_on_finished_document() {
        // Regression: the size guard ran only at the start of
        // each point, before that point was written, with no
        // check on the finished document — so a document
        // crossing `MAX_SPLINE_JSON_BYTES` only in its last
        // point and the closing brackets was returned
        // oversized instead of panicking as documented. One
        // flat node of integer-location leaf points tunes the
        // total exactly: 95_576 points emit MAX + 10 bytes,
        // yet the buffer is still MAX - 37 at the last
        // per-point check, so only the final check can catch
        // it. One point fewer emits MAX - 34 and must still
        // succeed byte-for-byte at that length (the bound
        // rejects oversized documents, not near-bound ones).
        let points: &'static [(f64, f64, f64, i32)] = Box::leak(
            (0..95_576)
                .map(|location| (location as f64, 0.0, 0.0, -1))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        let over: &[(usize, &[(f64, f64, f64, i32)])] = &[(0, points)];
        assert!(std::panic::catch_unwind(|| spline_json(over, 0)).is_err());
        let under: &[(usize, &[(f64, f64, f64, i32)])] = &[(0, &points[..95_575])];
        assert_eq!(spline_json(under, 0).len(), MAX_SPLINE_JSON_BYTES - 34);
    }
}
