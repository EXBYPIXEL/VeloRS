use crate::geometry::Direction;

// Bedrock status: every variant has a production caller and an output
// effect; for neighbour-notification order the tables below are the
// single owner (the literal
// `UPDATE_ORDER`/`HORIZONTAL`/`UPDATE_SHAPE_ORDER` tables Horizon kept
// in `level::update` are deleted there — `HORIZONTAL` is now a const
// alias of `OutputSignal.directions()` and `UPDATE_SHAPE_ORDER` a
// const alias of `shape_directions()`, the different vanilla sequence
// shape updates run in). The Bedrock redstone engine's observer-watch
// scan (`RedstoneEngine::on_block_changed`, `src/redstone.rs`)
// also expands `shape_directions()`:
// an observer hears the watched cell through `updateShape`, so
// observers around a changed cell pulse in shape order, not in that
// engine's local `DIRS6` historical order.
// `Neighbours`: `BlockTickEngine::on_block_changed` (`src/block_tick.rs`,
// called from `src/server.rs` block-change sites) queues the cell and
// its six neighbours for neighbour checks in `directions()` order —
// vanilla `NeighborUpdater.UPDATE_ORDER` (West, East, Down, Up, North,
// South) — instead of that site's local `DIRS6` historical order, so
// chained neighbour processing observes the vanilla sequence.
// `OutputSignal`: `RedstoneEngine::on_container_changed`
// (`src/redstone.rs`, called from `src/server.rs`) delegates its
// comparator re-read scan to
// `horizon_world::level::bedrock_comparator_targets`, which expands
// only the four horizontal sides here (the former `DIRS6` scan is
// deleted; a comparator above/below the container is not notified, as
// in vanilla `updateNeighbourForOutputSignal`), and the vendored
// level's `update_neighbour_for_output_signal` expands the same
// variant for its comparator scan. Order caveat: the Bedrock root
// path's `bedrock_comparator_targets` sorts and deduplicates its
// targets before `on_container_changed` recomputes them, so there
// only the four-horizontal-side set (not this scan order) has an
// output effect; the scan order is observed only on the vendored
// level path.
// `NeighboursExcept(skip)`: the vendored level's
// `CollectingNeighborUpdater` walk carries this enum as the request
// (`Neighbours` from `update_neighbors_at_oriented`,
// `NeighboursExcept(skip)` from `update_neighbors_at_except_oriented`,
// reached in production through the `BridgeLevel` tick/set-block
// drives in `src/block_tick.rs` — e.g. scheduled observer/diode ticks
// calling `observer_update_in_front`/`diode_update_neighbors_in_front`)
// and expands it step by step through `directions()`
// (`update::multi_direction`). The level also has dispatch code for
// the full enum (`level::hooks::neighbour_update`) for the mod-part
// `LevelAccess::affect_neighbors_after_removal` hook, but that hook's
// default asks for nothing and no production `LevelAccess` impl in
// `src/` overrides it (only test impls push updates), so that
// dispatch currently carries no production output effect — the
// variant's live reach is the `CollectingNeighborUpdater` walk
// above. Local `DIRS6` tables still exist in the Bedrock engines
// for non-update scans (registration, BFS, watch checks); they no
// longer own any neighbour-notification order. Likewise literal
// `Direction.Plane.HORIZONTAL` tables (North, East, South, West)
// still exist outside the notification paths —
// `horizon-world` `block_placement`, `fluid_flow`,
// `worldgen::structure::legacy`, `worldgen::tree_blocks` — so this
// file is the single owner of notification/shape/output-signal
// order, not of every horizontal-direction table in the tree;
// deleting those duplicates is outside this file.
//
// Visibility audit (grep `src/` + `crates/`): no `pub` surface here can
// be demoted. `NeighbourUpdate`, `Neighbours`, and `directions()` are
// used directly by root production code (`src/block_tick.rs`
// `on_block_changed`), and `shape_directions()` by `src/redstone.rs`'s
// observer-watch scan, so `pub(crate)` would break the root crate.
// `OutputSignal` has no direct `src/` constructor: it is expanded in
// horizon-world's `bedrock_comparator_targets`, which root
// `RedstoneEngine::on_container_changed` calls. `NeighboursExcept` is
// likewise constructed/matched only inside the vendored horizon-world
// level (`level::update`/`level::hooks`); Rust gives enum variants the
// enum's visibility, so it cannot be compile-enforced narrower than
// the cross-crate `pub` enum without changing the API shape or callers
// outside this file. Its production reach is only via that level's
// drives, as above — not a direct root-crate caller.

/// A neighbour update a block asks the level to run, each variant the one vanilla's own
/// removal (`Block.affectNeighborsAfterRemoval`) uses: `Level.updateNeighborsAt`,
/// `updateNeighborsAtExceptFromFacing`, or `updateNeighbourForOutputSignal`.
///
/// This is an internal, server-side dispatch request only: it has no Bedrock wire form,
/// and nothing here is sent to a client. The enum itself carries no position, source
/// block, or redstone orientation: callers that need orientation (the collecting
/// updater walk) carry it alongside the request, and `directions()` below is the
/// order every consumer expands.
#[derive(Clone, Copy, Debug, Eq)]
#[must_use]
pub enum NeighbourUpdate {
    // Declaration order is deliberate, for the dynamic dispatch in
    // `directions()`: the collecting updater walk carries only
    // `Neighbours` / `NeighboursExcept` requests, step by step, and
    // `Neighbours` is the common one, while `OutputSignal` is
    // expanded from statically known call sites. The one-byte niche
    // encoding (pinned below) places the unit variants after
    // `Direction`'s six values in declaration order, so declaring
    // `Neighbours` first makes the compiler's decode test it first:
    // measured on the walk's per-step expansion, the `Neighbours`
    // path drops from two conditional branches to one (the
    // `NeighboursExcept` path is unchanged; `OutputSignal`, the
    // statically expanded variant, takes the extra test). Semantics
    // do not depend on this order — every request's exact sequence
    // is pinned at compile time below and by the dispatch test.
    /// `Level.updateNeighborsAt`: all six neighbours hear the block changed.
    Neighbours,
    /// `Level.updateNeighbourForOutputSignal`: comparators on the four horizontal sides
    /// of the position — beside it, or behind a redstone conductor there — re-read
    /// their input.
    OutputSignal,
    /// `Level.updateNeighborsAtExceptFromFacing`: all neighbours hear the block changed
    /// except the one on the carried side itself (the skipped direction, not its
    /// opposite).
    NeighboursExcept(Direction),
}

/// Row of the except table for a skipped side, assigned by matching
/// the side itself (Down, Up, North, South, West, East) — never by
/// `Direction`'s numeric encoding, which is free to be renumbered
/// (see `same_direction`). Single owner of that assignment: both the
/// `directions()` dispatch and the `Hash` encoding below go through
/// it, so the two cannot drift apart.
const fn except_row(skip: Direction) -> usize {
    match skip {
        Direction::Down => 0,
        Direction::Up => 1,
        Direction::North => 2,
        Direction::South => 3,
        Direction::West => 4,
        Direction::East => 5,
    }
}

/// The one byte `Hash` feeds the hasher for a request: a distinct
/// code per request (0, 1, then 250..=255 for the except requests
/// in `except_row` order), so equal requests hash equal and no two
/// different requests feed the hasher the same byte. A separate
/// `const fn`, not a match inside `hash`, because `Hash` is not
/// const-callable and `tools/snapshot-check.sh check` compiles this
/// crate without running its unit tests: with the match inline in
/// `hash`, a code collision (two requests feeding one byte, the
/// speed property the manual impl exists for) would pass that check
/// silently, while every table and dispatch in this file is pinned
/// at compile time below. Extracted, the eight codes are pinned in
/// the same const block; the extraction costs nothing at runtime
/// (the recording-hasher test below still observes exactly one
/// `write_u8`, and the match compiles to the same branchless decode
/// it did inline in `hash`).
const fn hash_code(request: NeighbourUpdate) -> u8 {
    match request {
        NeighbourUpdate::Neighbours => 0,
        NeighbourUpdate::OutputSignal => 1,
        // `except_row` yields 0..=5, so this is 250..=255 and the
        // cast cannot truncate. Reusing `except_row` keeps the
        // codes distinct per skipped side whatever `Direction`'s
        // numeric encoding becomes, and in step with the row
        // `directions()` selects. The wrapping subtraction, rather
        // than the former `2 + row` (codes 2..=7), is a codegen
        // choice only — hash byte values are not a stable
        // interface: in a standalone replica of this enum the
        // except arm then coincides with the niche-discriminant
        // normalisation the compiler already emits (`Direction`'s
        // values are 0..=5 in `except_row` order today), so the
        // branchless decode drops from nine instructions to six
        // and the `eq` code comparison below from seventeen to
        // thirteen (excluding `ret`). Correctness does not rest
        // on that coincidence: the codes come from the
        // `except_row` match, so a `Direction` renumbering keeps
        // them distinct and only the codegen saving may vanish.
        NeighbourUpdate::NeighboursExcept(skip) => {
            (except_row(skip) as u8).wrapping_sub(6)
        }
    }
}

