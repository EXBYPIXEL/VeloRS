//! Bedrock wiring: `entities::generic_entity_size("armor_stand")`
//! calls [`armor_stand_size_wh`] directly — kept `pub` only
//! because that caller lives in the root crate, alongside the
//! typed [`StandSize`] entry new callers should prefer (the
//! bool-pair wrapper cannot tell a transposed `(marker, small)`
//! from the intended one); `WIDTH`/`HEIGHT` and the
//! Horizon-order pair below are private with no external
//! readers (single owner of the
//! size; the local (0.5, 1.975) literal, the hand swap/widen in
//! that arm, and the `horizon_adapter` pass-through wrapper are
//! all deleted). Output effect: the pair is the basis for the
//! bounding-box metadata keys 53/54 in
//! `entities::mob_metadata_bytes` (multiplied there by the
//! mob's scale — 1.0 for a spawned stand, but a restored save
//! record can carry another value, and the collision/explosion
//! passes below do not apply that scale), and the same table
//! drives armor-stand collision physics
//! (`move_with_collision` in the generic entity tick) and
//! explosion exposure (`exposure` in the explosion damage
//! pass). Bedrock has no marker/small armor-stand state or
//! input (summon takes spawnEvent/nameTag, no NBT; Mob carries
//! no such flag), so production reaches the
//! normal branch only; the marker/small branches are Horizon's
//! logic retained for the day that state exists, not reachable
//! Bedrock behaviour today. Armor-stand dimensions only; this
//! module carries no passenger attachment sizing for vehicles.

/// Normal armor-stand width, `sized(0.5F, 1.975F)`; single owner
/// for the size. Private: no caller outside this module reads it
/// (production reaches the size only via
/// [`armor_stand_size_wh`]/[`StandSize::size_wh`]), unlike
/// `boats::WIDTH`, which the
/// entities table reads directly.
const WIDTH: f32 = 0.5;
/// Normal armor-stand height; see `WIDTH`.
const HEIGHT: f32 = 1.975;

// Compile-time pins for the vanilla size, so a transposed or
// drifted `WIDTH`/`HEIGHT` edit fails every build -- including
// a bare `cargo check` snapshot that runs no tests -- instead
// of only failing this module's unit tests when they happen
// to run. Bit comparisons, not float equality: for these
// positive values bit order is value order, and the exact
// `f32` bits are the behaviour (see `armor_stand_dimensions`).
/// Bedrock-order `(width, height)` pairs actually returned to
/// callers, precomputed once at compile time. The production
/// caller is in the root crate, where a plain `const fn` call
/// is not guaranteed to fold: without these, every armor-stand
/// size lookup could re-run the halving division and the
/// `f32`-to-`f64` widenings at runtime on the collision /
/// explosion paths. Derived from `WIDTH`/`HEIGHT` (never
/// restated as literals), so they cannot drift from the single
/// owner above; the small pair keeps the exact-halving and
/// `f32`-first widening (see `armor_stand_dimensions`).
const NORMAL_WH: (f64, f64) = (WIDTH as f64, HEIGHT as f64);
const SMALL_WH: (f64, f64) =
    ((WIDTH / 2.0) as f64, (HEIGHT / 2.0) as f64);
const MARKER_WH: (f64, f64) = (0.0, 0.0);
/// The same three pairs as one contiguous table, indexed by
/// the `#[repr(u8)]` discriminant (`Normal` 0, `Small` 1,
/// `Marker` 2 -- declaration order, pinned in the const block
/// below, which also pins every state's pair, so reordering
/// either the variants or these entries fails every build).
/// `size_wh` indexes this instead of matching on the state:
/// the match compiled (rustc `-O`) to two separate per-axis
/// switch tables -- one indexed load for the width, another
/// table base plus load for the height -- while the table
/// form is one base, one scaled index, and the adjacent pair
/// of loads, with no bounds-check branch (the discriminant
/// range is known to the compiler). Same 48 bytes of
/// read-only data, one table instead of two. The wrapper
/// raises the table's alignment from the plain array's 8
/// bytes to 16: each entry is a 16-byte pair loaded as two
/// adjacent `f64`s, and at 8-byte alignment the linker
/// could place the table so a pair straddles a 64-byte
/// cache line (width in one line, height in the next),
/// touching two lines for one lookup. At 16-byte alignment
/// every pair starts at a multiple of 16 and is 16 bytes,
/// so no pair can straddle a cache line. Verified with a
/// standalone `rustc -O` harness: the table's `.p2align`
/// goes 3 -> 4 with the lookup instruction sequence
/// unchanged, and the table stays const-evaluable (a
/// `static` would give one shared copy but cannot be read
/// from the `const fn` accessors).
#[repr(align(16))]
struct AlignedSizeWh([(f64, f64); 3]);
const SIZE_WH: AlignedSizeWh =
    AlignedSizeWh([NORMAL_WH, SMALL_WH, MARKER_WH]);

/// Per-axis views of `SIZE_WH` for the single-axis
/// accessors, derived entry by entry from the pair table
/// (never restated as literals), so `SIZE_WH` stays the
/// single owner and these cannot drift from it -- the
/// correspondence is also pinned in the const block below.
/// Indexing the pair table for one axis strides 16 bytes
/// per state, which no x86-64 addressing mode encodes, so
/// `width`/`height` each paid a separate shift
/// (`shll $4`) before the load; an 8-byte stride is the
/// scaled-index addressing mode itself, so the shift is
/// gone. Verified with a standalone `rustc -O` harness:
/// each accessor goes from shift + base + load to
/// move + base + scaled load, same single `movsd`, same
/// bits. Trade-off, stated plainly: each axis table is
/// 24 bytes of read-only data where it materializes, so
/// a caller using only one axis carries 24 bytes instead
/// of the 48-byte pair table, while a caller using both
/// axes and the pair carries the pair plus 48 bytes.
/// An 8-byte-aligned 8-byte entry can never straddle a
/// 64-byte cache line, so these need no alignment wrapper.
const WIDTHS: [f64; 3] =
    [SIZE_WH.0[0].0, SIZE_WH.0[1].0, SIZE_WH.0[2].0];
const HEIGHTS: [f64; 3] =
    [SIZE_WH.0[0].1, SIZE_WH.0[1].1, SIZE_WH.0[2].1];

