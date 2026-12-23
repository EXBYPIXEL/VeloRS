//! Vanilla fence/wall/bars connection rules, shared by both classifiers.
//!
//! Visibility audit (grep over `src/` + `crates/` + `tests/`, excluding this file):
//! every `pub` surface here has a production caller in another crate, so
//! none can be demoted to `pub(crate)`/private without breaking the build
//! (`horizon-world` is a separate crate from `horizon-core`):
//! - [`ConnectionKind`] (all variants) + [`ConnectionKind::vanilla_connects`]
//!   + [`ConnectionFacts`] with its `fence`/`wall`/`bars` constructors:
//!   `crates/horizon-world/src/level/shapes.rs` — `fence_connects_to`,
//!   `bars_attach_to`, `wall_connects_to` (Horizon neighbours) and
//!   `bedrock_fence_connects_to`, `bedrock_wall_connects_to`,
//!   `bedrock_bars_attach_to` (stored Bedrock names, reached from
//!   `src/player.rs` collision predicates); `ConnectionKind` also appears
//!   in `crates/horizon-world/src/level/mod.rs` hook signatures.
//!   Exposure is only `pub mod connection_kind` in horizon-core's
//!   `lib.rs`; grep found no `pub use` re-export of either type in
//!   `crates/`, `src/`, or `tests/`, and no inline copy of any of
//!   the three rules outside this file (`src/player.rs` predicates
//!   delegate to the `bedrock_*` classifiers above).
//! - [`ConnectionFacts`] packed field is private; construction is only
//!   through the per-kind constructors above, and each constructor tags
//!   the facts with its kind so a mismatched `vanilla_connects` call
//!   panics (in release too) instead of silently reading zeroed facts.
//! Output effect: the answer is written into fence/bars side state and
//! wall shape by `level/shapes.rs` (neighbour update) and
//! `level/place.rs` (placement), and into collision arm boxes by
//! `src/player.rs::connected_collision_boxes` via the predicates above.
//! No vendored-only or test-only `pub` surface remains in this module.
//! This header records that audit; it is not a liveness/PASS claim.

/// Which vanilla rule a connection query comes from: the block asking is a fence,
/// a wall, or iron bars or a pane, and vanilla's own answer is that rule's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConnectionKind {
    /// `FenceBlock.connectsTo`: an arm of a fence.
    Fence,
    /// `WallBlock.connectsTo`: a side of a wall, low or tall from the block above.
    Wall,
    /// `IronBarsBlock.attachsTo`: an arm of iron bars or a glass pane, which are
    /// the same block class.
    Bars,
}

/// The neighbour facts vanilla's three connection rules read, classified by
/// the caller from its own block representation (Horizon block states and
/// tags, or Bedrock block names and properties): the rule itself is the same
/// on both sides, only the classification differs. Facts are bound to the
/// kind whose constructor built them: that constructor requires exactly
/// the facts its rule reads and zeroes the rest, so facts built for one
/// kind must not be handed to another kind's rule (vanilla keeps the
/// three rules on three block classes, where that mix-up cannot arise).
/// Value semantics match [`ConnectionKind`]'s: the facts are
/// `Copy`/`Debug`/`Eq`/`Hash` too — a caller can log or reuse the exact
/// facts it classified instead of the value being move-only and
/// unprintable at the one place a wrong connection is diagnosed.
///
/// Representation: the kind tag and the six facts are packed into one
/// byte (kind in the top two bits, one bit per fact below), not a
/// seven-byte struct of a tag plus six `bool`s. The fields were
/// already private and construction already went through the per-kind
/// constructors, so the packing is invisible outside this module
/// (the manual `Debug` below prints exactly the old derived shape),
/// while every neighbour/collision query now copies, compares, and
/// hashes one byte instead of seven, and `vanilla_connects` answers
/// with mask tests on that byte instead of field-by-field reads.
/// The six facts, in bit order: the neighbour's face toward the
/// connecting block is sturdy (`BlockState.isFaceSturdy` on that
/// side); the neighbour is one of vanilla's connection exceptions
/// (leaves, the shulker box, the barrier, carved pumpkin, jack
/// o'lantern, melon, pumpkin), whose face never connects whatever
/// its sturdiness; the neighbour is a fence of the same wooden-ness
/// as the connecting fence (read only by [`ConnectionKind::Fence`]);
/// the neighbour is a fence gate whose facing axis runs across the
/// connection (fence and wall, never bars); the neighbour is a wall
/// (wall and bars, never fence: a fence meets a wall only through a
/// sturdy face); the neighbour is iron bars or a glass pane, one
/// block class so a pane joins iron bars (wall and bars, never
/// fence).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[must_use = "connection facts must be handed to vanilla_connects"]
pub struct ConnectionFacts {
    bits: u8,
}

impl core::fmt::Debug for ConnectionFacts {
    /// The old derived shape, field by field, so a logged facts
    /// value reads the same as before the packing.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ConnectionFacts")
            .field("kind", &self.kind())
            .field("face_solid", &self.face_solid())
            .field(
                "exception_for_connection",
                &self.exception_for_connection(),
            )
            .field("same_fence", &self.same_fence())
            .field("aligned_fence_gate", &self.aligned_fence_gate())
            .field("neighbour_is_wall", &self.neighbour_is_wall())
            .field(
                "neighbour_is_bars_or_pane",
                &self.neighbour_is_bars_or_pane(),
            )
            .finish()
    }
}