// Manual `PartialEq`, not derived, and not a second match either:
// identity used to be encoded twice — a tuple match here and
// `hash_code` for `Hash` — so the `Hash`/`Eq` contract rested on
// the two agreeing, which only the unit tests checked, and
// `tools/snapshot-check.sh check` compiles this crate without
// running them (a swapped arm here would have passed that check
// with equal requests hashing differently). `hash_code` is a
// bijection on the eight requests (exactly {0, 1, 250..=255},
// pinned in the const block below), so comparing codes is
// exactly the derived
// semantics — same variant, and for `NeighboursExcept` the same
// skipped side — with one owner: the const pin that keeps the
// codes distinct now also pins `eq` distinctness at compile time,
// and `Hash`/`Eq` agreement holds by construction. It is also
// the branchless form: the tuple match decoded the niche byte
// through two conditional branches, while the code comparison
// compiles to conditional-move decodes and one byte compare
// (checked in a standalone replica of this enum, with
// `Direction`'s discriminants in both `except_row` order and a
// permuted order, so the claim does not rest on the geometry
// encoding). Semantics are pinned exhaustively over all request
// pairs by the regression tests below, including agreement with
// the `directions()` table each request borrows.
//
// The comparison itself is a separate `const fn`, for the same
// reason `hash_code` is: `PartialEq` is not const-callable, so
// with the code comparison inline in `eq` a regression there
// (comparing only one side's code, say, or widening the test so
// two except requests compare equal) would pass
// `tools/snapshot-check.sh check`, which compiles this crate
// without running its unit tests, while every table and dispatch
// in this file is pinned at compile time. Extracted, all 64
// request pairs are pinned in the const block below (true only
// on the diagonal); the extraction costs nothing at runtime
// (`eq` stays `#[inline]` over the same branchless decode).
const fn same_request(left: NeighbourUpdate, right: NeighbourUpdate) -> bool {
    hash_code(left) == hash_code(right)
}

impl PartialEq for NeighbourUpdate {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        same_request(*self, *other)
    }
}

// Manual `Hash`, not derived: the derived impl feeds the hasher the
// discriminant as an 8-byte `isize` write, plus a second write for
// the carried `Direction` on `NeighboursExcept` — two hasher writes
// and nine bytes to hash a request that is itself one byte (pinned
// below). There are only eight possible requests, so one `write_u8`
// of `hash_code` is exact. Hash output values are not a stable
// interface, so nothing can depend on the derived form's bytes.
impl core::hash::Hash for NeighbourUpdate {
    #[inline]
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        state.write_u8(hash_code(*self));
    }
}

/// Const identity for a side, by variant rather than by numeric
/// encoding: `Direction` is the Bedrock-facing geometry type, so its
/// discriminant values are free to be renumbered for a Bedrock face
/// encoding; neighbour identity (which side is skipped, and whether
/// a table holds the pinned sequence) must not change with them.
/// Derived `PartialEq` is not const-callable, hence the match.
const fn same_direction(left: Direction, right: Direction) -> bool {
    matches!(
        (left, right),
        (Direction::Down, Direction::Down)
            | (Direction::Up, Direction::Up)
            | (Direction::North, Direction::North)
            | (Direction::South, Direction::South)
            | (Direction::West, Direction::West)
            | (Direction::East, Direction::East)
    )
}

// The one runtime copy of every table below, in a single block. The
// associated `const` tables are compile-time values: with `#[inline]`
// on `directions()` / `shape_directions()`, every inlined caller
// codegen unit embedded its own copy of the tables it expanded (the
// dynamic collecting-updater walk embedded all eight direction
// tables), so the same order data was duplicated across the root and
// horizon-world binaries' rodata and each hot scan touched its own
// copy. Returning references into this one `static` instead keeps
// exactly one copy, owned here; an inlined caller now only
// materializes the block's address. The block is initialized from the
// pinned associated consts, so the const-eval pins below still pin
// the runtime bytes, and `directions()` stays const-evaluable for
// `level::update`'s const table copies.
//
// The tables used to be nine separate `static`s: nothing kept them
// together in rodata, and the dynamic `NeighboursExcept` dispatch in
// an inlined caller materialized each table's address through a
// six-entry switch table of relocated pointers (48 bytes of
// `.data.rel.ro` plus a dependent load per step of the collecting
// updater walk). One `repr(C)` block fixes both: all 46 bytes of
// order data sit contiguously in a single 64-byte-aligned cache line
// (pinned by the const asserts and the layout test below), and
// `directions()` reaches every table as block base plus a constant
// offset — the except rows by stride arithmetic, with no switch
// table and no bounds check (see `directions()`).
#[repr(C, align(64))]
struct DirectionTables {
    update: [Direction; 6],
    output_signal: [Direction; 4],
    shape: [Direction; 6],
    /// One row per skipped side, in the index order `directions()`
    /// assigns by matching the side itself (Down, Up, North, South,
    /// West, East) — never by `Direction`'s numeric encoding, which
    /// is free to be renumbered (see `same_direction`). Eight rows,
    /// not six: the last two are padding that no request can select
    /// (the match yields 0..=5), present so the masked index in
    /// `directions()` is provably in bounds and the compiler emits
    /// no bounds check or panic path. They hold a `West` sentinel,
    /// not a real order, so a future indexing bug reads as obviously
    /// wrong data instead of a plausible neighbour sequence.
    except: [[Direction; 5]; 8],
}

static DIRECTION_TABLES: DirectionTables = DirectionTables {
    update: NeighbourUpdate::UPDATE_ORDER,
    output_signal: NeighbourUpdate::OUTPUT_SIGNAL_ORDER,
    shape: NeighbourUpdate::UPDATE_SHAPE_ORDER,
    except: [
        NeighbourUpdate::EXCEPT_DOWN,
        NeighbourUpdate::EXCEPT_UP,
        NeighbourUpdate::EXCEPT_NORTH,
        NeighbourUpdate::EXCEPT_SOUTH,
        NeighbourUpdate::EXCEPT_WEST,
        NeighbourUpdate::EXCEPT_EAST,
        [Direction::West; 5],
        [Direction::West; 5],
    ],
};

impl NeighbourUpdate {
    /// `NeighborUpdater.UPDATE_ORDER`: the order `updateNeighborsAt` and
    /// `updateNeighborsAtExceptFromFacing` notify the six neighbours in.
    /// This is not `Direction::ALL` order; chained updates observe it.
    const UPDATE_ORDER: [Direction; 6] = [
        Direction::West,
        Direction::East,
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
    ];