const _: () = {
    assert!(WIDTH.to_bits() == 0.5_f32.to_bits());
    assert!(HEIGHT.to_bits() == 1.975_f32.to_bits());
    assert!(WIDTH.to_bits() < HEIGHT.to_bits());
    assert!((WIDTH / 2.0).to_bits() == 0.25_f32.to_bits());
    assert!((HEIGHT / 2.0).to_bits() == 0.9875_f32.to_bits());
    // Pin the returned pairs themselves, not just the axes:
    // a transposed `(height, width)` in `NORMAL_WH`/`SMALL_WH`
    // would pass every axis pin above yet ship a swapped
    // bounding box, and previously only this module's unit
    // tests (not a bare `cargo check` snapshot) would catch it.
    assert!(NORMAL_WH.0.to_bits() == 0.5_f64.to_bits());
    assert!(NORMAL_WH.1.to_bits() == (1.975_f32 as f64).to_bits());
    assert!(SMALL_WH.0.to_bits() == 0.25_f64.to_bits());
    assert!(SMALL_WH.1.to_bits() == (0.9875_f32 as f64).to_bits());
    assert!(MARKER_WH.0.to_bits() == 0.0_f64.to_bits());
    assert!(MARKER_WH.1.to_bits() == 0.0_f64.to_bits());
    assert!(NORMAL_WH.0.to_bits() < NORMAL_WH.1.to_bits());
    assert!(SMALL_WH.0.to_bits() < SMALL_WH.1.to_bits());
    // Pin the flag -> state -> size mapping itself, not just
    // the pairs: swapping the `Small`/`Marker` arms in
    // `size_wh`, or inverting marker-over-small precedence in
    // `from_flags`, would pass every pair pin above yet ship
    // a zero box for a small stand (or a half box for a
    // marker), and previously only this module's unit tests
    // -- not a bare `cargo check` snapshot -- would catch it.
    // `matches!`, not `==`: derived `PartialEq` is not const.
    assert!(matches!(
        StandSize::from_flags(false, false),
        StandSize::Normal
    ));
    assert!(matches!(
        StandSize::from_flags(false, true),
        StandSize::Small
    ));
    assert!(matches!(
        StandSize::from_flags(true, false),
        StandSize::Marker
    ));
    assert!(matches!(
        StandSize::from_flags(true, true),
        StandSize::Marker
    ));
    // Pin the canonical inverse too: `Marker` resolves from
    // two flag pairs, so `to_flags` must name exactly one --
    // `(true, false)`, small dropped because marker wins --
    // and `Small` must come back `(false, true)`, never its
    // transpose `(true, false)`, which would re-decode as
    // the marker zero box. A swapped arm here would pass
    // every pin above and corrupt a persisted state on
    // reload, caught previously by no check at all (there
    // was no inverse to pin).
    assert!(matches!(
        StandSize::Normal.to_flags(),
        (false, false)
    ));
    assert!(matches!(
        StandSize::Small.to_flags(),
        (false, true)
    ));
    assert!(matches!(
        StandSize::Marker.to_flags(),
        (true, false)
    ));
    assert!(matches!(
        StandSize::from_flags(true, true).to_flags(),
        (true, false)
    ));
    assert!(
        StandSize::Normal.size_wh().0.to_bits()
            == 0.5_f64.to_bits()
    );
    assert!(
        StandSize::Normal.size_wh().1.to_bits()
            == (1.975_f32 as f64).to_bits()
    );
    assert!(
        StandSize::Small.size_wh().0.to_bits()
            == 0.25_f64.to_bits()
    );
    assert!(
        StandSize::Small.size_wh().1.to_bits()
            == (0.9875_f32 as f64).to_bits()
    );
    assert!(
        StandSize::Marker.size_wh().0.to_bits()
            == 0.0_f64.to_bits()
    );
    assert!(
        StandSize::Marker.size_wh().1.to_bits()
            == 0.0_f64.to_bits()
    );
    // End to end through the production wrapper, all four
    // flag pairs: the actual production call `(false, false)`
    // (entities arm; transpose-symmetric, so safe today, but
    // pin it anyway so migrating that caller to the typed
    // `StandSize::Normal.size_wh()` is provably bit-identical),
    // marker alone, marker wins over small, and small alone
    // is the half box, not zero.
    assert!(
        armor_stand_size_wh(false, false).0.to_bits()
            == 0.5_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(false, false).1.to_bits()
            == (1.975_f32 as f64).to_bits()
    );
    assert!(
        armor_stand_size_wh(true, false).0.to_bits()
            == 0.0_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(true, false).1.to_bits()
            == 0.0_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(true, true).0.to_bits()
            == 0.0_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(true, true).1.to_bits()
            == 0.0_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(false, true).0.to_bits()
            == 0.25_f64.to_bits()
    );
    assert!(
        armor_stand_size_wh(false, true).1.to_bits()
            == (0.9875_f32 as f64).to_bits()
    );
    // Pin the named axes too: swapping `.0`/`.1` in
    // `width`/`height` would reintroduce exactly the
    // transposition they exist to prevent, and only unit
    // tests would catch it in a bare `cargo check`.
    assert!(StandSize::Normal.width().to_bits() == 0.5_f64.to_bits());
    assert!(
        StandSize::Normal.height().to_bits()
            == (1.975_f32 as f64).to_bits()
    );
    assert!(StandSize::Small.width().to_bits() == 0.25_f64.to_bits());
    assert!(
        StandSize::Small.height().to_bits()
            == (0.9875_f32 as f64).to_bits()
    );
    assert!(StandSize::Marker.width().to_bits() == 0.0_f64.to_bits());
    assert!(StandSize::Marker.height().to_bits() == 0.0_f64.to_bits());
    // Pin the one-byte layout `#[repr(u8)]` guarantees (see
    // `StandSize`): without it the derived `Hash` fed the
    // discriminant to the hasher as an `isize` (eight bytes
    // into SipHash per map/set lookup) instead of one `u8`,
    // and only a unit test -- not a bare `cargo check`
    // snapshot -- would notice the layout drifting back.
    assert!(core::mem::size_of::<StandSize>() == 1);
    assert!(core::mem::align_of::<StandSize>() == 1);
    assert!(core::mem::size_of::<Option<StandSize>>() == 1);
    // Pin the discriminant values themselves: they are the
    // derived `Hash` input (one `u8`, see `StandSize`) and
    // the derived `Ord` order, so reordering the variants
    // -- e.g. into size rank, marker first -- would pass
    // every size/mapping pin above (the matches are by
    // name, `#[default]` still names `Normal`) yet silently
    // renumber the hash input and flip the ordering, and
    // previously only this module's unit tests, not a bare
    // `cargo check` snapshot, would catch it.
    assert!(StandSize::Normal as u8 == 0);
    assert!(StandSize::Small as u8 == 1);
    assert!(StandSize::Marker as u8 == 2);
    // Pin the checked inverse of those discriminants too:
    // `from_discriminant` is the only sanctioned way back
    // from a stored/transmitted byte, so a swapped arm
    // there would decode e.g. a saved `Small` (1) as the
    // marker zero box while every pin above stayed green,
    // and an invalid byte must fail closed (`None`), never
    // fall back to the full-size `Normal` box. Boundary
    // values only here (first invalid, `u8::MAX`); the
    // unit test sweeps every invalid byte.
    assert!(matches!(
        StandSize::from_discriminant(0),
        Some(StandSize::Normal)
    ));
    assert!(matches!(
        StandSize::from_discriminant(1),
        Some(StandSize::Small)
    ));
    assert!(matches!(
        StandSize::from_discriminant(2),
        Some(StandSize::Marker)
    ));
    assert!(matches!(
        StandSize::from_discriminant(3),
        None
    ));
    assert!(matches!(
        StandSize::from_discriminant(u8::MAX),
        None
    ));
    // Pin the encode side through its named owner too:
    // `to_discriminant` is the inverse a save/wire writer
    // must use, so a swapped arm (or a future repr change
    // the raw `as u8` casts above silently followed) fails
    // a bare `cargo check` here instead of persisting e.g.
    // `Small` as the marker byte 2. Round-trip each state
    // through the checked decoder as well.
    assert!(StandSize::Normal.to_discriminant() == 0);
    assert!(StandSize::Small.to_discriminant() == 1);
    assert!(StandSize::Marker.to_discriminant() == 2);
    assert!(matches!(
        StandSize::from_discriminant(
            StandSize::Normal.to_discriminant()
        ),
        Some(StandSize::Normal)
    ));
    assert!(matches!(
        StandSize::from_discriminant(
            StandSize::Small.to_discriminant()
        ),
        Some(StandSize::Small)
    ));
    assert!(matches!(
        StandSize::from_discriminant(
            StandSize::Marker.to_discriminant()
        ),
        Some(StandSize::Marker)
    ));
    // Pin the lookup table's 16-byte alignment (see
    // `AlignedSizeWh`): dropping the wrapper back to a
    // plain `[(f64, f64); 3]` would keep every value pin
    // above green yet let a 16-byte pair straddle a cache
    // line again, and only a unit test -- not a bare
    // `cargo check` snapshot -- would notice. Size pinned
    // too, so the wrapper cannot silently grow padding.
    assert!(core::mem::align_of::<AlignedSizeWh>() == 16);
    assert!(core::mem::size_of::<AlignedSizeWh>() == 48);
    // Pin the per-axis tables against the pair table they
    // are derived from, entry by entry: transposing an
    // axis in `WIDTHS`/`HEIGHTS` (`.1` for `.0`) or
    // reordering their entries would hand a single-axis
    // caller another axis's or state's size while the
    // pair lookup stayed correct, and this makes a bare
    // `cargo check` snapshot fail on it, not only the
    // unit tests. (The literal axis bits are pinned via
    // `width`/`height` above.)
    let mut axis_index = 0;
    while axis_index < 3 {
        assert!(
            WIDTHS[axis_index].to_bits()
                == SIZE_WH.0[axis_index].0.to_bits()
        );
        assert!(
            HEIGHTS[axis_index].to_bits()
                == SIZE_WH.0[axis_index].1.to_bits()
        );
        axis_index += 1;
    }
    // Pin the zero-box predicate too: `has_box` is the
    // named owner of "marker means no box", so inverting
    // it (or tying it to `Small` instead) would make a
    // collision/explosion pass skip every sized stand and
    // keep the marker, while every size pin above stayed
    // green. Marker wins over small here as everywhere:
    // both marker flag pairs have no box.
    assert!(StandSize::Normal.has_box());
    assert!(StandSize::Small.has_box());
    assert!(!StandSize::Marker.has_box());
    assert!(StandSize::from_flags(false, false).has_box());
    assert!(StandSize::from_flags(false, true).has_box());
    assert!(!StandSize::from_flags(true, false).has_box());
    assert!(!StandSize::from_flags(true, true).has_box());
};