impl ConnectionFacts {
    const FACE_SOLID: u8 = 1 << 0;
    const EXCEPTION_FOR_CONNECTION: u8 = 1 << 1;
    const SAME_FENCE: u8 = 1 << 2;
    const ALIGNED_FENCE_GATE: u8 = 1 << 3;
    const NEIGHBOUR_IS_WALL: u8 = 1 << 4;
    const NEIGHBOUR_IS_BARS_OR_PANE: u8 = 1 << 5;
    /// The sturdy-face term as one mask: it connects exactly when
    /// the face bit is set and the exception bit is clear.
    const STURDY_MASK: u8 = Self::FACE_SOLID | Self::EXCEPTION_FOR_CONNECTION;
    /// Kind codes live in the top two bits; code 3 is never
    /// constructed (only the three constructors build facts, via
    /// `new`). The decoder still panics on it instead of decoding
    /// it as `Bars`: a corrupted or future-constructor value must
    /// fail closed like a mismatched pairing does, not silently
    /// answer (or log) as a kind its facts were never built for.
    const KIND_SHIFT: u32 = 6;

    const fn kind(self) -> ConnectionKind {
        match self.bits >> Self::KIND_SHIFT {
            0 => ConnectionKind::Fence,
            1 => ConnectionKind::Wall,
            2 => ConnectionKind::Bars,
            _ => panic!("connection facts carry an invalid kind code"),
        }
    }

    const fn face_solid(self) -> bool {
        self.bits & Self::FACE_SOLID != 0
    }

    const fn exception_for_connection(self) -> bool {
        self.bits & Self::EXCEPTION_FOR_CONNECTION != 0
    }

    const fn same_fence(self) -> bool {
        self.bits & Self::SAME_FENCE != 0
    }

    const fn aligned_fence_gate(self) -> bool {
        self.bits & Self::ALIGNED_FENCE_GATE != 0
    }

    const fn neighbour_is_wall(self) -> bool {
        self.bits & Self::NEIGHBOUR_IS_WALL != 0
    }

    const fn neighbour_is_bars_or_pane(self) -> bool {
        self.bits & Self::NEIGHBOUR_IS_BARS_OR_PANE != 0
    }

    /// The facts [`ConnectionKind::Fence`]'s rule reads, all of them
    /// required: the fields are private, so each kind's caller goes
    /// through its own constructor (a forgotten fact cannot silently
    /// default to `false`) and the facts that kind never reads stay
    /// zeroed here, in the one owner.
    ///
    /// `#[inline(always)]`: `const` alone does not make a function
    /// inlinable across crates, and every production caller is in
    /// horizon-world pairing a literal kind with its matching
    /// constructor. Without inlining both this and
    /// `vanilla_connects`, that call stays an out-of-line call whose
    /// mismatch guard and kind dispatch cannot fold away (fat LTO in
    /// release masks it; dev/test builds pay it on every
    /// neighbour/collision query). Plain `#[inline]` is only a hint
    /// the optimiser may ignore at opt-level 0, so it did not
    /// guarantee that fold in exactly the builds that pay it;
    /// `(always)` does, and the bodies are a struct literal and a
    /// few `||`s with the panic kept out of line, so no call site
    /// grows by more than the rule itself. Inlined, the literal
    /// pair reduces the whole rule to the few `||`s it actually is.
    #[inline(always)]
    pub const fn fence(
        face_solid: bool,
        exception_for_connection: bool,
        same_fence: bool,
        aligned_fence_gate: bool,
    ) -> Self {
        Self::new(
            ConnectionKind::Fence,
            face_solid,
            exception_for_connection,
            same_fence,
            aligned_fence_gate,
            false,
            false,
        )
    }

    /// The facts [`ConnectionKind::Wall`]'s rule reads; see
    /// [`ConnectionFacts::fence`] for why this is a constructor.
    #[inline(always)]
    pub const fn wall(
        face_solid: bool,
        exception_for_connection: bool,
        aligned_fence_gate: bool,
        neighbour_is_wall: bool,
        neighbour_is_bars_or_pane: bool,
    ) -> Self {
        Self::new(
            ConnectionKind::Wall,
            face_solid,
            exception_for_connection,
            false,
            aligned_fence_gate,
            neighbour_is_wall,
            neighbour_is_bars_or_pane,
        )
    }

    /// The facts [`ConnectionKind::Bars`]'s rule reads; see
    /// [`ConnectionFacts::fence`] for why this is a constructor.
    #[inline(always)]
    pub const fn bars(
        face_solid: bool,
        exception_for_connection: bool,
        neighbour_is_wall: bool,
        neighbour_is_bars_or_pane: bool,
    ) -> Self {
        Self::new(
            ConnectionKind::Bars,
            face_solid,
            exception_for_connection,
            false,
            false,
            neighbour_is_wall,
            neighbour_is_bars_or_pane,
        )
    }

    /// The one struct-literal owner behind the three per-kind
    /// constructors: they alone decide which facts are required and
    /// which are zeroed, this only packs them (no second copy of
    /// the field list to drift when a fact is added).
    /// `#[inline(always)]` for
    /// the same cross-crate reason as the constructors delegating to
    /// it: they are inlined into horizon-world, so without it the
    /// chain they document as folding away still ends in an
    /// out-of-line call to this assembler on every query in
    /// dev/test builds (fat LTO in release masks it).
    #[inline(always)]
    const fn new(
        kind: ConnectionKind,
        face_solid: bool,
        exception_for_connection: bool,
        same_fence: bool,
        aligned_fence_gate: bool,
        neighbour_is_wall: bool,
        neighbour_is_bars_or_pane: bool,
    ) -> Self {
        let kind_code = match kind {
            ConnectionKind::Fence => 0,
            ConnectionKind::Wall => 1,
            ConnectionKind::Bars => 2,
        };
        Self {
            bits: (kind_code << Self::KIND_SHIFT)
                | face_solid as u8
                | (exception_for_connection as u8) << 1
                | (same_fence as u8) << 2
                | (aligned_fence_gate as u8) << 3
                | (neighbour_is_wall as u8) << 4
                | (neighbour_is_bars_or_pane as u8) << 5,
        }

    }
}