    /// The horizontal sides `updateNeighbourForOutputSignal` scans for
    /// comparators, in scan order.
    const OUTPUT_SIGNAL_ORDER: [Direction; 4] = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];

    /// `BlockBehaviour.UPDATE_SHAPE_ORDER`: the order
    /// `Block.updateFromNeighbourShapes` /
    /// `BlockState.updateNeighbourShapes` run shape updates in. This
    /// is not `UPDATE_ORDER` (the vertical sides come last, after
    /// North/South), and the two must not be conflated: an observer
    /// hears its watched cell through `updateShape`, so observers
    /// around one changed cell start in this sequence.
    const UPDATE_SHAPE_ORDER: [Direction; 6] = [
        Direction::West,
        Direction::East,
        Direction::North,
        Direction::South,
        Direction::Down,
        Direction::Up,
    ];

    /// The shape-update directions, in notification order (see
    /// `UPDATE_SHAPE_ORDER`). Const-evaluable so `level::update`'s
    /// table is a const alias of this one owner.
    ///
    /// `#[inline]`: the callers are cross-crate hot paths
    /// (`src/redstone.rs`'s observer-watch scan per block change);
    /// without it the non-generic `pub` body is not available for
    /// inlining in the caller crate, so the fixed length-6 table
    /// cannot be constant-propagated and the scan loop cannot
    /// unroll. The body borrows the shape table inside the one
    /// `static` block (see `DIRECTION_TABLES`), so inlining embeds
    /// no per-caller copy of the order bytes. Same for
    /// `directions()` below.
    #[must_use]
    #[inline]
    pub const fn shape_directions() -> &'static [Direction; 6] {
        &DIRECTION_TABLES.shape
    }

    /// `UPDATE_ORDER` with exactly `skip` itself dropped (not its
    /// opposite), preserving the order of the remaining five.
    const fn except(skip: Direction) -> [Direction; 5] {
        let mut directions = [Direction::West; 5];
        let mut len = 0;
        let mut index = 0;
        while index < Self::UPDATE_ORDER.len() {
            let direction = Self::UPDATE_ORDER[index];
            if !same_direction(direction, skip) {
                directions[len] = direction;
                len += 1;
            }
            index += 1;
        }
        // Compile-enforced for every `EXCEPT_*` table below: if
        // `UPDATE_ORDER` ever duplicated or dropped a side, `len`
        // would not be 5 and the `West` padding would leak into the
        // notified set; fail the build instead.
        assert!(len == 5, "UPDATE_ORDER must hold each side once");
        directions
    }

    const EXCEPT_DOWN: [Direction; 5] = Self::except(Direction::Down);
    const EXCEPT_UP: [Direction; 5] = Self::except(Direction::Up);
    const EXCEPT_NORTH: [Direction; 5] = Self::except(Direction::North);
    const EXCEPT_SOUTH: [Direction; 5] = Self::except(Direction::South);
    const EXCEPT_WEST: [Direction; 5] = Self::except(Direction::West);
    const EXCEPT_EAST: [Direction; 5] = Self::except(Direction::East);

    /// The neighbour directions this request notifies, in notification
    /// order, as an exact-length slice: every entry is notified exactly
    /// once, so iterating the whole slice is always correct. (The former
    /// `([Direction; 6], len)` form padded `OutputSignal` with two extra
    /// `North` entries and `NeighboursExcept` with a sixth entry that was
    /// either a duplicate or the skipped side itself, so any caller that
    /// iterated the array instead of the `len` prefix notified a neighbour
    /// twice — or the one side that had to be skipped.) `OutputSignal` is
    /// the four horizontal sides only.
    ///
    /// `#[inline]` (see `shape_directions`): cross-crate hot callers
    /// (`src/block_tick.rs` per block change, the collecting
    /// updater's per-step `multi_direction` walk, the output-signal
    /// comparator scans) mostly pass a statically known variant, so
    /// inlining lets the match fold to the table's address inside
    /// the one `static` block and its exact length (4/5/6) instead
    /// of a call returning an opaque slice — without embedding a
    /// copy of the table bytes in each caller codegen unit.
    ///
    /// The `NeighboursExcept` arm indexes the except rows by a
    /// match-assigned row number instead of matching each side to
    /// its own table reference: with per-side references the
    /// compiler materialized the dynamic dispatch (the collecting
    /// updater walk, where the skipped side is not statically
    /// known) as a switch table of six relocated pointers and a
    /// dependent load per step, while the row index compiles to
    /// stride arithmetic on the block base. The `& 7` mask is a
    /// no-op on the match's 0..=5 values; it exists so the index
    /// is provably within the eight rows (see `DirectionTables`)
    /// and no bounds check or panic path is emitted. The row
    /// numbers come from matching the side itself, never from
    /// `Direction`'s numeric encoding.
    #[must_use]
    #[inline]
    pub const fn directions(self) -> &'static [Direction] {
        match self {
            Self::Neighbours => &DIRECTION_TABLES.update,
            Self::OutputSignal => &DIRECTION_TABLES.output_signal,
            Self::NeighboursExcept(skip) => &DIRECTION_TABLES.except[except_row(skip) & 7],
        }
    }
}

// Compile-enforced table integrity: these tables exist only for
// their sequence, so each is pinned position-by-position to its
// vanilla sequence (a duplicate, dropped, verticalized, or
// transposed side fails the build, not just the tests below), and
// each derived `EXCEPT_*` table to `UPDATE_ORDER` minus its
// skipped side; changing an order means changing the pin
// consciously too.
/// Whether `directions` step to exactly `expected` cells, in order.
/// The name-order pins below cannot catch a `Direction::normal`
/// remap in `geometry` (every name would still be in vanilla order
/// while production callers notified the mirrored neighbour), and
/// the runtime test pinning normals does not run under
/// `tools/snapshot-check.sh check` (it compiles this crate as a
/// dependency of the root lib; it does not run this crate's unit
/// tests), so the normal mapping is pinned here at compile time.
const fn normals_match(directions: &[Direction], expected: &[[i32; 3]]) -> bool {
    if directions.len() != expected.len() {
        return false;
    }
    let mut index = 0;
    while index < directions.len() {
        let normal = directions[index].normal();
        if normal[0] != expected[index][0]
            || normal[1] != expected[index][1]
            || normal[2] != expected[index][2]
        {
            return false;
        }
        index += 1;
    }
    true
}