/// The three size states Horizon's branch selects between.
/// Spelled as an enum, not left as the raw `(marker, small)`
/// bool pair, because the two flags are the same type and
/// transposing them is silently catastrophic rather than a
/// compile error: intended small-only `(false, true)` swapped
/// to `(true, false)` yields the marker zero box instead of
/// the half-size box. Resolving the flags to a named state
/// exactly once, here, keeps the marker-over-small precedence
/// in one exhaustive mapping that no later branch reordering
/// in the size selection can invert; the size lookup below
/// is then over states, not over flag combinations.
/// Public for the same reason: a caller that already knows
/// which state it means names it ([`StandSize::size_wh`])
/// instead of re-encoding it as two same-typed bools at the
/// call site, where the transposition hazard would return.
/// `Hash` alongside `Eq` so the named state itself can key a
/// map/set: keying by the raw flag pair instead would split
/// one state into two keys (`(true, false)` and `(true, true)`
/// are both `Marker`) and reintroduce the transposition hazard.
/// `#[repr(u8)]` for that hashing: the derived `Hash` of a
/// plain fieldless enum feeds its discriminant to the hasher
/// as an `isize`, so every map/set lookup pushed eight bytes
/// through SipHash for a three-state value; with `repr(u8)`
/// it feeds a single `u8` (`write_u8`), at the same one-byte
/// size/alignment the enum already had. The implicit
/// discriminant values are unchanged (`Normal` 0, `Small` 1,
/// `Marker` 2 -- declaration order, *not* size rank, so never
/// read `as u8` as "bigger box"); only the hash input width
/// changes, and hash values are not persisted anywhere.
/// `PartialOrd`/`Ord` alongside `Hash` so the state can also
/// key a `BTreeMap`/`BTreeSet`: without them the only keyed
/// containers available were hash ones, so deduplicating or
/// grouping three known states paid a SipHash and a hash
/// table where a few one-byte discriminant compares in a
/// B-tree suffice (and B-tree iteration order is stable,
/// unlike `HashSet`'s). The derived order is declaration
/// order -- `Normal < Small < Marker` -- which is *not*
/// size rank (the boxes shrink along it); it exists for
/// keying/deduplication only, never sort stands by it
/// expecting bigger boxes first. The discriminants behind
/// both the hash input and this order are pinned in the
/// const block above, so reordering variants to "fix" the
/// order into size rank fails every build instead of
/// silently renumbering both.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[repr(u8)]
pub enum StandSize {
    /// Full `sized(0.5F, 1.975F)` box; the only state
    /// production reaches today (see module docs), and the
    /// default state: a freshly spawned stand is neither
    /// small nor a marker. Declared here, in the single
    /// owner, so a state struct embedding `StandSize` can
    /// derive `Default` instead of hand-writing which state
    /// is the default (or falling back to the bool pair).
    #[default]
    Normal,
    /// Half-size box.
    Small,
    /// No box at all; wins over `Small`.
    Marker,
}

impl StandSize {
    /// Marker wins over small (Horizon's branch order). The
    /// one place raw flags become a state; callers holding
    /// flags resolve them here, once, rather than passing the
    /// pair onward.
    #[must_use]
    #[inline(always)]
    pub const fn from_flags(marker: bool, small: bool) -> Self {
        match (marker, small) {
            (true, _) => Self::Marker,
            (false, true) => Self::Small,
            (false, false) => Self::Normal,
        }
    }

    /// Canonical inverse of [`StandSize::from_flags`]:
    /// the one `(marker, small)` pair that names this
    /// state when flags must be written back out (a save
    /// record, a wire field). Without it a caller holding
    /// a state hand-matched the pairs outside this single
    /// owner, where transposing `Small`'s `(false, true)`
    /// to `(true, false)` silently re-decodes as the
    /// marker zero box on reload -- the exact hazard the
    /// enum exists to remove, reintroduced on the way
    /// out. `Marker` canonicalizes to `(true, false)`:
    /// it also resolves from `(true, true)`, but marker
    /// wins over small, so the small flag carries no
    /// state and is dropped rather than preserved;
    /// `from_flags(state.to_flags())` is the same state
    /// (and size) for every state, pinned in the const
    /// block above.
    #[must_use]
    #[inline(always)]
    pub const fn to_flags(self) -> (bool, bool) {
        match self {
            Self::Normal => (false, false),
            Self::Small => (false, true),
            Self::Marker => (true, false),
        }
    }

    /// Checked inverse of the pinned discriminant
    /// (`Normal` 0, `Small` 1, `Marker` 2 -- declaration
    /// order, not size rank): the one way back from a
    /// stored or transmitted byte to a state. Without it a
    /// caller holding such a byte had only bad options:
    /// `transmute` (undefined behaviour for any byte above
    /// 2, and the invalid value would then index `SIZE_WH`
    /// out of bounds in `size_wh`), indexing the size table
    /// directly (panics on an invalid byte, and skips the
    /// named state entirely), or hand-matching the numbers
    /// outside this single owner, where a swapped arm
    /// silently decodes one state as another's box. An
    /// invalid byte is `None` -- fail closed, never a
    /// fallback to the full-size `Normal` box for a stand
    /// that may have been a marker. The `Option` costs no
    /// extra byte (`Option<StandSize>` is one byte, pinned
    /// in the const block above), and a standalone
    /// `rustc -O` harness compiles the match branchless
    /// (one compare against 3, one `cmov` selecting the
    /// `None` sentinel), so the check is not a reason to
    /// reach for the unchecked forms.
    #[must_use]
    #[inline(always)]
    pub const fn from_discriminant(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Normal),
            1 => Some(Self::Small),
            2 => Some(Self::Marker),
            _ => None,
        }
    }

    /// The pinned discriminant byte for this state
    /// (`Normal` 0, `Small` 1, `Marker` 2 -- declaration
    /// order, not size rank): the encode side of
    /// [`StandSize::from_discriminant`], owned here like
    /// [`StandSize::to_flags`] owns the flag encoding.
    /// Without it a save/wire writer hand-cast the state
    /// outside this owner, where the cast width is the
    /// caller's choice -- `as usize`/`as isize` silently
    /// widens the stored field to eight bytes that the
    /// one-byte checked decoder never agreed to read --
    /// and a future repr change would be followed
    /// silently by every such cast instead of failing at
    /// this single definition (pinned in the const block
    /// above). `from_discriminant(state.to_discriminant())`
    /// is the same state for every state. The body is the
    /// identity cast, so it costs nothing over the raw
    /// form: a standalone `rustc -O` harness compiles it
    /// to the same move-and-return as `state as u8`.
    #[must_use]
    #[inline(always)]
    pub const fn to_discriminant(self) -> u8 {
        self as u8
    }

    /// Bedrock-order `(width, height)`, both `f64`, for this
    /// state: the typed entry point, with no bool pair to
    /// transpose. Same values as [`armor_stand_size_wh`] for
    /// the flags that resolve to this state.
    #[must_use]
    #[inline(always)]
    pub const fn size_wh(self) -> (f64, f64) {
        // One indexed load of the precomputed pair (see
        // `SIZE_WH`), no per-call division, widening, or
        // per-axis switch tables; `#[inline(always)]` (not
        // the `#[inline]` hint, which the compiler may
        // decline across the crate boundary) guarantees the
        // root-crate caller folds the lookup to the immediate
        // pair instead of a cross-crate call on the
        // collision/explosion paths. Same for the other tiny
        // accessors in this module: each body is one lookup
        // or match, so forced inlining cannot bloat the caller.
        SIZE_WH.0[self as usize]
    }

    /// Width axis alone, named so a single-axis caller never
    /// destructures the `(width, height)` tuple — whose order
    /// is the reverse of Horizon's `(height, width)` pair, so
    /// a transposed destructure silently swaps the axes.
    /// Reads the one axis from `WIDTHS`, the per-axis view
    /// derived from `SIZE_WH` (the single owner), instead
    /// of materializing the whole pair via
    /// [`StandSize::size_wh`] and discarding the height: at
    /// `opt-level=0` the pair form loads both `f64`s (the
    /// height load is dead), while this loads only the
    /// width, and optimized code drops the 16-byte-stride
    /// shift the pair table needed (see `WIDTHS`). Same
    /// index, same bits.
    #[must_use]
    #[inline(always)]
    pub const fn width(self) -> f64 {
        WIDTHS[self as usize]
    }

    /// Height axis alone, from `HEIGHTS`; see
    /// [`StandSize::width`].
    #[must_use]
    #[inline(always)]
    pub const fn height(self) -> f64 {
        HEIGHTS[self as usize]
    }

    /// Whether this state has a bounding box at all:
    /// `Normal` and `Small` do, `Marker` is the zero box.
    /// The named owner of that fact, so a pass that must
    /// skip a boxless stand (collision, explosion
    /// exposure, bounding-box metadata) asks here instead
    /// of re-deriving it outside this module -- either as
    /// a float comparison against a zero axis
    /// (`width() == 0.0`, which restates "zero means
    /// marker" at every call site and breaks silently if
    /// a sized state ever gains a zero axis) or as bare
    /// knowledge that `Marker` is the boxless state.
    /// Exactly `!matches!(self, Self::Marker)`, and for
    /// flag holders exactly `!marker` (marker wins over
    /// small, so `(true, true)` has no box either); both
    /// equivalences are pinned in the const block above
    /// and the unit tests. Zero cost over the open-coded
    /// forms: a standalone `rustc -O` harness compiles it
    /// to the same discriminant compare (`cmpb $2` plus a
    /// `setcc`) the compiler already reduced
    /// `width() != 0.0` to, with no table load in the
    /// source form either.
    #[must_use]
    #[inline(always)]
    pub const fn has_box(self) -> bool {
        !matches!(self, Self::Marker)
    }
}