impl ConnectionKind {
    /// Vanilla's own answer for this kind from the neighbour `facts`, before
    /// any connection hook adjusts it: `FenceBlock.connectsTo`,
    /// `WallBlock.connectsTo`, or `IronBarsBlock.attachsTo`. Every kind
    /// connects to a non-exception neighbour with a sturdy face; the kinds
    /// differ only in which neighbour classes they also join outright.
    ///
    /// The single production owner of the three rules: horizon-world's
    /// `level/shapes.rs` (`fence_connects_to` / `bars_attach_to` /
    /// `wall_connects_to`) classifies its Horizon neighbour into
    /// [`ConnectionFacts`] and takes `vanilla` from here before the
    /// connection hooks, and the Bedrock side reaches the same owner
    /// through horizon-world's stored-name classifiers
    /// (`bedrock_fence_connects_to` / `bedrock_wall_connects_to` /
    /// `bedrock_bars_attach_to` in `level/shapes.rs`), which
    /// `src/player.rs` (`fence_connects_to_with_props` /
    /// `wall_connects_to_with_props` / `bars_pane_attaches_to`) calls
    /// for its collision boxes. No inline copy of any rule remains
    /// beside this one.
    ///
    /// `facts` must come from this kind's constructor: the other
    /// constructors zero facts this rule reads, so a mismatch would
    /// silently answer from defaults. That is a caller bug, so it
    /// panics in every profile rather than writing a wrong connection
    /// state into a Bedrock block/collision box (every production
    /// caller pairs them correctly: the six `shapes.rs` sites). The
    /// panic names both kinds: the workspace release profile aborts
    /// on panic, so that message is the whole diagnosis a server log
    /// gets, and a generic one cannot say which pairing broke.
    /// `track_caller` (here and on the mismatch helper) makes the
    /// panic location name the call site instead of the `panic!`
    /// line in that helper: the message alone
    /// cannot distinguish the two same-kind sites (the Horizon
    /// classifier and the stored-Bedrock-name classifier in
    /// `shapes.rs` produce the identical message), so without it
    /// the log blames this rule owner and hides which classifier
    /// mispaired its facts.
    #[must_use = "the connection answer must drive the block's side state"]
    #[track_caller]
    #[inline(always)]
    pub const fn vanilla_connects(self, facts: ConnectionFacts) -> bool {
        // One tuple match is both the mismatch guard and the
        // formula dispatch: a mismatched pairing falls to the
        // panic arm without evaluating any formula term, and a
        // matched pairing pays a single kind test instead of a
        // separate kind-equality check followed by a second match
        // on `self` (the literal production pairings fold either
        // shape away; a dynamic kind in dev/test builds, where
        // inlining does not merge the two tests, paid both).
        // Selecting the panic message lives in the cold,
        // never-inlined `mismatched_facts_panic` below: the six
        // literal messages (a formatted panic is not
        // const-evaluable, and a generic one cannot say which of
        // the six call-site pairings broke) then exist once instead
        // of being copied into every inlined call site whose facts
        // kind is not statically known (pinned for a dynamic kind
        // by `dynamic_kind_answers_match_literal_kind_for_all_facts`).
        // Each arm tests its class-join mask before the sturdy-face
        // mask (pure facts, so vanilla's answer is unchanged): the
        // common run neighbours — same fence, wall/gate, bars or
        // pane — connect on one mask test, and only a neighbour
        // with no class join pays the second. That second test is
        // mask equality, `face && !exception` in one compare: a
        // non-sturdy neighbour (air, the common case around a
        // fence/wall/bars run) and a sturdy exception neighbour
        // both fail it, exactly as vanilla's precedence requires
        // (the exception vetoes only the sturdy-face term, never a
        // class join; pinned by
        // `exception_vetoes_only_the_sturdy_face` and
        // `exception_does_not_veto_the_remaining_class_joins`).
        match (self, facts.kind()) {
            (Self::Fence, Self::Fence) => {
                facts.bits
                    & (ConnectionFacts::SAME_FENCE
                        | ConnectionFacts::ALIGNED_FENCE_GATE)
                    != 0
                    || facts.bits & ConnectionFacts::STURDY_MASK
                        == ConnectionFacts::FACE_SOLID
            }
            (Self::Wall, Self::Wall) => {
                facts.bits
                    & (ConnectionFacts::NEIGHBOUR_IS_WALL
                        | ConnectionFacts::NEIGHBOUR_IS_BARS_OR_PANE
                        | ConnectionFacts::ALIGNED_FENCE_GATE)
                    != 0
                    || facts.bits & ConnectionFacts::STURDY_MASK
                        == ConnectionFacts::FACE_SOLID
            }
            (Self::Bars, Self::Bars) => {
                facts.bits
                    & (ConnectionFacts::NEIGHBOUR_IS_BARS_OR_PANE
                        | ConnectionFacts::NEIGHBOUR_IS_WALL)
                    != 0
                    || facts.bits & ConnectionFacts::STURDY_MASK
                        == ConnectionFacts::FACE_SOLID
            }
            (rule, facts_kind) => {
                Self::mismatched_facts_panic(rule, facts_kind)
            }
        }
    }