const fn same_sequence(left: &[Direction], right: &[Direction]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if !same_direction(left[index], right[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const _: () = {
    // `NeighborUpdater.UPDATE_ORDER`.
    assert!(same_sequence(
        &NeighbourUpdate::UPDATE_ORDER,
        &[
            Direction::West,
            Direction::East,
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
        ],
    ));
    // `BlockBehaviour.UPDATE_SHAPE_ORDER` (vertical sides last).
    assert!(same_sequence(
        &NeighbourUpdate::UPDATE_SHAPE_ORDER,
        &[
            Direction::West,
            Direction::East,
            Direction::North,
            Direction::South,
            Direction::Down,
            Direction::Up,
        ],
    ));
    // `Direction.Plane.HORIZONTAL`, the output-signal scan order.
    assert!(same_sequence(
        &NeighbourUpdate::OUTPUT_SIGNAL_ORDER,
        &[
            Direction::North,
            Direction::East,
            Direction::South,
            Direction::West,
        ],
    ));
    // Every except-table is that pinned order with only its own
    // skipped side removed (never the opposite side).
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_WEST,
        &[
            Direction::East,
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
        ],
    ));
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_EAST,
        &[
            Direction::West,
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
        ],
    ));
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_DOWN,
        &[
            Direction::West,
            Direction::East,
            Direction::Up,
            Direction::North,
            Direction::South,
        ],
    ));
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_UP,
        &[
            Direction::West,
            Direction::East,
            Direction::Down,
            Direction::North,
            Direction::South,
        ],
    ));
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_NORTH,
        &[
            Direction::West,
            Direction::East,
            Direction::Down,
            Direction::Up,
            Direction::South,
        ],
    ));
    assert!(same_sequence(
        &NeighbourUpdate::EXCEPT_SOUTH,
        &[
            Direction::West,
            Direction::East,
            Direction::Down,
            Direction::Up,
            Direction::North,
        ],
    ));
    // The cells those names step to (West=-x, East=+x, Down=-y,
    // Up=+y, North=-z, South=+z), in each table's order: a geometry
    // remap fails the build here instead of mirroring notifications.
    assert!(normals_match(
        &NeighbourUpdate::UPDATE_ORDER,
        &[
            [-1, 0, 0],
            [1, 0, 0],
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
        ],
    ));
    assert!(normals_match(
        &NeighbourUpdate::UPDATE_SHAPE_ORDER,
        &[
            [-1, 0, 0],
            [1, 0, 0],
            [0, 0, -1],
            [0, 0, 1],
            [0, -1, 0],
            [0, 1, 0],
        ],
    ));
    assert!(normals_match(
        &NeighbourUpdate::OUTPUT_SIGNAL_ORDER,
        &[[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]],
    ));
    // Skipping West drops the -x cell, not its +x opposite.
    assert!(normals_match(
        &NeighbourUpdate::EXCEPT_WEST,
        &[
            [1, 0, 0],
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
        ],
    ));
    // The pins above are only as strong as their helpers, and
    // `tools/snapshot-check.sh check` compiles this crate without
    // running its unit tests, so a helper regression that turned
    // vacuous or prefix-only would silently disable every pin in
    // the one check that runs. Pin the helpers' rejection behaviour
    // at compile time too: transposed, truncated, and extended
    // sequences (and a mirrored normal) must not compare equal.
    assert!(same_sequence(
        &[Direction::West, Direction::East],
        &[Direction::West, Direction::East],
    ));
    assert!(!same_sequence(
        &[Direction::West, Direction::East],
        &[Direction::East, Direction::West],
    ));
    assert!(!same_sequence(
        &[Direction::West, Direction::East],
        &[Direction::West],
    ));
    assert!(!same_sequence(
        &[Direction::West],
        &[Direction::West, Direction::East],
    ));
    assert!(!same_sequence(&[], &[Direction::West]));
    assert!(same_sequence(&[], &[]));
    assert!(!normals_match(
        &[Direction::West, Direction::East],
        &[[1, 0, 0], [-1, 0, 0]],
    ));
    assert!(!normals_match(
        &[Direction::West, Direction::East],
        &[[-1, 0, 0]],
    ));
    assert!(!normals_match(&[Direction::West], &[[-1, 0, 0], [1, 0, 0]]));
    // The table pins above name the tables directly, so they would
    // not catch a swapped arm in the public dispatch (returning
    // `EXCEPT_EAST` for a West skip would notify the skipped side
    // and drop its opposite, while every table pin still passed),
    // and `tools/snapshot-check.sh check` does not run the unit
    // tests that expand `directions()`. Pin each request to its
    // pinned table at compile time too.
    assert!(same_sequence(
        NeighbourUpdate::Neighbours.directions(),
        &NeighbourUpdate::UPDATE_ORDER,
    ));
    assert!(same_sequence(
        NeighbourUpdate::OutputSignal.directions(),
        &NeighbourUpdate::OUTPUT_SIGNAL_ORDER,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::Down).directions(),
        &NeighbourUpdate::EXCEPT_DOWN,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::Up).directions(),
        &NeighbourUpdate::EXCEPT_UP,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::North).directions(),
        &NeighbourUpdate::EXCEPT_NORTH,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::South).directions(),
        &NeighbourUpdate::EXCEPT_SOUTH,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::West).directions(),
        &NeighbourUpdate::EXCEPT_WEST,
    ));
    assert!(same_sequence(
        NeighbourUpdate::NeighboursExcept(Direction::East).directions(),
        &NeighbourUpdate::EXCEPT_EAST,
    ));
    assert!(same_sequence(
        NeighbourUpdate::shape_directions(),
        &NeighbourUpdate::UPDATE_SHAPE_ORDER,
    ));
    // The request itself is one byte: the two unit variants ride
    // the niche past `Direction`'s six `repr(u8)` values, so a
    // request stored per step in the collecting updater's stack
    // (`Update::Multi` in horizon-world's `level::update`, up to
    // the chained-update limit) or in the removal hook's
    // `Vec<NeighbourUpdate>` costs no more than the side it may
    // carry. Nothing enforced that:
    // adding `#[repr(u8)]` here to mirror `Direction` (the obvious
    // move when renumbering sides for a Bedrock face encoding, see
    // `same_direction`) silently doubles the enum to two bytes and
    // loses the niche, and `tools/snapshot-check.sh check` runs no
    // unit test that would notice. Pin the packing at compile time
    // like the tables above; widening the request must be a
    // conscious change to this pin too.
    assert!(core::mem::size_of::<NeighbourUpdate>() == 1);
    assert!(core::mem::align_of::<NeighbourUpdate>() == 1);
    // The runtime tables are one 64-byte cache-line block (46 bytes
    // of order data plus the two padding except rows): splitting
    // them back into separate `static`s, dropping the padding rows
    // the masked index relies on, or growing a table past the line
    // must fail the build here, since `tools/snapshot-check.sh
    // check` does not run the layout test below.
    assert!(core::mem::size_of::<DirectionTables>() == 64);
    assert!(core::mem::align_of::<DirectionTables>() == 64);
    // Size/align alone do not pin the layout the dispatch relies
    // on: inserting or reordering a field can keep the block at
    // 64 bytes (the padding rows and alignment rounding absorb
    // small changes) while shifting every table's offset from the
    // block base, and the layout test below that pins the offsets
    // does not run under `tools/snapshot-check.sh check`. Pin the
    // `repr(C)` field offsets at compile time too, so the hot
    // tables stay at the base-plus-constant-offset positions
    // `directions()` was measured with; moving one must be a
    // conscious change to these pins and the layout test together.
    assert!(core::mem::offset_of!(DirectionTables, update) == 0);
    assert!(core::mem::offset_of!(DirectionTables, output_signal) == 6);
    assert!(core::mem::offset_of!(DirectionTables, shape) == 10);
    assert!(core::mem::offset_of!(DirectionTables, except) == 16);
    // Except rows are reached by stride arithmetic on that base
    // offset, so the row stride is part of the same layout pin.
    assert!(core::mem::size_of::<[Direction; 5]>() == 5);
    // The two padding except rows stay `West` sentinels: no
    // request can select them (the match yields 0..=5), but their
    // whole point is that a future indexing bug reads as
    // obviously wrong data instead of a plausible neighbour
    // sequence, and until now only the runtime layout test pinned
    // their contents — which `tools/snapshot-check.sh check` does
    // not run, so replacing a sentinel with a real-looking order
    // would have passed that check silently.
    assert!(same_sequence(
        &DIRECTION_TABLES.except[6],
        &[Direction::West; 5],
    ));
    assert!(same_sequence(
        &DIRECTION_TABLES.except[7],
        &[Direction::West; 5],
    ));
    // The byte `Hash` feeds the hasher, pinned per request: the
    // manual impl's whole point is one distinct code for each of
    // the eight requests, but `Hash` itself is not const-callable
    // and `tools/snapshot-check.sh check` does not run the
    // recording-hasher test below, so a collision introduced in
    // `hash_code` (or an `except_row` renumbering that made two
    // except codes coincide) would otherwise pass the one check
    // that runs. In this order the codes are exactly
    // {0, 1, 250..=255}, which pins distinctness and the
    // except-row tracking together.
    let expected_codes = [0, 1, 250, 251, 252, 253, 254, 255];
    let requests = [
        NeighbourUpdate::Neighbours,
        NeighbourUpdate::OutputSignal,
        NeighbourUpdate::NeighboursExcept(Direction::Down),
        NeighbourUpdate::NeighboursExcept(Direction::Up),
        NeighbourUpdate::NeighboursExcept(Direction::North),
        NeighbourUpdate::NeighboursExcept(Direction::South),
        NeighbourUpdate::NeighboursExcept(Direction::West),
        NeighbourUpdate::NeighboursExcept(Direction::East),
    ];
    let mut index = 0;
    while index < requests.len() {
        assert!(hash_code(requests[index]) == expected_codes[index]);
        index += 1;
    }
    // The core `eq` delegates to, pinned over every ordered pair:
    // `PartialEq` is not const-callable and
    // `tools/snapshot-check.sh check` does not run the unit tests
    // below, so without this pin a regression in the comparison
    // `eq` performs (two different requests comparing equal, or
    // a request unequal to itself) would pass that check while
    // the codes above stayed distinct. True only on the diagonal
    // is exactly the derived semantics, and with the code pin
    // above it also keeps `Hash`/`Eq` agreement compile-enforced.
    let mut left = 0;
    while left < requests.len() {
        let mut right = 0;
        while right < requests.len() {
            assert!(same_request(requests[left], requests[right]) == (left == right));
            right += 1;
        }
        left += 1;
    }
    // The declared trait surface, pinned like the tables above:
    // `Hash` and `Eq` (hence the manual `PartialEq`) have no
    // production caller outside this file (grep `src/` + `crates/`:
    // only the tests below hash or compare requests), and
    // `hash_code` stays live through `same_request` even without
    // the `Hash` impl, so deleting either impl would pass
    // `tools/snapshot-check.sh check` — which compiles this crate
    // without running its unit tests — with no dead-code warning,
    // silently shrinking the request's API. `Clone`/`Copy`/`Debug`
    // are pinned with them so the whole surface the enum declares
    // is compile-enforced in that check, not just the parts a
    // caller happens to exercise today. The auto traits belong to
    // that surface too and were the one part this pin missed: a
    // request is stored per step in the collecting updater's stack
    // and in the removal hook's `Vec<NeighbourUpdate>`, so losing
    // `Send`/`Sync` (e.g. a future payload or a `Direction` change
    // carrying a non-`Send` field) would silently stop it crossing
    // or being shared between threads, and this pin as written
    // would still have passed that check. Zero runtime cost: the
    // bound is only checked during const evaluation.
    const fn assert_request_traits<
        T: Clone + Copy + core::fmt::Debug + Eq + core::hash::Hash + Send + Sync,
    >() {
    }
    assert_request_traits::<NeighbourUpdate>();
};