/// Armor stands are sized(0.5F, 1.975F), half that when small, nothing as a
/// marker (marker wins over small). Returns `(height, width)` — note
/// the order: the height is carried widened from `f32` to `f64`
/// (the type the Bedrock size table, collision move, and
/// explosion exposure consume), while the width is narrowed back
/// to the exact `f32` it originated as. The widening must stay
/// `f32`-first: `1.975_f32 as f64` is 1.975000023841858, not the
/// `f64` literal 1.975, and a cleanup to `f64` literals would
/// silently shrink the collision/explosion box (the metadata
/// cast back to `f32` would hide it). Test-only on
/// purpose: production takes the precomputed Bedrock-order
/// pair from [`StandSize::size_wh`]/[`armor_stand_size_wh`]
/// directly and never calls this Horizon-order view, so
/// leaving it ungated shipped a dead private function (a
/// `dead_code` warning in every non-test build) for a pair
/// no outside caller may take anyway, lest 0.5/1.975 be
/// silently transposed into the bounding-box metadata (it
/// previously was `pub` with zero external callers).
/// The small size is derived by exact halving (a power-of-two
/// divisor, so bit-identical to the 0.25 / 0.9875 literals)
/// instead of restating it, so the two sizes cannot drift apart.
#[cfg(test)]
#[must_use]
const fn armor_stand_dimensions(size: StandSize) -> (f64, f32) {
    // Derived from the precomputed Bedrock-order pair so the
    // halving/widening has one owner (`SMALL_WH`/`NORMAL_WH`);
    // narrowing the width back to `f32` is exact because every
    // width originated as an `f32` (`WIDTH` or its exact half).
    let (width, height) = size.size_wh();
    (height, width as f32)
}