    /// The mismatch panic, out of line: one literal message per
    /// ordered mismatch, naming both kinds (a formatted panic
    /// would drop `vanilla_connects`' `const`, pinned by
    /// `constructors_and_rule_are_const_evaluable`).
    /// `track_caller` here as well as on `vanilla_connects` keeps
    /// the panic location at the original call site instead of
    /// this fn (pinned by
    /// `mismatched_facts_panic_location_is_the_call_site`).
    #[cold]
    #[inline(never)]
    #[track_caller]
    const fn mismatched_facts_panic(rule: Self, facts_kind: Self) -> ! {
        match (rule, facts_kind) {
            (Self::Fence, Self::Wall) => panic!(
                "connection facts built for a different kind: Fence rule, Wall facts"
            ),
            (Self::Fence, Self::Bars) => panic!(
                "connection facts built for a different kind: Fence rule, Bars facts"
            ),
            (Self::Wall, Self::Fence) => panic!(
                "connection facts built for a different kind: Wall rule, Fence facts"
            ),
            (Self::Wall, Self::Bars) => panic!(
                "connection facts built for a different kind: Wall rule, Bars facts"
            ),
            (Self::Bars, Self::Fence) => panic!(
                "connection facts built for a different kind: Bars rule, Fence facts"
            ),
            (Self::Bars, Self::Wall) => panic!(
                "connection facts built for a different kind: Bars rule, Wall facts"
            ),
            (Self::Fence, Self::Fence)
            | (Self::Wall, Self::Wall)
            | (Self::Bars, Self::Bars) => {
                panic!("matched kinds never reach the mismatch panic")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ConnectionFacts, ConnectionKind};

    fn facts(bits: u8, kind: ConnectionKind) -> ConnectionFacts {
        ConnectionFacts::new(
            kind,
            bits & 1 != 0,
            bits & 2 != 0,
            bits & 4 != 0,
            bits & 8 != 0,
            bits & 16 != 0,
            bits & 32 != 0,
        )
    }

    /// Every fact combination against each vanilla rule written out as
    /// vanilla writes it, so the shared owner cannot drift from
    /// `FenceBlock.connectsTo` / `WallBlock.connectsTo` /
    /// `IronBarsBlock.attachsTo`. Both production callers
    /// (horizon-world's shapes and the Bedrock player's predicates)
    /// classify neighbours into facts and take the answer from here;
    /// no inline copy of any rule remains beside this one.
    #[test]
    fn vanilla_connects_matches_each_vanilla_rule_for_all_facts() {
        for bits in 0..64u8 {
            let f = facts(bits, ConnectionKind::Fence);
            let sturdy = !f.exception_for_connection() && f.face_solid();
            assert_eq!(
                ConnectionKind::Fence.vanilla_connects(facts(bits, ConnectionKind::Fence)),
                sturdy || f.same_fence() || f.aligned_fence_gate(),
                "fence bits {bits:#08b}"
            );
            assert_eq!(
                ConnectionKind::Wall.vanilla_connects(facts(bits, ConnectionKind::Wall)),
                f.neighbour_is_wall()
                    || sturdy
                    || f.neighbour_is_bars_or_pane()
                    || f.aligned_fence_gate(),
                "wall bits {bits:#08b}"
            );
            assert_eq!(
                ConnectionKind::Bars.vanilla_connects(facts(bits, ConnectionKind::Bars)),
                sturdy || f.neighbour_is_bars_or_pane() || f.neighbour_is_wall(),
                "bars bits {bits:#08b}"
            );
        }
    }

    /// Regression for the guard-then-dispatch shape of
    /// `vanilla_connects`: a kind read from a value (not a literal
    /// at the call site, so the mismatch guard cannot fold away)
    /// answers exactly as the literal-kind call for every fact
    /// combination, instead of panicking on its own matched facts
    /// or dispatching to another kind's formula.
    #[test]
    fn dynamic_kind_answers_match_literal_kind_for_all_facts() {
        for kind in [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ] {
            for bits in 0..64u8 {
                let dynamic = kind.vanilla_connects(facts(bits, kind));
                let literal = match kind {
                    ConnectionKind::Fence => ConnectionKind::Fence
                        .vanilla_connects(facts(bits, ConnectionKind::Fence)),
                    ConnectionKind::Wall => ConnectionKind::Wall
                        .vanilla_connects(facts(bits, ConnectionKind::Wall)),
                    ConnectionKind::Bars => ConnectionKind::Bars
                        .vanilla_connects(facts(bits, ConnectionKind::Bars)),
                };
                assert_eq!(dynamic, literal, "{kind:?} bits {bits:#08b}");
            }
        }
    }

    /// The exception negates only the sturdy-face term, never a class join:
    /// vanilla's `!isExceptionForConnection(state) && isSideSolid || ...`
    /// precedence. A caller classifying an exception neighbour must not
    /// expect the exception to veto same-fence/wall/bars/gate joins.
    #[test]
    fn exception_vetoes_only_the_sturdy_face() {
        fn exception(kind: ConnectionKind) -> ConnectionFacts {
            ConnectionFacts::new(kind, true, true, false, false, false, false)
        }
        for kind in [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ] {
            assert!(!kind.vanilla_connects(exception(kind)), "{kind:?}");
        }
        assert!(ConnectionKind::Fence
            .vanilla_connects(ConnectionFacts::fence(true, true, true, false)));
        assert!(ConnectionKind::Wall.vanilla_connects(ConnectionFacts::wall(
            true, true, false, true, false
        )));
        assert!(ConnectionKind::Bars
            .vanilla_connects(ConnectionFacts::bars(true, true, false, true)));
    }

    /// The class joins the exception test above does not cover
    /// (fence gate, wall gate/bars, bars wall) also survive an
    /// exception neighbour with a sturdy face: reordering a rule's
    /// terms for short-circuiting must not let the exception veto
    /// leak from the sturdy-face term onto a join.
    #[test]
    fn exception_does_not_veto_the_remaining_class_joins() {
        assert!(ConnectionKind::Fence
            .vanilla_connects(ConnectionFacts::fence(true, true, false, true)));
        assert!(ConnectionKind::Wall
            .vanilla_connects(ConnectionFacts::wall(true, true, true, false, false)));
        assert!(ConnectionKind::Wall
            .vanilla_connects(ConnectionFacts::wall(true, true, false, false, true)));
        assert!(ConnectionKind::Bars
            .vanilla_connects(ConnectionFacts::bars(true, true, true, false)));
    }

    /// Regression: the wall arm's bars/pane join sits with the other
    /// class joins, before the sturdy-face term (it used to trail
    /// that term, so a bars/pane neighbour paid the exception/face
    /// reads first, against the ordering `vanilla_connects`
    /// documents). The join alone connects for every face/exception
    /// combination: moving it ahead of the sturdy-face term must not
    /// let the exception veto it, with or without a sturdy face.
    #[test]
    fn wall_bars_join_connects_for_every_face_and_exception() {
        for face_solid in [false, true] {
            for exception in [false, true] {
                assert!(
                    ConnectionKind::Wall.vanilla_connects(ConnectionFacts::wall(
                        face_solid, exception, false, false, true
                    )),
                    "face_solid={face_solid} exception={exception}"
                );
            }
        }
    }

    /// Regression for the term ordering in `vanilla_connects`
    /// (class joins first, wall bars/pane before aligned gate, and
    /// face before exception inside the sturdy term): reordering
    /// pure facts must not change vanilla's answer. Each wall join
    /// alone connects, and the sturdy term alone connects exactly
    /// when the face is sturdy and the neighbour is no exception,
    /// for every kind -- in particular a sturdy exception neighbour
    /// still does not connect, and a non-sturdy neighbour never
    /// connects through that term whatever its exception status.
    #[test]
    fn join_and_sturdy_term_ordering_keeps_vanilla_answers() {
        assert!(ConnectionKind::Wall
            .vanilla_connects(ConnectionFacts::wall(false, false, false, false, true)));
        assert!(ConnectionKind::Wall
            .vanilla_connects(ConnectionFacts::wall(false, false, true, false, false)));
        for (face_solid, exception, expected) in [
            (false, false, false),
            (false, true, false),
            (true, false, true),
            (true, true, false),
        ] {
            assert_eq!(
                ConnectionKind::Fence.vanilla_connects(ConnectionFacts::fence(
                    face_solid, exception, false, false
                )),
                expected,
                "fence face={face_solid} exception={exception}"
            );
            assert_eq!(
                ConnectionKind::Wall.vanilla_connects(ConnectionFacts::wall(
                    face_solid, exception, false, false, false
                )),
                expected,
                "wall face={face_solid} exception={exception}"
            );
            assert_eq!(
                ConnectionKind::Bars.vanilla_connects(ConnectionFacts::bars(
                    face_solid, exception, false, false
                )),
                expected,
                "bars face={face_solid} exception={exception}"
            );
        }
    }

    /// Each kind's constructor requires exactly the facts its rule
    /// reads and zeroes the rest; the fields are private, so a
    /// production caller cannot silently default a forgotten fact to
    /// `false` through a struct literal.
    #[test]
    fn constructors_require_read_facts_and_zero_the_rest() {
        let fence = ConnectionFacts::fence(true, false, true, true);
        assert_eq!(fence.kind(), ConnectionKind::Fence);
        assert!(fence.face_solid() && !fence.exception_for_connection());
        assert!(fence.same_fence() && fence.aligned_fence_gate());
        assert!(!fence.neighbour_is_wall() && !fence.neighbour_is_bars_or_pane());
        let wall = ConnectionFacts::wall(false, true, true, true, true);
        assert_eq!(wall.kind(), ConnectionKind::Wall);
        assert!(!wall.face_solid() && wall.exception_for_connection());
        assert!(!wall.same_fence() && wall.aligned_fence_gate());
        assert!(wall.neighbour_is_wall() && wall.neighbour_is_bars_or_pane());
        let bars = ConnectionFacts::bars(true, false, true, true);
        assert_eq!(bars.kind(), ConnectionKind::Bars);
        assert!(bars.face_solid() && !bars.exception_for_connection());
        assert!(!bars.same_fence() && !bars.aligned_fence_gate());
        assert!(bars.neighbour_is_wall() && bars.neighbour_is_bars_or_pane());
    }

    /// Facts a kind's rule does not read never change its answer (the
    /// constructors zero them, and the rule ignores them even when set):
    /// a fence ignores wall/bars neighbours (it meets them only through
    /// a sturdy face) and bars ignore fence/gate neighbours.
    #[test]
    fn unread_facts_do_not_change_the_answer() {
        assert!(!ConnectionKind::Fence
            .vanilla_connects(facts(0b110000, ConnectionKind::Fence)));
        assert!(!ConnectionKind::Bars
            .vanilla_connects(facts(0b001100, ConnectionKind::Bars)));
        assert!(!ConnectionKind::Wall
            .vanilla_connects(facts(0b000100, ConnectionKind::Wall)));
    }

    /// Regression for the merged guard+dispatch in
    /// `vanilla_connects` (one tuple match on `(rule, facts.kind())`
    /// instead of a kind-equality check plus a second match on the
    /// rule): each matched arm must run its own kind's formula
    /// only. A neighbour carrying solely another kind's class join
    /// does not connect through this kind, while its own join
    /// still does — a merged arm wired to the wrong formula (or a
    /// wildcard arm answering before the panic arm) fails here
    /// even though every pairing is matched and nothing panics.
    #[test]
    fn merged_dispatch_runs_only_the_matched_kinds_formula() {
        // Foreign joins only: fence ignores wall/bars neighbours,
        // wall ignores a same-fence neighbour, bars ignore
        // same-fence/gate neighbours.
        assert!(!ConnectionKind::Fence
            .vanilla_connects(facts(0b110000, ConnectionKind::Fence)));
        assert!(!ConnectionKind::Wall
            .vanilla_connects(facts(0b000100, ConnectionKind::Wall)));
        assert!(!ConnectionKind::Bars
            .vanilla_connects(facts(0b001100, ConnectionKind::Bars)));
        // Own joins still connect through the same merged arms.
        assert!(ConnectionKind::Fence
            .vanilla_connects(ConnectionFacts::fence(false, false, true, false)));
        assert!(ConnectionKind::Wall.vanilla_connects(ConnectionFacts::wall(
            false, false, false, true, false
        )));
        assert!(ConnectionKind::Bars
            .vanilla_connects(ConnectionFacts::bars(false, false, false, true)));
    }

    /// Facts are plain values like the kind they are bound to: copying
    /// them (e.g. to log what was classified) neither moves nor changes
    /// them, and the copy answers identically.
    #[test]
    fn facts_are_copyable_values() {
        let fence = ConnectionFacts::fence(true, false, false, false);
        let copied = fence;
        assert_eq!(fence, copied);
        assert_eq!(
            ConnectionKind::Fence.vanilla_connects(fence),
            ConnectionKind::Fence.vanilla_connects(copied)
        );
        assert!(format!("{fence:?}").contains("Fence"));
    }

    /// Mismatched facts panic in every profile, not just debug: each
    /// constructor zeroes facts another rule reads (e.g. the wall
    /// constructor zeroes `same_fence`), so a rule reading another
    /// kind's facts would silently answer from defaults and write a
    /// wrong connection into Bedrock state/collision if this were
    /// only a `debug_assert`. Every ordered mismatch is covered, not
    /// just fence-reads-wall, and every matched pair answers. The
    /// message must name both kinds exactly (see `vanilla_connects`):
    /// in the aborting release profile it is the only diagnosis.
    /// Gated on `panic = "unwind"`: `catch_unwind` cannot catch an
    /// abort, so under a `panic = "abort"` test build this test would
    /// kill the whole harness and mask every other test instead of
    /// failing; matched-pair answers stay covered by
    /// `vanilla_connects_matches_each_vanilla_rule_for_all_facts`.
    #[cfg(panic = "unwind")]
    #[test]
    fn mismatched_facts_panic_instead_of_answering_from_zeroed_facts() {
        fn constructed(kind: ConnectionKind) -> ConnectionFacts {
            match kind {
                ConnectionKind::Fence => {
                    ConnectionFacts::fence(false, false, false, false)
                }
                ConnectionKind::Wall => {
                    ConnectionFacts::wall(false, false, false, false, false)
                }
                ConnectionKind::Bars => {
                    ConnectionFacts::bars(false, false, false, false)
                }
            }
        }
        let kinds = [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ];
        for rule in kinds {
            for facts_kind in kinds {
                let facts = constructed(facts_kind);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || rule.vanilla_connects(facts),
                ));
                if rule == facts_kind {
                    assert_eq!(result.ok(), Some(false), "{rule:?} matched");
                } else {
                    let payload = result.expect_err(&format!(
                        "{rule:?} rule must panic on {facts_kind:?} facts"
                    ));
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .unwrap_or_default();
                    assert_eq!(
                        message,
                        format!(
                            "connection facts built for a different kind: \
                             {rule:?} rule, {facts_kind:?} facts"
                        ),
                        "{rule:?}/{facts_kind:?} panic message"
                    );
                }
            }
        }
    }