#[cfg(test)]
mod tests {
    use super::*;

    // These tests compare the borrowed slices and stack arrays
    // directly instead of collecting into `Vec`s: the assertions are
    // the same exact sequences/counts, but the test binary (built at
    // opt-level 0, where none of this folds away) no longer pays a
    // heap allocation per expansion, expected sequence, normal list,
    // or recorded hash write.

    #[test]
    fn neighbours_notify_all_six_in_update_order() {
        assert_eq!(
            NeighbourUpdate::Neighbours.directions(),
            &[
                Direction::West,
                Direction::East,
                Direction::Down,
                Direction::Up,
                Direction::North,
                Direction::South,
            ][..]
        );
    }

    #[test]
    fn same_direction_is_variant_identity_not_numeric_encoding() {
        // The const helper behind `except` and the table pins must
        // agree with derived equality on every ordered pair, so a
        // renumbering of `Direction`'s discriminants for a Bedrock
        // face encoding cannot make two sides compare equal (which
        // would drop an extra neighbour from an `EXCEPT_*` table).
        for left in Direction::ALL {
            for right in Direction::ALL {
                assert_eq!(same_direction(left, right), left == right);
            }
        }
    }

    #[test]
    fn except_drops_exactly_the_skipped_side_not_its_opposite() {
        for skip in Direction::ALL {
            let directions = NeighbourUpdate::NeighboursExcept(skip).directions();
            assert_eq!(directions.len(), 5);
            assert!(!directions.contains(&skip), "skip {skip:?} notified");
            assert!(
                directions.contains(&skip.opposite()),
                "opposite of {skip:?} wrongly dropped"
            );
            // Remaining order is UPDATE_ORDER with the one entry removed.
            let mut expected = [Direction::West; 5];
            let mut len = 0;
            for direction in NeighbourUpdate::UPDATE_ORDER {
                if direction != skip {
                    expected[len] = direction;
                    len += 1;
                }
            }
            assert_eq!(len, 5, "UPDATE_ORDER holds {skip:?} more than once");
            assert_eq!(directions, expected.as_slice());
        }
    }

    // `directions()` must stay const-evaluable: `level::update`'s
    // `HORIZONTAL` table is built from it in a const context.
    const OUTPUT_SIGNAL: &[Direction] = NeighbourUpdate::OutputSignal.directions();
    const EXCEPT_WEST: &[Direction] =
        NeighbourUpdate::NeighboursExcept(Direction::West).directions();

    #[test]
    fn directions_are_const_evaluable_exact_length_slices() {
        assert_eq!(OUTPUT_SIGNAL.len(), 4);
        assert_eq!(EXCEPT_WEST.len(), 5);
        assert_eq!(EXCEPT_WEST[0], Direction::East);
        assert!(!EXCEPT_WEST.contains(&Direction::West));
    }

    #[test]
    fn iterating_the_whole_slice_never_notifies_a_side_twice() {
        // Regression: the padded-array form carried duplicate entries
        // past `len` (extra `North` for `OutputSignal`, a duplicate or
        // the skipped side for `NeighboursExcept`).
        let updates = [
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        for update in updates {
            let directions = update.directions();
            for (index, direction) in directions.iter().enumerate() {
                assert!(
                    !directions[..index].contains(direction),
                    "{update:?} notifies {direction:?} twice"
                );
            }
        }
    }

    // `shape_directions()` must stay const-evaluable: `level::update`'s
    // `UPDATE_SHAPE_ORDER` table is built from it in a const context.
    const SHAPE: &[Direction; 6] = NeighbourUpdate::shape_directions();

    #[test]
    fn shape_updates_run_in_update_shape_order_not_update_order() {
        assert_eq!(
            SHAPE,
            &[
                Direction::West,
                Direction::East,
                Direction::North,
                Direction::South,
                Direction::Down,
                Direction::Up,
            ]
        );
        // The vertical sides are last here but middle in UPDATE_ORDER;
        // conflating the two sequences reorders observer starts.
        assert_ne!(
            NeighbourUpdate::shape_directions().as_slice(),
            NeighbourUpdate::Neighbours.directions()
        );
    }

    #[test]
    fn direction_normals_match_bedrock_axes_in_notification_order() {
        // The tables name sides; production callers turn them into
        // cells through `Direction::normal`. Pin that mapping in
        // notification order (West=-x, East=+x, Down=-y, Up=+y,
        // North=-z, South=+z) so a geometry remap cannot silently
        // notify the mirrored neighbour while every name-order
        // assertion above still passes.
        fn normals<const N: usize>(directions: &[Direction]) -> [[i32; 3]; N] {
            assert_eq!(directions.len(), N, "normal list length");
            core::array::from_fn(|index| directions[index].normal())
        }
        assert_eq!(
            normals::<6>(NeighbourUpdate::Neighbours.directions()),
            [
                [-1, 0, 0],
                [1, 0, 0],
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
            ]
        );
        assert_eq!(
            NeighbourUpdate::shape_directions().map(|d| d.normal()),
            [
                [-1, 0, 0],
                [1, 0, 0],
                [0, 0, -1],
                [0, 0, 1],
                [0, -1, 0],
                [0, 1, 0],
            ]
        );
        // Output-signal scan: horizontal only, clockwise from north.
        assert_eq!(
            normals::<4>(NeighbourUpdate::OutputSignal.directions()),
            [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]]
        );
        // Skipping West drops the -x cell, not its +x opposite.
        assert_eq!(
            normals::<5>(
                NeighbourUpdate::NeighboursExcept(Direction::West).directions()
            )[0],
            [1, 0, 0]
        );
    }

    // Every request (not just the two above) must stay const-evaluable
    // with its exact length: `level::update` builds its tables from
    // these in const context, and a future non-const arm or a padded
    // length for one skipped side would break that silently at the
    // call site instead of here.
    const ALL_LENGTHS: [usize; 8] = [
        NeighbourUpdate::OutputSignal.directions().len(),
        NeighbourUpdate::Neighbours.directions().len(),
        NeighbourUpdate::NeighboursExcept(Direction::Down)
            .directions()
            .len(),
        NeighbourUpdate::NeighboursExcept(Direction::Up)
            .directions()
            .len(),
        NeighbourUpdate::NeighboursExcept(Direction::North)
            .directions()
            .len(),
        NeighbourUpdate::NeighboursExcept(Direction::South)
            .directions()
            .len(),
        NeighbourUpdate::NeighboursExcept(Direction::West)
            .directions()
            .len(),
        NeighbourUpdate::NeighboursExcept(Direction::East)
            .directions()
            .len(),
    ];