/// Bedrock-order `(width, height)`, both `f64`: the shape
/// `entities::generic_entity_size` returns, and its armor-stand
/// arm takes this directly (no hand swap/widen of the private
/// Horizon-order `(height, width)` pair, the one
/// place a transposed 0.5/1.975 could silently enter the
/// bounding-box metadata). It resolves the flags once via
/// [`StandSize`], so the size still has exactly one owner;
/// marker/small reach production only once Bedrock gains
/// that state (see module
/// docs), so the entities arm passes `(false, false)`.
/// Kept for that existing caller; new callers should name the
/// state via [`StandSize::size_wh`] instead, since this
/// signature cannot distinguish `(marker, small)` from its
/// transpose. Deliberately not `#[deprecated]`: the sole
/// caller lives in the shared entities file (integrator
/// owned), so deprecating here would only add a build
/// warning there until that migration lands; the migration
/// to `StandSize::Normal.size_wh()` is pinned bit-identical
/// by this module's const block and tests, so it is a no-op
/// whenever the integrator makes it.
#[must_use]
#[inline(always)]
pub const fn armor_stand_size_wh(marker: bool, small: bool) -> (f64, f64) {
    StandSize::from_flags(marker, small).size_wh()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_by_branch() {
        // Normal: the production-wired branch.
        assert_eq!(
            armor_stand_dimensions(StandSize::Normal),
            (f64::from(1.975_f32), 0.5)
        );
        // Small: exactly half the normal size.
        assert_eq!(
            armor_stand_dimensions(StandSize::Small),
            (f64::from(0.9875_f32), 0.25)
        );
        // Marker: no size.
        assert_eq!(
            armor_stand_dimensions(StandSize::Marker),
            (0.0, 0.0)
        );
    }

    #[test]
    fn size_wh_is_bedrock_order_for_every_branch() {
        // (width, height): normal, small, marker (wins over small).
        assert_eq!(
            armor_stand_size_wh(false, false),
            (0.5, f64::from(1.975_f32))
        );
        assert_eq!(
            armor_stand_size_wh(false, true),
            (0.25, f64::from(0.9875_f32))
        );
        assert_eq!(armor_stand_size_wh(true, false), (0.0, 0.0));
        assert_eq!(armor_stand_size_wh(true, true), (0.0, 0.0));
        // Never transposed relative to the Horizon-order pair, and
        // usable in const context by the size table.
        const NORMAL: (f64, f64) = armor_stand_size_wh(false, false);
        for (marker, small) in [
            (false, false),
            (false, true),
            (true, false),
            (true, true),
        ] {
            let (height, width) = armor_stand_dimensions(
                StandSize::from_flags(marker, small),
            );
            assert_eq!(
                armor_stand_size_wh(marker, small),
                (f64::from(width), height)
            );
        }
        // Pin the const-evaluated pair to the literal size, not to
        // the function itself (a self-comparison would pass even
        // if WIDTH/HEIGHT were transposed).
        assert_eq!(NORMAL, (0.5, f64::from(1.975_f32)));
    }

    #[test]
    fn height_is_f32_widened_not_f64_literal() {
        // The collision move and explosion exposure consume the
        // f64 height directly, so its exact bits are behaviour:
        // 1.975_f32 widened is 1.975000023841858, distinct from
        // the f64 literal 1.975. A cleanup of WIDTH/HEIGHT to
        // f64 literals would pass every metadata check (the
        // metadata cast back to f32 hides it) while silently
        // shrinking the physics box; pin the bits so it cannot.
        let (width, height) = armor_stand_size_wh(false, false);
        assert_eq!(height.to_bits(), f64::from(1.975_f32).to_bits());
        assert_ne!(height.to_bits(), 1.975_f64.to_bits());
        assert_eq!(width.to_bits(), 0.5_f64.to_bits());
        let (small_width, small_height) =
            armor_stand_size_wh(false, true);
        assert_eq!(
            small_height.to_bits(),
            f64::from(0.9875_f32).to_bits()
        );
        assert_ne!(small_height.to_bits(), 0.9875_f64.to_bits());
        // Exact halving in both axes, and width stays the
        // smaller axis in every sized branch (a transposed pair
        // would invert this even if the literals above drifted).
        assert_eq!(small_height, height / 2.0);
        assert_eq!(small_width, width / 2.0);
        assert!(width < height && small_width < small_height);
        // Marker is positive zero in both axes, not -0.0, so
        // the metadata encoding is the plain zero box.
        let (marker_width, marker_height) =
            armor_stand_size_wh(true, true);
        assert_eq!(marker_width.to_bits(), 0.0_f64.to_bits());
        assert_eq!(marker_height.to_bits(), 0.0_f64.to_bits());
    }

    #[test]
    fn flags_resolve_to_named_state_marker_wins() {
        // Every flag combination maps to exactly one state, and
        // marker wins over small; the transposed pair is a
        // different state with a different (zero) size, which is
        // why the flags are resolved once instead of being
        // re-read by each size branch.
        assert_eq!(
            StandSize::from_flags(false, false),
            StandSize::Normal
        );
        assert_eq!(
            StandSize::from_flags(false, true),
            StandSize::Small
        );
        assert_eq!(
            StandSize::from_flags(true, false),
            StandSize::Marker
        );
        assert_eq!(
            StandSize::from_flags(true, true),
            StandSize::Marker
        );
        assert_ne!(
            StandSize::from_flags(false, true),
            StandSize::from_flags(true, false)
        );
        // The three states have three distinct sizes, ordered
        // marker < small < normal in both axes.
        let normal = armor_stand_size_wh(false, false);
        let small = armor_stand_size_wh(false, true);
        let marker = armor_stand_size_wh(true, true);
        assert!(marker.0 < small.0 && small.0 < normal.0);
        assert!(marker.1 < small.1 && small.1 < normal.1);
    }

    #[test]
    fn wire_f32_cast_is_exact_and_sizes_are_finite() {
        // The metadata pass encodes keys 53/54 as f32
        // (`lef32(width as f32)`), so the cast back from the
        // f64 pair must land on the exact vanilla f32 values
        // in every branch: a size that only looked right in
        // f64 could still ship a wrong bounding box.
        let cases = [
            ((false, false), (0.5_f32, 1.975_f32)),
            ((false, true), (0.25_f32, 0.9875_f32)),
            ((true, false), (0.0_f32, 0.0_f32)),
            ((true, true), (0.0_f32, 0.0_f32)),
        ];
        for ((marker, small), (want_w, want_h)) in cases {
            let (width, height) =
                armor_stand_size_wh(marker, small);
            assert_eq!((width as f32).to_bits(), want_w.to_bits());
            assert_eq!(
                (height as f32).to_bits(),
                want_h.to_bits()
            );
            // A NaN, infinite, or negative axis would poison
            // the metadata, collision move, and explosion
            // exposure that consume this pair unchecked.
            assert!(width.is_finite() && height.is_finite());
            assert!(width >= 0.0 && height >= 0.0);
        }
        // Every branch is const-evaluable, not just normal, so
        // a future size table can inline any of them.
        const SMALL: (f64, f64) =
            armor_stand_size_wh(false, true);
        const MARKER: (f64, f64) =
            armor_stand_size_wh(true, true);
        assert_eq!(SMALL, (0.25, f64::from(0.9875_f32)));
        assert_eq!(MARKER, (0.0, 0.0));
    }

    #[test]
    fn typed_state_entry_matches_bool_wrapper() {
        // The typed entry names the state, so small can never
        // be read as marker by transposing two bools; it must
        // still agree with the wrapper for every flag pair,
        // and each state keeps its own literal size.
        assert_eq!(
            StandSize::Normal.size_wh(),
            (0.5, f64::from(1.975_f32))
        );
        assert_eq!(
            StandSize::Small.size_wh(),
            (0.25, f64::from(0.9875_f32))
        );
        assert_eq!(StandSize::Marker.size_wh(), (0.0, 0.0));
        for (marker, small) in [
            (false, false),
            (false, true),
            (true, false),
            (true, true),
        ] {
            assert_eq!(
                StandSize::from_flags(marker, small).size_wh(),
                armor_stand_size_wh(marker, small)
            );
        }
        // Const-evaluable through the typed entry too.
        const SMALL: (f64, f64) = StandSize::Small.size_wh();
        assert_eq!(SMALL, (0.25, f64::from(0.9875_f32)));
    }

    #[test]
    fn precomputed_pairs_are_bit_exact_and_returned() {
        // The speed path returns precomputed constants, so pin
        // those constants to literal bits (not to the functions
        // returning them) and pin each state to its constant:
        // a transposed or `f64`-literal pair would otherwise
        // ship silently on the inlined production path.
        assert_eq!(NORMAL_WH.0.to_bits(), 0.5_f64.to_bits());
        assert_eq!(
            NORMAL_WH.1.to_bits(),
            f64::from(1.975_f32).to_bits()
        );
        assert_eq!(SMALL_WH.0.to_bits(), 0.25_f64.to_bits());
        assert_eq!(
            SMALL_WH.1.to_bits(),
            f64::from(0.9875_f32).to_bits()
        );
        assert_eq!(MARKER_WH, (0.0, 0.0));
        assert_eq!(StandSize::Normal.size_wh(), NORMAL_WH);
        assert_eq!(StandSize::Small.size_wh(), SMALL_WH);
        assert_eq!(StandSize::Marker.size_wh(), MARKER_WH);
        // The Horizon-order view narrows the width back to the
        // exact originating `f32` in every branch.
        for size in [
            StandSize::Normal,
            StandSize::Small,
            StandSize::Marker,
        ] {
            let (height, width) = armor_stand_dimensions(size);
            assert_eq!(
                (f64::from(width), height),
                size.size_wh()
            );
        }
    }

    #[test]
    fn horizon_order_dimensions_are_const_and_bit_exact() {
        // Regression: `armor_stand_dimensions` is test-only
        // (`#[cfg(test)]`) because production takes the
        // precomputed Bedrock-order pair directly and the
        // ungated helper was dead code in non-test builds.
        // Gating it must not change the Horizon-order values
        // it pins, and it must stay const-evaluable here.
        const DIMS: [(f64, f32); 3] = [
            armor_stand_dimensions(StandSize::Normal),
            armor_stand_dimensions(StandSize::Small),
            armor_stand_dimensions(StandSize::Marker),
        ];
        assert_eq!(
            DIMS[0].0.to_bits(),
            f64::from(1.975_f32).to_bits()
        );
        assert_eq!(DIMS[0].1.to_bits(), 0.5_f32.to_bits());
        assert_eq!(
            DIMS[1].0.to_bits(),
            f64::from(0.9875_f32).to_bits()
        );
        assert_eq!(DIMS[1].1.to_bits(), 0.25_f32.to_bits());
        assert_eq!(DIMS[2].0.to_bits(), 0.0_f64.to_bits());
        assert_eq!(DIMS[2].1.to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn flag_mapping_is_const_pinned_end_to_end() {
        // Regression: the size pairs were compile-time pinned
        // but the flag -> state -> size mapping was not, so
        // swapping the Small/Marker arms or inverting marker
        // precedence passed a bare `cargo check` snapshot and
        // was caught only when unit tests ran. All four flag
        // combinations and all three states are now pinned in
        // the `const _` block above; this pins the same
        // mapping as const-evaluated values against literals.
        const BY_FLAGS: [(f64, f64); 4] = [
            armor_stand_size_wh(false, false),
            armor_stand_size_wh(false, true),
            armor_stand_size_wh(true, false),
            armor_stand_size_wh(true, true),
        ];
        const BY_STATE: [(f64, f64); 3] = [
            StandSize::Normal.size_wh(),
            StandSize::Small.size_wh(),
            StandSize::Marker.size_wh(),
        ];
        assert_eq!(BY_FLAGS[0], (0.5, f64::from(1.975_f32)));
        assert_eq!(BY_FLAGS[1], (0.25, f64::from(0.9875_f32)));
        assert_eq!(BY_FLAGS[2], (0.0, 0.0));
        // Marker wins over small: identical to marker alone,
        // and distinct from the small half box.
        assert_eq!(BY_FLAGS[3], BY_FLAGS[2]);
        assert_ne!(BY_FLAGS[3], BY_FLAGS[1]);
        assert_eq!(BY_STATE[0], BY_FLAGS[0]);
        assert_eq!(BY_STATE[1], BY_FLAGS[1]);
        assert_eq!(BY_STATE[2], BY_FLAGS[2]);
        assert_eq!(
            BY_FLAGS[1].1.to_bits(),
            f64::from(0.9875_f32).to_bits()
        );
        assert_eq!(BY_FLAGS[3].0.to_bits(), 0.0_f64.to_bits());
        assert_eq!(BY_FLAGS[3].1.to_bits(), 0.0_f64.to_bits());
        // Regression (bool-pair caller note): the sole
        // production caller (entities arm, shared/integrator
        // file) still passes the transpose-symmetric
        // `(false, false)`, so no live transposition bug, but
        // it has not migrated to the typed entry yet. Pin
        // that migration as a bit-exact no-op here, in this
        // module, so the integrator change cannot drift the
        // bounding box when it lands.
        const PRODUCTION: (f64, f64) =
            armor_stand_size_wh(false, false);
        const TYPED: (f64, f64) = StandSize::Normal.size_wh();
        assert_eq!(PRODUCTION.0.to_bits(), TYPED.0.to_bits());
        assert_eq!(PRODUCTION.1.to_bits(), TYPED.1.to_bits());
        assert_eq!(PRODUCTION, (0.5, f64::from(1.975_f32)));
    }

    #[test]
    fn default_is_normal_full_size() {
        // Regression: `StandSize` had no `Default`, so a
        // state struct embedding it could not derive
        // `Default` and had to hand-write "normal is the
        // default" outside this single owner. The default
        // is the full-size normal stand (neither small nor
        // marker), bit-identical to the production pair.
        assert_eq!(StandSize::default(), StandSize::Normal);
        assert_eq!(
            StandSize::default(),
            StandSize::from_flags(false, false)
        );
        let (width, height) = StandSize::default().size_wh();
        assert_eq!(width.to_bits(), 0.5_f64.to_bits());
        assert_eq!(
            height.to_bits(),
            f64::from(1.975_f32).to_bits()
        );
        assert_ne!(
            StandSize::default().size_wh(),
            StandSize::Small.size_wh()
        );
        assert_ne!(
            StandSize::default().size_wh(),
            StandSize::Marker.size_wh()
        );
        // The embedding case that previously did not compile.
        #[derive(Default)]
        struct Holder {
            size: StandSize,
        }
        assert_eq!(Holder::default().size, StandSize::Normal);
    }

    #[test]
    fn named_state_is_a_hash_key_without_flag_split() {
        // Regression: `StandSize` was `Eq` but not `Hash`, so
        // it could not key a map/set and callers had to key by
        // the raw `(marker, small)` pair -- which splits the
        // one Marker state into two distinct keys, `(true,
        // false)` and `(true, true)`, and reintroduces the
        // bool-transposition hazard. The named state must
        // deduplicate by resolved state, not by raw flags.
        use std::collections::HashSet;

        let states: HashSet<StandSize> = [
            StandSize::from_flags(false, false),
            StandSize::from_flags(false, true),
            StandSize::from_flags(true, false),
            // Marker wins over small: same key as above, not
            // a fourth entry.
            StandSize::from_flags(true, true),
            StandSize::default(),
        ]
        .into_iter()
        .collect();
        assert_eq!(states.len(), 3);
        assert!(states.contains(&StandSize::Normal));
        assert!(states.contains(&StandSize::Small));
        assert!(states.contains(&StandSize::Marker));
        // A struct embedding the state can now derive `Hash`
        // too, instead of hand-writing it outside this owner.
        #[derive(PartialEq, Eq, Hash)]
        struct Holder {
            size: StandSize,
        }
        let holders: HashSet<Holder> = [
            Holder {
                size: StandSize::from_flags(true, false),
            },
            Holder {
                size: StandSize::from_flags(true, true),
            },
        ]
        .into_iter()
        .collect();
        assert_eq!(holders.len(), 1);
    }

    #[test]
    fn named_axes_are_not_transposed() {
        // Regression: the typed entry still returned only the
        // `(width, height)` tuple, reverse of Horizon's
        // `(height, width)`, so a single-axis caller
        // destructuring it could silently swap the axes.
        // `width()`/`height()` name each axis; pin them to
        // literal bits (not just to `size_wh`, which a swapped
        // `.0`/`.1` in both would still satisfy per-axis only
        // if the tuple itself were transposed too).
        assert_eq!(StandSize::Normal.width().to_bits(), 0.5_f64.to_bits());
        assert_eq!(
            StandSize::Normal.height().to_bits(),
            f64::from(1.975_f32).to_bits()
        );
        assert_eq!(StandSize::Small.width().to_bits(), 0.25_f64.to_bits());
        assert_eq!(
            StandSize::Small.height().to_bits(),
            f64::from(0.9875_f32).to_bits()
        );
        assert_eq!(StandSize::Marker.width().to_bits(), 0.0_f64.to_bits());
        assert_eq!(StandSize::Marker.height().to_bits(), 0.0_f64.to_bits());
        for size in [
            StandSize::Normal,
            StandSize::Small,
            StandSize::Marker,
        ] {
            assert_eq!((size.width(), size.height()), size.size_wh());
        }
        // Width is the smaller axis in every sized branch, and
        // both accessors stay const-evaluable.
        assert!(StandSize::Normal.width() < StandSize::Normal.height());
        assert!(StandSize::Small.width() < StandSize::Small.height());
        const W: f64 = StandSize::Normal.width();
        const H: f64 = StandSize::Normal.height();
        assert_eq!((W, H), (0.5, f64::from(1.975_f32)));
    }

    #[test]
    fn hash_feeds_one_u8_not_an_isize() {
        // Regression: `StandSize` gained `Hash` so it can key
        // a map/set, but as a plain fieldless enum the derived
        // `Hash` fed the discriminant to the hasher via
        // `write_isize` -- eight bytes through SipHash on
        // every lookup for a three-state value.
        // `#[repr(u8)]` makes it feed one `u8` instead, at
        // the same one-byte size. Pin the exact hasher calls
        // (not just that hashes differ, which the slow form
        // also satisfied), the unchanged discriminant values,
        // and that both marker flag pairs hash identically.
        use std::hash::{Hash, Hasher};

        #[derive(Default)]
        struct Recorder {
            u8s: Vec<u8>,
            wide_writes: usize,
        }
        impl Hasher for Recorder {
            fn finish(&self) -> u64 {
                0
            }
            fn write(&mut self, bytes: &[u8]) {
                self.wide_writes += bytes.len();
            }
            fn write_u8(&mut self, value: u8) {
                self.u8s.push(value);
            }
            fn write_isize(&mut self, _value: isize) {
                self.wide_writes += core::mem::size_of::<isize>();
            }
        }
        fn recorded(size: StandSize) -> Recorder {
            let mut recorder = Recorder::default();
            size.hash(&mut recorder);
            recorder
        }

        for (size, want) in [
            (StandSize::Normal, 0_u8),
            (StandSize::Small, 1),
            (StandSize::Marker, 2),
        ] {
            let recorder = recorded(size);
            assert_eq!(recorder.u8s, [want]);
            assert_eq!(recorder.wide_writes, 0);
            // `repr(u8)` must not renumber the states.
            assert_eq!(size as u8, want);
        }
        // Marker wins over small in the hash input too: one
        // key, not two, whichever flag pair resolved to it.
        assert_eq!(
            recorded(StandSize::from_flags(true, false)).u8s,
            recorded(StandSize::from_flags(true, true)).u8s
        );
        assert_eq!(core::mem::size_of::<StandSize>(), 1);
        assert_eq!(core::mem::align_of::<StandSize>(), 1);
        assert_eq!(core::mem::size_of::<Option<StandSize>>(), 1);
    }

    #[test]
    fn named_state_is_a_btree_key_in_declaration_order() {
        // Regression: `StandSize` was `Eq + Hash` but not
        // `Ord`, so it could not key a `BTreeMap`/`BTreeSet`
        // and grouping/deduplicating the three states forced
        // a SipHash hash table (with unstable iteration
        // order) where a few one-byte discriminant compares
        // suffice. It must deduplicate by resolved state in
        // a B-tree too -- both marker flag pairs are the one
        // `Marker` key, not two entries.
        use std::collections::{BTreeMap, BTreeSet};

        let states: BTreeSet<StandSize> = [
            StandSize::from_flags(true, true),
            StandSize::from_flags(false, true),
            StandSize::from_flags(true, false),
            StandSize::from_flags(false, false),
            StandSize::default(),
        ]
        .into_iter()
        .collect();
        assert_eq!(states.len(), 3);
        // Derived order is declaration order, pinned so it
        // is never mistaken for size rank: the boxes shrink
        // along `Normal < Small < Marker`.
        let ordered: Vec<StandSize> =
            states.into_iter().collect();
        assert_eq!(
            ordered,
            [
                StandSize::Normal,
                StandSize::Small,
                StandSize::Marker
            ]
        );
        assert!(StandSize::Normal < StandSize::Small);
        assert!(StandSize::Small < StandSize::Marker);
        assert!(
            StandSize::Normal.width()
                > StandSize::Small.width()
        );
        assert!(
            StandSize::Small.width()
                > StandSize::Marker.width()
        );
        // Consistent with `Eq`: equal states compare equal,
        // distinct states never do, so B-tree keying cannot
        // merge two states the hash keying kept apart.
        for (a, b) in [
            (StandSize::Normal, StandSize::Small),
            (StandSize::Normal, StandSize::Marker),
            (StandSize::Small, StandSize::Marker),
        ] {
            assert_ne!(a.cmp(&b), core::cmp::Ordering::Equal);
            assert_ne!(a, b);
        }
        assert_eq!(
            StandSize::from_flags(true, true)
                .cmp(&StandSize::from_flags(true, false)),
            core::cmp::Ordering::Equal
        );
        // The embedding case that previously did not
        // compile: a struct holding the state derives `Ord`
        // and keys a `BTreeMap` directly.
        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        struct Holder {
            size: StandSize,
        }
        let mut by_state: BTreeMap<Holder, (f64, f64)> =
            BTreeMap::new();
        for (marker, small) in [
            (false, false),
            (false, true),
            (true, false),
            (true, true),
        ] {
            let size = StandSize::from_flags(marker, small);
            by_state.insert(Holder { size }, size.size_wh());
        }
        assert_eq!(by_state.len(), 3);
        assert_eq!(
            by_state[&Holder {
                size: StandSize::Marker
            }],
            (0.0, 0.0)
        );
        // Discriminants behind both the hash input and this
        // order, as const-evaluated values: reordering the
        // variants would renumber both, and the const block
        // above now fails a bare `cargo check` on it, not
        // only this test.
        const DISCRIMINANTS: [u8; 3] = [
            StandSize::Normal as u8,
            StandSize::Small as u8,
            StandSize::Marker as u8,
        ];
        assert_eq!(DISCRIMINANTS, [0, 1, 2]);
    }

    #[test]
    fn forced_inline_accessors_are_bit_exact_at_runtime() {
        // Regression: the tiny accessors carried only the
        // `#[inline]` hint, which the compiler may decline
        // across the crate boundary, leaving a cross-crate
        // call (twice: `from_flags` then `size_wh`) on the
        // collision/explosion size path. They are now
        // `#[inline(always)]`. Inlining itself is not
        // runtime-observable, so pin the semantics it must
        // preserve on runtime inputs: `black_box` keeps
        // these from const-folding like every literal call
        // above, exercising the actual match/lookup chain.
        use std::hint::black_box;

        for ((marker, small), want) in [
            ((false, false), (0.5_f64, f64::from(1.975_f32))),
            ((false, true), (0.25_f64, f64::from(0.9875_f32))),
            ((true, false), (0.0_f64, 0.0_f64)),
            // Marker wins over small at runtime too.
            ((true, true), (0.0_f64, 0.0_f64)),
        ] {
            let got = armor_stand_size_wh(
                black_box(marker),
                black_box(small),
            );
            assert_eq!(got.0.to_bits(), want.0.to_bits());
            assert_eq!(got.1.to_bits(), want.1.to_bits());
            let state = StandSize::from_flags(
                black_box(marker),
                black_box(small),
            );
            assert_eq!(black_box(state).size_wh(), got);
            assert_eq!(
                (state.width().to_bits(), state.height().to_bits()),
                (want.0.to_bits(), want.1.to_bits())
            );
        }
        for (state, want) in [
            (StandSize::Normal, (0.5_f64, f64::from(1.975_f32))),
            (StandSize::Small, (0.25_f64, f64::from(0.9875_f32))),
            (StandSize::Marker, (0.0_f64, 0.0_f64)),
        ] {
            let state = black_box(state);
            assert_eq!(state.size_wh(), want);
            assert_eq!(state.width().to_bits(), want.0.to_bits());
            assert_eq!(state.height().to_bits(), want.1.to_bits());
        }
    }

    #[test]
    fn size_lookup_table_is_indexed_by_discriminant() {
        // Regression: `size_wh` matched on the state, which
        // rustc `-O` compiled to two separate per-axis switch
        // tables (a table base and indexed load for the
        // width, then another base and load for the height).
        // It now indexes the one contiguous `SIZE_WH` table
        // by discriminant. Pin that index mapping against
        // literal bits -- not against `size_wh` alone, which
        // a jointly reordered table/discriminant pair would
        // still satisfy -- at runtime (`black_box`, so the
        // lookup itself runs, including `Marker` at the last
        // index) and in const context.
        use std::hint::black_box;

        for (state, index, want) in [
            (
                StandSize::Normal,
                0_usize,
                (0.5_f64, f64::from(1.975_f32)),
            ),
            (
                StandSize::Small,
                1,
                (0.25_f64, f64::from(0.9875_f32)),
            ),
            (StandSize::Marker, 2, (0.0_f64, 0.0_f64)),
        ] {
            assert_eq!(state as usize, index);
            let entry = SIZE_WH.0[black_box(index)];
            assert_eq!(entry.0.to_bits(), want.0.to_bits());
            assert_eq!(entry.1.to_bits(), want.1.to_bits());
            assert_eq!(black_box(state).size_wh(), want);
        }
        // The three entries are three distinct boxes, in
        // discriminant order, not size rank.
        assert_ne!(SIZE_WH.0[0], SIZE_WH.0[1]);
        assert_ne!(SIZE_WH.0[1], SIZE_WH.0[2]);
        assert!(SIZE_WH.0[0].0 > SIZE_WH.0[1].0);
        assert!(SIZE_WH.0[1].0 > SIZE_WH.0[2].0);
        const BY_INDEX: [(f64, f64); 3] = [
            SIZE_WH.0[StandSize::Normal as usize],
            SIZE_WH.0[StandSize::Small as usize],
            SIZE_WH.0[StandSize::Marker as usize],
        ];
        assert_eq!(BY_INDEX[0], (0.5, f64::from(1.975_f32)));
        assert_eq!(BY_INDEX[1], (0.25, f64::from(0.9875_f32)));
        assert_eq!(BY_INDEX[2], (0.0, 0.0));
    }

    #[test]
    fn size_lookup_table_pairs_are_16_byte_aligned() {
        // Regression: `SIZE_WH` was a plain
        // `[(f64, f64); 3]`, whose alignment is 8 bytes, so
        // the linker could place the 48-byte table where a
        // 16-byte pair straddles a 64-byte cache line --
        // width in one line, height in the next -- and one
        // lookup touched two lines. The `AlignedSizeWh`
        // wrapper raises alignment to 16 (every pair starts
        // at a multiple of 16 and is 16 bytes, so none can
        // straddle a cache line) at the same 48-byte size,
        // with the lookup instruction sequence unchanged
        // (standalone `rustc -O` harness: table `.p2align`
        // 3 -> 4). Pin the layout, and that wrapping the
        // table changed no value at runtime or in const.
        use std::hint::black_box;

        assert_eq!(core::mem::align_of::<AlignedSizeWh>(), 16);
        assert_eq!(core::mem::size_of::<AlignedSizeWh>(), 48);
        // The plain array really was only 8-byte aligned;
        // without the wrapper this test's premise is gone.
        assert_eq!(core::mem::align_of::<[(f64, f64); 3]>(), 8);
        for (state, want) in [
            (StandSize::Normal, (0.5_f64, f64::from(1.975_f32))),
            (StandSize::Small, (0.25_f64, f64::from(0.9875_f32))),
            (StandSize::Marker, (0.0_f64, 0.0_f64)),
        ] {
            let entry = SIZE_WH.0[black_box(state as usize)];
            assert_eq!(entry.0.to_bits(), want.0.to_bits());
            assert_eq!(entry.1.to_bits(), want.1.to_bits());
            assert_eq!(black_box(state).size_wh(), want);
        }
        // Still const-evaluable through the wrapper, so the
        // `const fn` accessors keep folding literal calls.
        const NORMAL: (f64, f64) = SIZE_WH.0[0];
        assert_eq!(NORMAL, (0.5, f64::from(1.975_f32)));
    }

    #[test]
    fn discriminant_decode_is_checked_and_round_trips() {
        // Regression: the discriminants were pinned as the
        // hash input, `Ord` order, and `SIZE_WH` index, but
        // there was no checked way back from a byte to a
        // state, leaving `transmute` (UB above 2), a
        // panicking table index, or a hand-match outside
        // this owner as the only decoders. Every valid byte
        // must round-trip to its own state and literal box,
        // and every invalid byte must fail closed.
        use std::hint::black_box;

        for (state, byte, want) in [
            (
                StandSize::Normal,
                0_u8,
                (0.5_f64, f64::from(1.975_f32)),
            ),
            (
                StandSize::Small,
                1,
                (0.25_f64, f64::from(0.9875_f32)),
            ),
            (StandSize::Marker, 2, (0.0_f64, 0.0_f64)),
        ] {
            assert_eq!(state as u8, byte);
            assert_eq!(
                StandSize::from_discriminant(byte),
                Some(state)
            );
            // Runtime decode too, not only const-folded, and
            // the decoded state carries its own box (a
            // swapped decode arm would hand `Small` the
            // marker zero box here).
            let decoded =
                StandSize::from_discriminant(black_box(byte))
                    .expect("valid discriminant");
            assert_eq!(decoded, state);
            assert_eq!(decoded.size_wh(), want);
        }
        // Every invalid byte, not just the boundaries the
        // const block pins: none may decode, and in
        // particular none may fall back to `Normal`.
        for byte in 3..=u8::MAX {
            assert_eq!(
                StandSize::from_discriminant(black_box(byte)),
                None
            );
        }
        // Const-evaluable, and the `Option` stays one byte
        // so the checked decode costs no extra storage over
        // the raw state.
        const DECODED: Option<StandSize> =
            StandSize::from_discriminant(1);
        assert_eq!(DECODED, Some(StandSize::Small));
        const INVALID: Option<StandSize> =
            StandSize::from_discriminant(3);
        assert_eq!(INVALID, None);
        assert_eq!(
            core::mem::size_of::<Option<StandSize>>(),
            1
        );
    }

    #[test]
    fn flags_round_trip_through_canonical_inverse() {
        // Regression: `from_flags` had no inverse, so
        // writing a state back out as flags meant
        // hand-matching the pairs outside this owner,
        // where transposing `Small`'s `(false, true)`
        // re-decodes as the marker zero box. Every state
        // must round-trip to itself and its literal box,
        // at runtime (`black_box`, not only const-folded).
        use std::hint::black_box;

        for (state, want, want_size) in [
            (
                StandSize::Normal,
                (false, false),
                (0.5_f64, f64::from(1.975_f32)),
            ),
            (
                StandSize::Small,
                (false, true),
                (0.25_f64, f64::from(0.9875_f32)),
            ),
            (
                StandSize::Marker,
                (true, false),
                (0.0_f64, 0.0_f64),
            ),
        ] {
            let flags = black_box(state).to_flags();
            assert_eq!(flags, want);
            let back =
                StandSize::from_flags(flags.0, flags.1);
            assert_eq!(back, state);
            assert_eq!(back.size_wh(), want_size);
        }
        // Marker canonicalizes: both resolving pairs come
        // back as the one `(true, false)`, small dropped,
        // and that pair still decodes to the zero box.
        for small in [false, true] {
            assert_eq!(
                StandSize::from_flags(true, small)
                    .to_flags(),
                (true, false)
            );
        }
        // Small is never its transpose (the marker pair).
        assert_ne!(
            StandSize::Small.to_flags(),
            StandSize::Marker.to_flags()
        );
        // Const-evaluable, like `from_flags`.
        const SMALL: (bool, bool) =
            StandSize::Small.to_flags();
        assert_eq!(SMALL, (false, true));
    }

    #[test]
    fn per_axis_tables_are_derived_views_of_pair_table() {
        // Regression: `width`/`height` indexed the 16-byte
        // stride pair table `SIZE_WH` for a single axis,
        // which x86-64 addressing cannot encode, so each
        // accessor paid a separate `shll $4` before its
        // load (standalone `rustc -O` harness). They now
        // index the 8-byte stride `WIDTHS`/`HEIGHTS`
        // views, whose scaled-index addressing needs no
        // shift. Pin those views to the pair table and to
        // literal bits at runtime (`black_box`, so the
        // lookup itself runs), so deriving them can never
        // transpose an axis or reorder a state.
        use std::hint::black_box;

        for (state, index, want_w, want_h) in [
            (
                StandSize::Normal,
                0_usize,
                0.5_f64,
                f64::from(1.975_f32),
            ),
            (
                StandSize::Small,
                1,
                0.25_f64,
                f64::from(0.9875_f32),
            ),
            (StandSize::Marker, 2, 0.0_f64, 0.0_f64),
        ] {
            assert_eq!(state as usize, index);
            let width = WIDTHS[black_box(index)];
            let height = HEIGHTS[black_box(index)];
            assert_eq!(width.to_bits(), want_w.to_bits());
            assert_eq!(height.to_bits(), want_h.to_bits());
            // Same bits as the pair table entry and as the
            // accessors that now read these views.
            assert_eq!(
                width.to_bits(),
                SIZE_WH.0[index].0.to_bits()
            );
            assert_eq!(
                height.to_bits(),
                SIZE_WH.0[index].1.to_bits()
            );
            assert_eq!(
                black_box(state).width().to_bits(),
                want_w.to_bits()
            );
            assert_eq!(
                black_box(state).height().to_bits(),
                want_h.to_bits()
            );
        }
        // The views really are the 8-byte stride form the
        // addressing mode encodes: three `f64`s, 8-byte
        // aligned (an entry can never straddle a cache
        // line), not another 16-byte stride pair table.
        assert_eq!(core::mem::size_of::<[f64; 3]>(), 24);
        assert_eq!(core::mem::align_of::<[f64; 3]>(), 8);
        // Distinct, shrinking entries in discriminant
        // order, and still const-evaluable through the
        // views, so literal calls keep folding.
        assert!(WIDTHS[0] > WIDTHS[1] && WIDTHS[1] > WIDTHS[2]);
        assert!(
            HEIGHTS[0] > HEIGHTS[1] && HEIGHTS[1] > HEIGHTS[2]
        );
        const W: [f64; 3] = WIDTHS;
        const H: [f64; 3] = HEIGHTS;
        assert_eq!(W, [0.5, 0.25, 0.0]);
        assert_eq!(
            H,
            [
                f64::from(1.975_f32),
                f64::from(0.9875_f32),
                0.0
            ]
        );
    }

    #[test]
    fn discriminant_encode_is_named_and_round_trips() {
        // Regression: decoding a stored byte had a named,
        // checked owner (`from_discriminant`) but encoding
        // a state back to that byte did not, so a save/wire
        // writer hand-cast outside this owner -- where
        // `as usize` silently widens the field to eight
        // bytes the one-byte decoder never agreed to read.
        // Every state must encode to its literal pinned
        // byte (declaration order, not size rank: the
        // boxes shrink as the byte grows) and round-trip
        // through the checked decoder to itself and its
        // literal box, at runtime (`black_box`, not only
        // const-folded).
        use std::hint::black_box;

        for (state, byte, want) in [
            (
                StandSize::Normal,
                0_u8,
                (0.5_f64, f64::from(1.975_f32)),
            ),
            (
                StandSize::Small,
                1,
                (0.25_f64, f64::from(0.9875_f32)),
            ),
            (StandSize::Marker, 2, (0.0_f64, 0.0_f64)),
        ] {
            assert_eq!(black_box(state).to_discriminant(), byte);
            // Same byte as the raw cast it replaces, so
            // migrating a writer to the named form cannot
            // change a persisted record.
            assert_eq!(state.to_discriminant(), state as u8);
            let back = StandSize::from_discriminant(
                black_box(state).to_discriminant(),
            )
            .expect("encoded discriminant decodes");
            assert_eq!(back, state);
            assert_eq!(back.size_wh(), want);
        }
        // The encode is injective over the whole byte
        // range: exactly the three valid bytes decode, and
        // each re-encodes to itself; no invalid byte is
        // produced or accepted.
        for byte in 0..=u8::MAX {
            match StandSize::from_discriminant(black_box(byte)) {
                Some(state) => {
                    assert!(byte < 3);
                    assert_eq!(state.to_discriminant(), byte);
                }
                None => assert!(byte >= 3),
            }
        }
        // Declaration order, not size rank.
        assert!(
            StandSize::Normal.to_discriminant()
                < StandSize::Small.to_discriminant()
        );
        assert!(
            StandSize::Small.to_discriminant()
                < StandSize::Marker.to_discriminant()
        );
        assert!(
            StandSize::Normal.width()
                > StandSize::Marker.width()
        );
        // Const-evaluable, like the decoder.
        const BYTES: [u8; 3] = [
            StandSize::Normal.to_discriminant(),
            StandSize::Small.to_discriminant(),
            StandSize::Marker.to_discriminant(),
        ];
        assert_eq!(BYTES, [0, 1, 2]);
    }

    #[test]
    fn has_box_is_the_named_zero_box_predicate() {
        // Regression: "marker means no box" had no named
        // owner, so a pass skipping a boxless stand had to
        // re-derive it as a float comparison against a
        // zero axis or as bare knowledge of which state is
        // boxless. `has_box` must agree with both of those
        // derivations and with the literal sizes, for every
        // state and every flag pair, at runtime
        // (`black_box`, not only const-folded).
        use std::hint::black_box;

        for (state, want, want_size) in [
            (
                StandSize::Normal,
                true,
                (0.5_f64, f64::from(1.975_f32)),
            ),
            (
                StandSize::Small,
                true,
                (0.25_f64, f64::from(0.9875_f32)),
            ),
            (StandSize::Marker, false, (0.0_f64, 0.0_f64)),
        ] {
            assert_eq!(black_box(state).has_box(), want);
            // Same answer as the derivations it replaces:
            // not the marker state, and both axes positive
            // exactly when there is a box (a sized state
            // with a zero axis, or a boxless state with a
            // positive one, would split these apart).
            assert_eq!(want, state != StandSize::Marker);
            assert_eq!(
                want,
                state.width() > 0.0 && state.height() > 0.0
            );
            assert_eq!(state.size_wh(), want_size);
        }
        // For flag holders it is exactly `!marker`: marker
        // wins over small, so `(true, true)` is boxless
        // and small alone keeps its half box.
        for (marker, small) in [
            (false, false),
            (false, true),
            (true, false),
            (true, true),
        ] {
            assert_eq!(
                StandSize::from_flags(
                    black_box(marker),
                    black_box(small)
                )
                .has_box(),
                !marker
            );
        }
        // The production state has a box, and the
        // predicate stays const-evaluable like the other
        // accessors.
        assert!(StandSize::default().has_box());
        const HAS_BOX: [bool; 3] = [
            StandSize::Normal.has_box(),
            StandSize::Small.has_box(),
            StandSize::Marker.has_box(),
        ];
        assert_eq!(HAS_BOX, [true, true, false]);
    }
}