    /// Mismatched facts panic even when they would connect under
    /// their own kind's rule: the guard is part of the single
    /// (rule, facts) dispatch in `vanilla_connects`, so no arm may
    /// answer from another kind's facts just because that answer
    /// is `true` (the all-`false` facts above cannot distinguish
    /// "panicked" from a dispatch that read the wrong kind and
    /// happened to answer `false` had the panic been dropped).
    /// Each kind's connecting fact is its distinctive class join,
    /// and the matched pair answers `true` with the same facts.
    #[cfg(panic = "unwind")]
    #[test]
    fn mismatched_connecting_facts_panic_instead_of_connecting() {
        fn connecting(kind: ConnectionKind) -> ConnectionFacts {
            match kind {
                ConnectionKind::Fence => {
                    ConnectionFacts::fence(false, false, true, false)
                }
                ConnectionKind::Wall => {
                    ConnectionFacts::wall(false, false, false, true, false)
                }
                ConnectionKind::Bars => {
                    ConnectionFacts::bars(false, false, false, true)
                }
            }
        }
        let kinds = [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ];
        for rule in kinds {
            for facts_kind in kinds {
                let facts = connecting(facts_kind);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || rule.vanilla_connects(facts),
                ));
                if rule == facts_kind {
                    assert_eq!(result.ok(), Some(true), "{rule:?} matched");
                } else {
                    let payload = result.expect_err(&format!(
                        "{rule:?} rule must panic on connecting \
                         {facts_kind:?} facts, not connect"
                    ));
                    let message = payload
                        .downcast_ref::<&str>()
                        .copied()
                        .unwrap_or_default();
                    assert_eq!(
                        message,
                        format!(
                            "connection facts built for a different kind: \
                             {rule:?} rule, {facts_kind:?} facts"
                        ),
                        "{rule:?}/{facts_kind:?} panic message"
                    );
                }
            }
        }
    }

    /// Regression: kind code 3 (never constructed by the three
    /// constructors) used to decode as `Bars`, so the Bars rule
    /// silently answered from facts never built for it and
    /// `Debug` logged them as Bars. It must fail closed like a
    /// mismatched pairing, for every rule and in `Debug`. The
    /// bars-join bit is set, so decoded as Bars this value would
    /// have connected instead of panicking.
    #[cfg(panic = "unwind")]
    #[test]
    fn invalid_kind_code_panics_instead_of_decoding_as_bars() {
        let invalid = ConnectionFacts {
            bits: (3 << ConnectionFacts::KIND_SHIFT)
                | ConnectionFacts::NEIGHBOUR_IS_BARS_OR_PANE,
        };
        for rule in [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ] {
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| rule.vanilla_connects(invalid)),
            );
            let payload = result.expect_err(&format!(
                "{rule:?} rule must panic on an invalid kind code"
            ));
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .unwrap_or_default();
            assert_eq!(
                message, "connection facts carry an invalid kind code",
                "{rule:?} invalid-code panic message"
            );
        }
        let result = std::panic::catch_unwind(|| format!("{invalid:?}"));
        assert!(result.is_err(), "Debug must not log code 3 as Bars");
    }

    /// The mismatch panic blames the call site, not this file's
    /// `panic!` line (`#[track_caller]` on `vanilla_connects`): the
    /// Horizon and stored-Bedrock-name classifiers in `shapes.rs`
    /// produce the identical message for a same-kind mispairing, so
    /// the location is the only thing in an aborting release log
    /// that says which classifier broke. The hook records only this
    /// test thread's mismatch panic and chains everything else to
    /// the previous hook, so parallel tests keep their own output.
    #[cfg(panic = "unwind")]
    #[test]
    fn mismatched_facts_panic_location_is_the_call_site() {
        use std::sync::{Arc, Mutex};
        let recorded: Arc<Mutex<Option<(String, u32)>>> = Arc::new(Mutex::new(None));
        let sink = Arc::clone(&recorded);
        let this_thread = std::thread::current().name().map(str::to_owned);
        // The previous hook is shared, not moved into ours, so it can
        // be restored afterwards instead of leaving the default hook
        // installed for every later test.
        let previous = Arc::new(Mutex::new(Some(std::panic::take_hook())));
        let previous_in_hook = Arc::clone(&previous);
        std::panic::set_hook(Box::new(move |info| {
            let ours = std::thread::current().name().map(str::to_owned) == this_thread
                && info
                    .payload()
                    .downcast_ref::<&str>()
                    .is_some_and(|m| m.contains("different kind"));
            if ours {
                if let Some(location) = info.location() {
                    *sink.lock().unwrap() =
                        Some((location.file().to_owned(), location.line()));
                }
            } else if let Some(prev) = previous_in_hook.lock().unwrap().as_ref() {
                prev(info);
            }
        }));
        let wall_facts = ConnectionFacts::wall(false, false, false, false, false);
        // Bracket the call instead of pinning its exact line, so a
        // rustfmt reflow cannot break the test while a location
        // inside `vanilla_connects` (far above this test) still can.
        let before_call = line!();
        let result = std::panic::catch_unwind(|| {
            ConnectionKind::Fence.vanilla_connects(wall_facts)
        });
        let after_call = line!();
        drop(std::panic::take_hook());
        if let Some(prev) = previous.lock().unwrap().take() {
            std::panic::set_hook(prev);
        }
        assert!(result.is_err(), "mismatched facts must panic");
        let (file, line) = recorded
            .lock()
            .unwrap()
            .take()
            .expect("the panic hook must record the mismatch panic");
        assert!(
            file.ends_with("connection_kind.rs"),
            "panic file {file:?}"
        );
        assert!(
            before_call < line && line < after_call,
            "panic line {line} must blame the call site between \
             {before_call} and {after_call}"
        );
    }

    /// Constructors and the rule stay `const`-evaluable for every
    /// kind, exception veto included: the mismatch guard's per-pair
    /// literal panic messages exist precisely because a formatted
    /// panic would break this, so pin it instead of assuming it.
    #[test]
    fn constructors_and_rule_are_const_evaluable() {
        const FENCE: bool = ConnectionKind::Fence
            .vanilla_connects(ConnectionFacts::fence(false, false, true, false));
        const WALL: bool = ConnectionKind::Wall
            .vanilla_connects(ConnectionFacts::wall(false, false, true, false, false));
        const BARS: bool = ConnectionKind::Bars
            .vanilla_connects(ConnectionFacts::bars(true, true, false, false));
        assert!(FENCE, "same-fence join");
        assert!(WALL, "aligned-gate join");
        assert!(!BARS, "exception vetoes the sturdy face");
    }

    /// The facts travel by value on every neighbour/collision
    /// query, so they stay a single packed byte: the kind tag in
    /// the top two bits plus one bit per fact, no padding. A new
    /// fact or a wider field must trip this and be a conscious
    /// size decision, not silent bloat on the hot path.
    #[test]
    fn facts_stay_a_register_sized_value() {
        assert_eq!(std::mem::size_of::<ConnectionKind>(), 1);
        assert_eq!(std::mem::size_of::<ConnectionFacts>(), 1);
        assert_eq!(std::mem::align_of::<ConnectionFacts>(), 1);
    }

    /// Regression for the packed representation: every kind/fact
    /// combination is a distinct one-byte value (so `Eq`/`Hash`
    /// cannot conflate two different classifications), each fact
    /// bit decodes back to the fact that was packed, and `Debug`
    /// still prints the old field-by-field shape a log reader
    /// expects instead of the packed byte.
    #[test]
    fn packed_facts_are_distinct_and_decode_to_their_facts() {
        let mut seen = std::collections::HashSet::new();
        for kind in [
            ConnectionKind::Fence,
            ConnectionKind::Wall,
            ConnectionKind::Bars,
        ] {
            for bits in 0..64u8 {
                let packed = facts(bits, kind);
                assert_eq!(packed.kind(), kind, "{kind:?} bits {bits:#08b}");
                assert_eq!(packed.face_solid(), bits & 1 != 0);
                assert_eq!(packed.exception_for_connection(), bits & 2 != 0);
                assert_eq!(packed.same_fence(), bits & 4 != 0);
                assert_eq!(packed.aligned_fence_gate(), bits & 8 != 0);
                assert_eq!(packed.neighbour_is_wall(), bits & 16 != 0);
                assert_eq!(packed.neighbour_is_bars_or_pane(), bits & 32 != 0);
                assert!(seen.insert(packed), "{kind:?} bits {bits:#08b}");
            }
        }
        assert_eq!(seen.len(), 192);
        assert_eq!(
            format!("{:?}", ConnectionFacts::fence(true, false, true, false)),
            "ConnectionFacts { kind: Fence, face_solid: true, \
             exception_for_connection: false, same_fence: true, \
             aligned_fence_gate: false, neighbour_is_wall: false, \
             neighbour_is_bars_or_pane: false }"
        );
    }

    /// Each positional constructor argument lands in its own field:
    /// single-hot inputs, so swapping two same-valued arguments in a
    /// constructor (which the mostly-`true` inputs above cannot see,
    /// e.g. fence `same_fence`/`aligned_fence_gate` or bars
    /// `neighbour_is_wall`/`neighbour_is_bars_or_pane`) fails here.
    /// The vanilla answer for each single fact is pinned too: every
    /// fact connects on its own except the exception, which alone
    /// (no sturdy face to veto, no class join) does not.
    #[test]
    fn constructors_map_each_positional_fact_to_its_own_field() {
        let fence = [
            ConnectionFacts::fence(true, false, false, false),
            ConnectionFacts::fence(false, true, false, false),
            ConnectionFacts::fence(false, false, true, false),
            ConnectionFacts::fence(false, false, false, true),
        ];
        let fence_fields: Vec<_> = fence
            .iter()
            .map(|f| {
                (
                    f.face_solid(),
                    f.exception_for_connection(),
                    f.same_fence(),
                    f.aligned_fence_gate(),
                    f.neighbour_is_wall(),
                    f.neighbour_is_bars_or_pane(),
                )
            })
            .collect();
        assert_eq!(
            fence_fields,
            [
                (true, false, false, false, false, false),
                (false, true, false, false, false, false),
                (false, false, true, false, false, false),
                (false, false, false, true, false, false),
            ]
        );
        let fence_answers: Vec<_> = fence
            .iter()
            .map(|f| ConnectionKind::Fence.vanilla_connects(*f))
            .collect();
        assert_eq!(fence_answers, [true, false, true, true]);

        let wall = [
            ConnectionFacts::wall(true, false, false, false, false),
            ConnectionFacts::wall(false, true, false, false, false),
            ConnectionFacts::wall(false, false, true, false, false),
            ConnectionFacts::wall(false, false, false, true, false),
            ConnectionFacts::wall(false, false, false, false, true),
        ];
        let wall_fields: Vec<_> = wall
            .iter()
            .map(|f| {
                (
                    f.face_solid(),
                    f.exception_for_connection(),
                    f.same_fence(),
                    f.aligned_fence_gate(),
                    f.neighbour_is_wall(),
                    f.neighbour_is_bars_or_pane(),
                )
            })
            .collect();
        assert_eq!(
            wall_fields,
            [
                (true, false, false, false, false, false),
                (false, true, false, false, false, false),
                (false, false, false, true, false, false),
                (false, false, false, false, true, false),
                (false, false, false, false, false, true),
            ]
        );
        let wall_answers: Vec<_> = wall
            .iter()
            .map(|f| ConnectionKind::Wall.vanilla_connects(*f))
            .collect();
        assert_eq!(wall_answers, [true, false, true, true, true]);

        let bars = [
            ConnectionFacts::bars(true, false, false, false),
            ConnectionFacts::bars(false, true, false, false),
            ConnectionFacts::bars(false, false, true, false),
            ConnectionFacts::bars(false, false, false, true),
        ];
        let bars_fields: Vec<_> = bars
            .iter()
            .map(|f| {
                (
                    f.face_solid(),
                    f.exception_for_connection(),
                    f.same_fence(),
                    f.aligned_fence_gate(),
                    f.neighbour_is_wall(),
                    f.neighbour_is_bars_or_pane(),
                )
            })
            .collect();
        assert_eq!(
            bars_fields,
            [
                (true, false, false, false, false, false),
                (false, true, false, false, false, false),
                (false, false, false, false, true, false),
                (false, false, false, false, false, true),
            ]
        );
        let bars_answers: Vec<_> = bars
            .iter()
            .map(|f| ConnectionKind::Bars.vanilla_connects(*f))
            .collect();
        assert_eq!(bars_answers, [true, false, true, true]);
    }
}