    #[test]
    fn every_request_is_const_evaluable_with_exact_length() {
        assert_eq!(ALL_LENGTHS, [4, 6, 5, 5, 5, 5, 5, 5]);
        // Partition invariant: an except-request plus its skipped side
        // is exactly the full neighbour set, and the output-signal scan
        // is exactly the horizontal subset of it (no vertical side can
        // leak in, no horizontal side can drop out).
        for skip in Direction::ALL {
            let directions = NeighbourUpdate::NeighboursExcept(skip).directions();
            for direction in Direction::ALL {
                assert_eq!(
                    directions.iter().filter(|&&d| d == direction).count()
                        + usize::from(direction == skip),
                    1,
                    "{direction:?} missing/duplicated for skip {skip:?}"
                );
            }
        }
        for direction in Direction::ALL {
            assert_eq!(
                NeighbourUpdate::OutputSignal
                    .directions()
                    .contains(&direction),
                !matches!(direction, Direction::Down | Direction::Up),
                "output-signal membership wrong for {direction:?}"
            );
        }
    }

    #[test]
    fn normals_match_rejects_a_mirrored_or_truncated_mapping() {
        // The compile-time pins above are only as good as this
        // helper: it must accept the true mapping and reject a
        // mirrored axis (West/East swapped), a transposed pair, and
        // a length mismatch, or a geometry remap would slip through
        // the const asserts it feeds.
        let neighbours = NeighbourUpdate::Neighbours.directions();
        assert!(normals_match(
            neighbours,
            &[
                [-1, 0, 0],
                [1, 0, 0],
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
            ],
        ));
        assert!(!normals_match(
            neighbours,
            &[
                [1, 0, 0],
                [-1, 0, 0],
                [0, -1, 0],
                [0, 1, 0],
                [0, 0, -1],
                [0, 0, 1],
            ],
        ));
        assert!(!normals_match(
            neighbours,
            &[
                [-1, 0, 0],
                [1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, -1],
                [0, 0, 1],
            ],
        ));
        assert!(!normals_match(neighbours, &[[-1, 0, 0]]));
        assert!(!normals_match(&[], &[[0, 0, 0]]));
        assert!(normals_match(&[], &[]));
    }

    #[test]
    fn same_sequence_rejects_transposed_truncated_and_extended() {
        // Regression guard for the compile-time table pins: they
        // delegate to `same_sequence`, so it must reject a
        // transposition anywhere (not just at the head), a dropped
        // tail, and an appended side, or a reordered table would
        // pass the const asserts that are the only guard under
        // `tools/snapshot-check.sh check` (which does not run
        // these tests; the const block pins the same rejections).
        let order = NeighbourUpdate::Neighbours.directions();
        assert!(same_sequence(order, order));
        assert!(!same_sequence(
            order,
            &[
                Direction::West,
                Direction::East,
                Direction::Down,
                Direction::Up,
                Direction::South,
                Direction::North,
            ],
        ));
        assert!(!same_sequence(order, &order[..5]));
        assert!(!same_sequence(&order[..5], order));
        assert!(!same_sequence(&[], order));
        assert!(same_sequence(&[], &[]));
    }

    #[test]
    fn directions_dispatch_is_not_swapped_between_requests() {
        // Independent literals (not derived from `UPDATE_ORDER` or
        // the `EXCEPT_*` tables): a swapped `directions()` arm, e.g.
        // `EXCEPT_EAST` returned for a West skip, notifies the side
        // that had to be skipped and drops its opposite instead.
        use Direction::{Down, East, North, South, Up, West};
        let cases: [(NeighbourUpdate, &[Direction]); 8] = [
            (
                NeighbourUpdate::Neighbours,
                &[West, East, Down, Up, North, South],
            ),
            (NeighbourUpdate::OutputSignal, &[North, East, South, West]),
            (
                NeighbourUpdate::NeighboursExcept(Down),
                &[West, East, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Up),
                &[West, East, Down, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(North),
                &[West, East, Down, Up, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(South),
                &[West, East, Down, Up, North],
            ),
            (
                NeighbourUpdate::NeighboursExcept(West),
                &[East, Down, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(East),
                &[West, Down, Up, North, South],
            ),
        ];
        for (update, expected) in cases {
            assert_eq!(update.directions(), expected, "{update:?} dispatch");
        }
    }

    #[test]
    fn output_signal_scans_only_the_four_horizontal_sides() {
        assert_eq!(
            NeighbourUpdate::OutputSignal.directions(),
            &[
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ][..]
        );
    }

    #[test]
    fn request_stays_one_byte_without_aliasing_any_variant() {
        // Regression guard for the compile-time packing pin above:
        // the niche encoding that keeps the request at one byte
        // (stored per step in the collecting updater's stack) must
        // not alias two requests onto one value, and an
        // `#[repr(u8)]` added to mirror `Direction` would double
        // the size to two bytes without changing any behaviour
        // the other tests observe.
        assert_eq!(core::mem::size_of::<NeighbourUpdate>(), 1);
        assert_eq!(core::mem::align_of::<NeighbourUpdate>(), 1);
        let requests = [
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        for (index, request) in requests.iter().enumerate() {
            assert!(
                !requests[..index].contains(request),
                "{request:?} aliases an earlier request"
            );
        }
    }

    // `level::update` copies the tables out in const context
    // (`HORIZONTAL` element by element, `UPDATE_SHAPE_ORDER` by
    // deref); borrowing the runtime `static` block must not break
    // that. The except copy pins the masked row index in const
    // context too, where a wrong row would bake into the caller's
    // table instead of failing at runtime.
    const HORIZONTAL_COPY: [Direction; 4] = {
        let directions = NeighbourUpdate::OutputSignal.directions();
        [directions[0], directions[1], directions[2], directions[3]]
    };
    const SHAPE_COPY: [Direction; 6] = *NeighbourUpdate::shape_directions();
    const EXCEPT_EAST_COPY: [Direction; 5] = {
        let directions =
            NeighbourUpdate::NeighboursExcept(Direction::East).directions();
        [
            directions[0],
            directions[1],
            directions[2],
            directions[3],
            directions[4],
        ]
    };

    #[test]
    fn directions_borrow_the_single_static_block() {
        // Regression (speed/size): the tables used to be associated
        // `const`s returned by reference, so each inlined cross-crate
        // caller codegen unit embedded its own copy of the order
        // bytes (all eight tables for the dynamic collecting-updater
        // walk). Every request must now borrow its table inside the
        // one `static` block owned by this module — pointer
        // identity, not just equal contents, and for
        // `NeighboursExcept` the exact row its match-assigned index
        // selects — while the block still holds exactly the pinned
        // const sequences.
        let cases: [(NeighbourUpdate, &[Direction]); 8] = [
            (NeighbourUpdate::Neighbours, &DIRECTION_TABLES.update),
            (
                NeighbourUpdate::OutputSignal,
                &DIRECTION_TABLES.output_signal,
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::Down),
                &DIRECTION_TABLES.except[0],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::Up),
                &DIRECTION_TABLES.except[1],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::North),
                &DIRECTION_TABLES.except[2],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::South),
                &DIRECTION_TABLES.except[3],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::West),
                &DIRECTION_TABLES.except[4],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Direction::East),
                &DIRECTION_TABLES.except[5],
            ),
        ];
        for (update, table) in cases {
            assert!(
                std::ptr::eq(update.directions(), table),
                "{update:?} does not borrow its table in the static block"
            );
        }
        assert!(std::ptr::eq(
            NeighbourUpdate::shape_directions(),
            &DIRECTION_TABLES.shape
        ));
        assert_eq!(DIRECTION_TABLES.update, NeighbourUpdate::UPDATE_ORDER);
        assert_eq!(
            DIRECTION_TABLES.output_signal,
            NeighbourUpdate::OUTPUT_SIGNAL_ORDER
        );
        assert_eq!(
            DIRECTION_TABLES.shape,
            NeighbourUpdate::UPDATE_SHAPE_ORDER
        );
        assert_eq!(DIRECTION_TABLES.except[0], NeighbourUpdate::EXCEPT_DOWN);
        assert_eq!(DIRECTION_TABLES.except[1], NeighbourUpdate::EXCEPT_UP);
        assert_eq!(DIRECTION_TABLES.except[2], NeighbourUpdate::EXCEPT_NORTH);
        assert_eq!(DIRECTION_TABLES.except[3], NeighbourUpdate::EXCEPT_SOUTH);
        assert_eq!(DIRECTION_TABLES.except[4], NeighbourUpdate::EXCEPT_WEST);
        assert_eq!(DIRECTION_TABLES.except[5], NeighbourUpdate::EXCEPT_EAST);
        // The const-context copies `level::update` makes still work
        // and still hold the pinned sequences.
        assert_eq!(HORIZONTAL_COPY, NeighbourUpdate::OUTPUT_SIGNAL_ORDER);
        assert_eq!(SHAPE_COPY, NeighbourUpdate::UPDATE_SHAPE_ORDER);
        assert_eq!(EXCEPT_EAST_COPY, NeighbourUpdate::EXCEPT_EAST);
    }

    #[test]
    fn direction_tables_form_one_cache_line_block_with_padding_rows() {
        // Regression (speed): the tables used to be nine separate
        // `static`s, so nothing kept the 46 bytes of order data
        // together in rodata and the dynamic `NeighboursExcept`
        // dispatch went through a six-entry switch table of
        // relocated pointers. The block must stay one contiguous,
        // 64-byte-aligned cache line with the tables at their
        // `repr(C)` offsets and the except rows at stride 5, or the
        // base-plus-offset dispatch in `directions()` loses the
        // locality it was built for. The two padding rows must stay
        // `West` sentinels that no request can borrow: they exist
        // only so the masked row index is provably in bounds, and a
        // request landing on one would notify `West` five times.
        assert_eq!(core::mem::size_of::<DirectionTables>(), 64);
        assert_eq!(core::mem::align_of::<DirectionTables>(), 64);
        let base = DIRECTION_TABLES.update.as_ptr() as usize;
        assert_eq!(base % 64, 0, "table block is not cache-line aligned");
        let offset = |table: &[Direction]| table.as_ptr() as usize - base;
        assert_eq!(offset(&DIRECTION_TABLES.update), 0);
        assert_eq!(offset(&DIRECTION_TABLES.output_signal), 6);
        assert_eq!(offset(&DIRECTION_TABLES.shape), 10);
        for (row, table) in DIRECTION_TABLES.except.iter().enumerate() {
            assert_eq!(offset(table), 16 + row * 5, "except row {row}");
        }
        assert_eq!(DIRECTION_TABLES.except[6], [Direction::West; 5]);
        assert_eq!(DIRECTION_TABLES.except[7], [Direction::West; 5]);
        let requests = [
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        for request in requests {
            for padding in &DIRECTION_TABLES.except[6..] {
                assert!(
                    !std::ptr::eq(request.directions(), padding),
                    "{request:?} borrows a padding except row"
                );
            }
            // Every borrowed table lies inside the one block.
            assert!(
                offset(request.directions()) + request.directions().len()
                    <= 64,
                "{request:?} borrows outside the table block"
            );
        }
    }

    #[test]
    fn direction_tables_offsets_match_the_compile_time_layout_pins() {
        // Regression: the compile-time layout pin above used to
        // cover only the block's size and alignment, while the
        // field offsets were pinned only by the runtime layout
        // test — which `tools/snapshot-check.sh check` does not
        // run. Inserting or reordering a field could therefore
        // keep the block at 64 bytes while shifting the tables
        // `directions()` reaches by base-plus-offset arithmetic,
        // and that check would still pass. The `offset_of!` pins
        // now fail the build; this test ties those pinned offsets
        // to the actual static's layout (not just the type's), so
        // the pin, the type, and the one runtime block cannot
        // drift apart.
        let base = DIRECTION_TABLES.update.as_ptr() as usize;
        let cases: [(usize, &[Direction]); 4] = [
            (
                core::mem::offset_of!(DirectionTables, update),
                &DIRECTION_TABLES.update,
            ),
            (
                core::mem::offset_of!(DirectionTables, output_signal),
                &DIRECTION_TABLES.output_signal,
            ),
            (
                core::mem::offset_of!(DirectionTables, shape),
                &DIRECTION_TABLES.shape,
            ),
            (
                core::mem::offset_of!(DirectionTables, except),
                &DIRECTION_TABLES.except[0],
            ),
        ];
        let expected = [0, 6, 10, 16];
        for ((pinned, table), expected) in cases.into_iter().zip(expected) {
            assert_eq!(pinned, expected, "pinned field offset");
            assert_eq!(
                table.as_ptr() as usize - base,
                pinned,
                "static table is not at its pinned offset"
            );
        }
        // Every except row sits at the pinned base offset plus
        // row times the pinned stride, padding rows included.
        assert_eq!(core::mem::size_of::<[Direction; 5]>(), 5);
        for (row, table) in DIRECTION_TABLES.except.iter().enumerate() {
            assert_eq!(
                table.as_ptr() as usize - base,
                core::mem::offset_of!(DirectionTables, except)
                    + row * core::mem::size_of::<[Direction; 5]>(),
                "except row {row} is not at its pinned stride offset"
            );
        }
    }

    #[test]
    fn variant_declaration_order_does_not_change_any_request() {
        // Regression guard for the declaration-order optimisation on
        // the enum (`Neighbours` first, so the niche decode in the
        // dynamic `directions()` dispatch tests the collecting
        // updater's common request first): reordering variants must
        // not alias, swap, or re-sequence any request. Walk the
        // requests in the order the collecting updater carries them
        // (`Neighbours`, then each `NeighboursExcept`), plus the
        // statically expanded `OutputSignal`, and pin each exact
        // sequence and pairwise distinctness independently of the
        // tables above.
        use Direction::{Down, East, North, South, Up, West};
        let walk: [(NeighbourUpdate, &[Direction]); 8] = [
            (
                NeighbourUpdate::Neighbours,
                &[West, East, Down, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(West),
                &[East, Down, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(East),
                &[West, Down, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Down),
                &[West, East, Up, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(Up),
                &[West, East, Down, North, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(North),
                &[West, East, Down, Up, South],
            ),
            (
                NeighbourUpdate::NeighboursExcept(South),
                &[West, East, Down, Up, North],
            ),
            (NeighbourUpdate::OutputSignal, &[North, East, South, West]),
        ];
        for (index, (request, expected)) in walk.iter().enumerate() {
            assert_eq!(request.directions(), *expected, "{request:?}");
            assert!(
                !walk[..index].iter().any(|(earlier, _)| earlier == request),
                "{request:?} aliases an earlier request"
            );
        }
        // The packing the decode relies on is unchanged by the order.
        assert_eq!(core::mem::size_of::<NeighbourUpdate>(), 1);
    }

    #[test]
    fn hash_feeds_the_hasher_one_distinct_byte_per_request() {
        // Regression (speed): derived `Hash` fed the hasher an
        // 8-byte discriminant write, plus a second write for the
        // carried side on `NeighboursExcept` (nine bytes, two
        // writes, measured with this recording hasher) to hash a
        // one-byte request. The manual impl must feed exactly one
        // `write_u8`, a distinct code for each of the eight
        // requests, and the same code for equal requests — the
        // `Hash`/`Eq` contract — whatever `Direction`'s numeric
        // encoding is, since the except codes come from
        // `except_row`'s match on the side itself.
        use core::hash::{Hash, Hasher};

        #[derive(Default)]
        struct RecordingHasher {
            // Fixed buffer, not a `Vec`: `write_count` keeps
            // counting past the buffer, so an impl feeding more
            // than eight bytes still fails the count assertion
            // below instead of overflowing the recording.
            writes: [u8; 8],
            write_count: usize,
            other_calls: usize,
            other_bytes: usize,
        }
        impl Hasher for RecordingHasher {
            fn finish(&self) -> u64 {
                if self.write_count == 0 {
                    0
                } else {
                    u64::from(self.writes[0])
                }
            }
            fn write(&mut self, bytes: &[u8]) {
                self.other_calls += 1;
                self.other_bytes += bytes.len();
            }
            fn write_u8(&mut self, value: u8) {
                if self.write_count < self.writes.len() {
                    self.writes[self.write_count] = value;
                }
                self.write_count += 1;
            }
        }
        let code = |request: NeighbourUpdate| {
            let mut hasher = RecordingHasher::default();
            request.hash(&mut hasher);
            assert_eq!(hasher.other_calls, 0, "{request:?} extra write");
            assert_eq!(hasher.other_bytes, 0, "{request:?} extra bytes");
            assert_eq!(hasher.write_count, 1, "{request:?} write count");
            hasher.writes[0]
        };
        let requests = [
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        let codes = requests.map(code);
        assert_eq!(codes, [0, 1, 250, 251, 252, 253, 254, 255]);
        // Equal requests hash equal under a real hasher too, and
        // the except code tracks the same row `directions()`
        // selects, so the two encodings cannot drift apart.
        for (index, &request) in requests.iter().enumerate() {
            let mut first = std::collections::hash_map::DefaultHasher::new();
            let mut second = std::collections::hash_map::DefaultHasher::new();
            request.hash(&mut first);
            requests[index].hash(&mut second);
            assert_eq!(first.finish(), second.finish(), "{request:?}");
            if let NeighbourUpdate::NeighboursExcept(skip) = request {
                assert_eq!(
                    usize::from(codes[index].wrapping_add(6)),
                    except_row(skip)
                );
                assert!(std::ptr::eq(
                    request.directions(),
                    &DIRECTION_TABLES.except[except_row(skip)]
                ));
            }
        }
    }

    #[test]
    fn hash_code_is_the_exact_byte_hash_feeds_and_never_collides() {
        // Regression: the code match used to live inline in
        // `Hash::hash`, which is not const-callable, so unlike
        // every table/dispatch in this file it had no compile-time
        // pin and `tools/snapshot-check.sh check` (which does not
        // run these tests) could not catch two requests feeding
        // the hasher the same byte. `hash_code` is now the single
        // owner, pinned in the const block above; this test pins
        // that `Hash` feeds exactly that byte (not a second,
        // drifting encoding) and that the codes stay pairwise
        // distinct at runtime too.
        use core::hash::{Hash, Hasher};

        #[derive(Default)]
        struct RecordingHasher {
            // Fixed buffer as in the test above: `write_count`
            // keeps counting past it, so extra fed bytes fail
            // the count assertion instead of overflowing.
            writes: [u8; 8],
            write_count: usize,
            other_calls: usize,
        }
        impl Hasher for RecordingHasher {
            fn finish(&self) -> u64 {
                if self.write_count == 0 {
                    0
                } else {
                    u64::from(self.writes[0])
                }
            }
            fn write(&mut self, _bytes: &[u8]) {
                self.other_calls += 1;
            }
            fn write_u8(&mut self, value: u8) {
                if self.write_count < self.writes.len() {
                    self.writes[self.write_count] = value;
                }
                self.write_count += 1;
            }
        }
        let requests = [
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        let expected_codes = [0, 1, 250, 251, 252, 253, 254, 255];
        for (index, &request) in requests.iter().enumerate() {
            assert_eq!(
                hash_code(request),
                expected_codes[index],
                "{request:?}"
            );
            assert!(
                !requests[..index]
                    .iter()
                    .any(|&earlier| hash_code(earlier) == hash_code(request)),
                "{request:?} hash code collides with an earlier request"
            );
            let mut hasher = RecordingHasher::default();
            request.hash(&mut hasher);
            assert_eq!(hasher.other_calls, 0, "{request:?} extra write");
            assert_eq!(hasher.write_count, 1, "{request:?} write count");
            assert_eq!(
                hasher.writes[0],
                hash_code(request),
                "{request:?} hash feeds a byte other than hash_code"
            );
        }
    }

    #[test]
    fn manual_partial_eq_matches_derived_semantics_on_every_pair() {
        // Regression (speed): `PartialEq` used to be derived, so
        // comparing two one-byte requests decoded both
        // discriminants and then compared the carried side even
        // for unit variants, and then a manual tuple match that
        // encoded identity a second time beside `hash_code`. The
        // code comparison must keep exactly
        // the derived semantics on every ordered pair of the eight
        // requests — reflexive, symmetric, and true only on the
        // diagonal (in particular `NeighboursExcept` requests
        // that skip different sides, including opposite sides,
        // are unequal, and no unit variant equals an except
        // request) — and must agree with `hash_code`, so equal
        // requests hash equal and unequal ones never share a code.
        let requests = [
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        for (left_index, &left) in requests.iter().enumerate() {
            assert_eq!(left, left, "{left:?} not reflexive");
            for (right_index, &right) in requests.iter().enumerate() {
                let expected = left_index == right_index;
                assert_eq!(left == right, expected, "{left:?} == {right:?}");
                assert_eq!(right == left, expected, "{right:?} == {left:?}");
                assert_eq!(left != right, !expected, "{left:?} != {right:?}");
                assert_eq!(
                    hash_code(left) == hash_code(right),
                    expected,
                    "hash_code disagrees with eq for {left:?} / {right:?}"
                );
                // `eq` delegates to this const core, the part the
                // const block above pins over all pairs for the
                // check that runs no unit tests; the two must not
                // drift apart at runtime either.
                assert_eq!(
                    same_request(left, right),
                    expected,
                    "same_request disagrees with eq for {left:?} / {right:?}"
                );
            }
        }
    }

    #[test]
    fn eq_agrees_with_directions_table_identity_on_every_pair() {
        // Regression: `eq` is now defined by `hash_code` equality
        // (one owner for identity, so `Hash`/`Eq` cannot drift
        // apart in a check that runs no unit tests). That is only
        // the derived semantics while the code stays a bijection:
        // if two different requests ever shared a code, `eq`
        // would call them equal while `directions()` still
        // notified different neighbour sets. Pin the three
        // identities together on every ordered pair — equal
        // requests borrow the very same table in the static
        // block, and no two different requests do — so a code
        // collision fails here even if the const pin above is
        // ever loosened.
        let requests = [
            NeighbourUpdate::Neighbours,
            NeighbourUpdate::OutputSignal,
            NeighbourUpdate::NeighboursExcept(Direction::Down),
            NeighbourUpdate::NeighboursExcept(Direction::Up),
            NeighbourUpdate::NeighboursExcept(Direction::North),
            NeighbourUpdate::NeighboursExcept(Direction::South),
            NeighbourUpdate::NeighboursExcept(Direction::West),
            NeighbourUpdate::NeighboursExcept(Direction::East),
        ];
        for &left in &requests {
            for &right in &requests {
                assert_eq!(
                    left == right,
                    std::ptr::eq(left.directions(), right.directions()),
                    "eq disagrees with directions table for {left:?} / {right:?}"
                );
                assert_eq!(
                    left == right,
                    hash_code(left) == hash_code(right),
                    "eq disagrees with hash_code for {left:?} / {right:?}"
                );
            }
        }
    }

    #[test]
    fn request_crosses_and_is_shared_between_threads() {
        // Regression: the compile-time trait pin above covered the
        // declared surface (`Clone`/`Copy`/`Debug`/`Eq`/`Hash`) but
        // not the auto traits, so losing `Send`/`Sync` would have
        // passed `tools/snapshot-check.sh check` — which does not
        // run these tests — while silently stopping a request
        // stored in the collecting updater's stack or the removal
        // hook's `Vec<NeighbourUpdate>` from crossing or being
        // shared between threads. The pin now names both; this
        // test exercises them for real, moving one request into a
        // scoped thread and sharing another by reference, and
        // checks each still expands to its exact sequence there.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<NeighbourUpdate>();
        let shared = NeighbourUpdate::NeighboursExcept(Direction::West);
        let moved = NeighbourUpdate::OutputSignal;
        std::thread::scope(|scope| {
            let shared_handle = scope.spawn(|| shared.directions());
            let moved_handle = scope.spawn(move || moved.directions());
            assert_eq!(
                shared_handle.join().expect("shared thread panicked"),
                &[
                    Direction::East,
                    Direction::Down,
                    Direction::Up,
                    Direction::North,
                    Direction::South,
                ][..]
            );
            assert_eq!(
                moved_handle.join().expect("moved thread panicked"),
                &[
                    Direction::North,
                    Direction::East,
                    Direction::South,
                    Direction::West,
                ][..]
            );
        });
    }
}
