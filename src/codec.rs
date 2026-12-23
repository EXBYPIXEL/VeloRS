//! Bedrock binary primitives (protocol 766), byte-compatible with server.py.
//!
//! Type mapping vs the 766 wire names (gophertunnel v1.43.0
//! `minecraft/protocol`): `varint`/`varuint` are the 64-bit
//! Varint64/Varuint64 (zigzag / plain LEB128, max 10 bytes);
//! `varint32`/`varuint32` are the 32-bit forms (max 5 bytes) that
//! most 766 fields actually use — string/framed length prefixes,
//! packet headers, BlockPos/UBlockPos components. The 32-bit
//! helpers below are used for those so a 6-to-10-byte encoding of
//! a 32-bit field is rejected, not silently accepted.
//! NOTE: Horizon (Java edition) varints are a different encoding
//! (non-zigzag two's-complement LEB128, big-endian fixed width —
//! see crates/horizon-protocol/src/buf.rs); do not copy those
//! semantics here. Bedrock is zigzag + little-endian.
//!
//! Caller migration (wave2 prep): most 766 fields are the 32-bit
//! forms, but call sites still pass i64/u64/usize to the 64-bit
//! helpers. The `*_wide`/`count32` adapters below accept those
//! exact types, so migrating a call site is a rename, not a cast
//! hunt. For every in-range value the emitted bytes are identical
//! to `varint`/`varuint` (zigzag32 == zigzag64 truncated to the
//! i32 range; LEB128 of a u32 is width-independent) — migration
//! changes only what the *reader* rejects (6-to-10-byte forms).
//! Fields whose 766 type really is Varint64/Varuint64 (actor
//! unique/runtime ids, 64-bit metadata longs) must stay on
//! `varint`/`varuint`; do not blanket-rename. The audit count at
//! prep time is 98 such genuinely-64-bit call sites: rename those
//! to the explicit `varint64`/`varuint64` aliases (byte-identical)
//! so a later sweep can grep them out and never migrate them.
//!
//! Caller migration order (do in this order, one class per pass):
//! A. Genuine 64-bit: `varint`->`varint64`, `varuint`->`varuint64`
//!    (98 sites; rename only, bytes unchanged, then hands off).
//! B. Counts/lengths: `varuint(x.len() as u64)`->`count32(x.len())`;
//!    length+body pairs -> `string`/`framed`/`bytes32`.
//! C. Signed 32-bit fields held in i64 -> `varint32_wide`
//!    (or `try_varint32_wide` where the value is unvalidated).
//! D. Unsigned 32-bit fields held in u64 -> `varuint32_wide`
//!    (or `try_varuint32_wide` where the value is unvalidated).
//! E. Readers mirror B-D: `count32`/`count32_bounded`,
//!    `varint32_wide`, `varuint32_wide`, `bytes32_bounded`;
//!    genuine 64-bit reads -> `varint64`/`varuint64` (class A).
//! F. Positions/headers: `block_pos`/`signed_block_pos`/`packet`
//!    are already 32-bit; i64 coordinates -> `*_wide` variants.
//! After A, every remaining bare `varint`/`varuint` call site is
//! by construction a B-F candidate, never a genuine 64-bit field.
//!
//! Phase 0 state (recounted wave5 2026-12-16 Asia/Tehran;
//! occurrences `grep -ro`, outside this file; full queue in
//! `docs/CODEC_MIGRATION_QUEUE.md`, classification in
//! `docs/CODEC_MIGRATION_AUDIT.md` + `docs/CODEC_13_DELTA_CLASSIFY.md`):
//! **531 bare sites** (231 `.varint(` + 300 `.varuint(`),
//! **0 helper call sites** outside codec.rs at that recount —
//! prep only then; owning lanes have since begun migrating, so
//! these counts are a wave5 snapshot, not current state: recount
//! before quoting them, and nothing here is live/phone-proven
//! from codec tests alone. Per file
//! (bare / of which genuine-64): packets.rs 387/72,
//! server.rs 93/16, entities.rs 33/10, worldgen.rs 8/0,
//! dimensions.rs 5/0, registry.rs 1/0, persistence.rs 2/0 and
//! live48/end_gateway.rs 2/0 (4 false positives: their own
//! network-NBT readers, not this codec — never rename those).
//! Classification of the 531: **98 genuine-64** (class A, rename
//! to `varint64`/`varuint64` first, per file 72/16/10), **418
//! migratable 32-bit** (classes B-F), 11 uncertain (spec check
//! per field before touching), 4 false positives;
//! 531 = 418 + 98 + 11 + 4, no unclassified remainder.
//! The packets.rs +13 vs the audit's 374 are now classified
//! field-by-field (wave5 re-verified against the live helper):
//! all 13 are test-only readers in
//! `decode_level_settings_config_fields` (10 `.varint()` +
//! 3 `.varuint()`), **12 migratable (a) + 1 genuine-64 (b)**.
//! The (b) is the day-cycle-lock-time reader mirroring
//! LevelSettings time (Varint64, `world.time_of_day`) — it
//! renames to `.varint64()` in Phase 0 and must never narrow,
//! unlike its 12 neighbours (dimension/generator/gamemode/
//! difficulty/editor-world-type/education-offer/xbl+platform
//! broadcast/player-permissions -> `varint32_wide`, gamerules
//! count -> `count32`, gamerule type+int value ->
//! `varuint32_wide`); no blanket sweep of that helper. That
//! single (b) is why genuine-64 is 98, not 97 — never force
//! the count back. Golden proof for that rename lives below
//! (`wave5_golden_alias_equivalence`): a >i32 time value is
//! byte-identical through `varint`/`varint64` and unreadable
//! through `varint32_wide`. Hidden surface outside
//! the 531: packets.rs `rd_varint(`/`rd_varuint(` 35+49
//! occurrences (definitions included; callers mix classes, so
//! never blanket-rename the definitions) and worldgen.rs
//! `push_varint(` 4 occurrences (definition + 3 palette
//! callers, class C). Phase 0 is rename-only in the owning
//! files (packets/server/entities, one owner each); this file
//! only supplies the aliases/writers/readers they rename to.
//!
//! Recount (wave7, 2026-12-16 Asia/Tehran, occurrences outside
//! this file): bare sites are now **543** (233 `.varint(` +
//! 310 `.varuint(`), helper call sites still **0** — migration
//! still has not started outside this file, prep only. The
//! +12 vs the wave5 531 reconciles exactly, and only as:
//! packets.rs 387 -> **396** (+2 varint, +7 varuint,
//! **unclassified** — the 98/418/11 split above describes the
//! wave5 531, not today's 543; do not quote it as current and
//! do not force it back) plus live48/end_gateway.rs 2 -> **5**
//! `.varuint(`, all five its own local `R::varuint` (network-NBT
//! + snapshot readers), i.e. false positives like
//! persistence.rs's 2 — never rename those 7. Per file now:
//! packets.rs 396, server.rs 93, entities.rs 33, worldgen.rs 8,
//! dimensions.rs 5, registry.rs 1, persistence.rs 2 (FP),
//! live48/end_gateway.rs 5 (FP). So 543 = 418 + 98 + 11 + 7 FP
//! + 9 unclassified packets.rs delta; that delta must be
//! classified field-by-field before packets.rs Phase 0 signs
//! off, exactly as the +13 was. New hidden surface since
//! wave5: packets.rs also has a local `push_varint` closure
//! (1 definition, whose inner `.varint(` is one of the 396,
//! + 5 callers, all metadata type-7 long: FLAGS, FLAGS_EXT,
//! LEAD_HOLDER_EID, OWNER_EID, TARGET_EID) — class A: rename
//! the closure's inner call to `.varint64(` and all five
//! callers migrate at once; never narrow it to a 32-bit helper
//! (FLAGS bits 48-49 / -1 eids). Likewise the HeavyGate
//! classifier in packets.rs hand-parses a <=5-byte header and
//! masks bits 0..10, accepting 5th-byte bits past bit 31 that
//! `Reader::packet_header` rejects: it is deliberately
//! fail-closed (delay only), so a future peek/header helper
//! must not replace it without preserving that acceptance —
//! narrowing it would let a wide-encoded heavy packet sail
//! past the gate ungated.
//!
//! Recount (wave8, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites still **543**
//! (same per-file split as wave7), but helper call sites are
//! now **3** — migration has begun outside this file:
//! packets.rs `rd_varuint32`/`rd_varint32` wrappers (new
//! 32-bit readers beside `rd_varuint`/`rd_varint`, whose
//! inner bare calls are 2 of the 396; the old definitions
//! were not narrowed) and server.rs `Reader::packet_header`
//! in `handle_game_packet` (nonzero sub-clients dropped).
//! The 9 unclassified packets.rs delta from wave7 is still
//! unclassified; bare 543 must not be quoted as classified.
//! `crates/horizon-*` `.varint(` sites are Java-edition
//! encoding (see top), never this codec — excluded above.
//! Wave8 prep adds the bounded/peek/sizing counterparts the
//! first migrated lanes need (`try_*_bounded` writers,
//! `framed_packet_bounded`, non-consuming `peek_*32` /
//! `peek_packet_header`, `packet*_len`): prep only, 0 call
//! sites for the new names at addition, nothing here is
//! live/phone-proven from codec tests alone. In particular
//! `peek_packet_header` is strict-32-bit and must NOT
//! replace the HeavyGate classifier (see wave7 note).
//!
//! Recount (wave9, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites **549**
//! (236 `.varint(` + 313 `.varuint(`) — packets.rs 402
//! (+6 vs wave8's 396, **unclassified**; the 98/418/11
//! split still describes only the wave5 531, and the wave7
//! 9 + wave9 6 packets.rs deltas must be classified
//! field-by-field before packets.rs Phase 0 signs off),
//! server.rs 93, entities.rs 33, worldgen.rs 8,
//! dimensions.rs 5, registry.rs 1, persistence.rs 2 (FP),
//! live48/end_gateway.rs 5 (FP). Helper call sites now
//! **4** direct (packets.rs `.varuint32(`/`.varint32(`
//! inside the `rd_*32` wrappers, server.rs
//! `Reader::packet_header`, raknet.rs `framed_packet`)
//! plus **14** `rd_varuint32(`/`rd_varint32(` callers in
//! packets.rs (16 occurrences incl. the 2 definitions) —
//! the first real (a)-class reader migration; the old
//! `rd_varuint(`/`rd_varint(` still have 84 occurrences
//! (definitions included) and stay un-narrowed. Wave9 prep
//! closes the remaining mirror gaps those lanes hit:
//! `try_count32_bounded` (bounded writer for the count
//! reader), `peek_varint64`/`peek_varuint64`/`peek_count32`
//! (classify-before-commit for genuine-64/count fields),
//! zero-copy strict `string_ref`/`string_ref_bounded`
//! (dispatch compares without allocating or lossy-rewriting),
//! and `Reader::at_end` (the trailing-bytes check). Prep
//! only: 0 call sites for the new names at addition,
//! nothing here is live/phone-proven from codec tests alone.
//!
//! Recount (wave10, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites **547**
//! (234 `.varint(` + 313 `.varuint(`) — packets.rs 402,
//! server.rs 93, entities.rs 31 (-2 vs wave9's 33,
//! **unclassified**; do not fold it into the wave5
//! 98/418/11 split, which still describes only that 531,
//! and the wave7 9 + wave9 6 packets.rs deltas plus this
//! entities.rs -2 must be classified field-by-field before
//! Phase 0 signs off), worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 (FP),
//! live48/end_gateway.rs 5 (FP). Helper call sites
//! unchanged: **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions) in
//! packets.rs, old `rd_varuint(`/`rd_varint(` still 84.
//! Wave10 prep adds range-bounded 32-bit scalar helpers
//! (`try_*_bounded` writers, `*_bounded` readers,
//! `peek_*_bounded`, `*_bounded_len` sizing): counts had a
//! cap, but enum/range fields (dimension, gamemode,
//! difficulty, slot, ...) migrating to `varint32_wide`/
//! `varuint32_wide` had no atomic range check, so each lane
//! would hand-roll validate-then-read and risk consuming
//! the field before rejecting it. An empty range
//! (`min > max`) refuses everything, never wraps open.
//! Prep only: 0 call sites for the new names at addition,
//! nothing here is live/phone-proven from codec tests alone.
//!
//! Recount (wave11, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): unchanged from wave10 —
//! bare sites **547** (234 `.varint(` + 313 `.varuint(`;
//! packets.rs 402, server.rs 93, entities.rs 31,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP),
//! helper call sites **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. The wave7 9 +
//! wave9 6 packets.rs deltas and the entities.rs -2 stay
//! unclassified; the 98/418/11 split still describes only
//! the wave5 531. Wave11 prep adds the strictness axes the
//! lenient defaults deliberately do not enforce, as opt-in
//! helpers only (no existing reader/writer changes meaning):
//! `bool_strict` (0/1 only; `bool` keeps nonzero-is-true
//! tolerance), `packet_header_strict` (reserved bits above
//! 13 refused; `packet_header` keeps ignoring them like
//! gophertunnel), `*_canonical` varint readers (overlong
//! encodings refused; the plain readers keep accepting
//! them), finite-only float/vec writers+readers (NaN/inf
//! refused atomically; plain forms keep bit-exact
//! round-trip), `peek_framed_packet_bounded` /
//! `peek_string_ref_bounded`, and the non-wide bounded
//! sizing mirrors. Prep only: 0 call sites for the new
//! names at addition, nothing here is live/phone-proven
//! from codec tests alone. In particular the canonical /
//! strict-header readers must not replace tolerant
//! dispatch or the HeavyGate classifier (see wave7 note)
//! without a per-field spec check: vanilla tolerance is
//! the default for a reason.
//!
//! Wave12 (2026-12-16 Asia/Tehran) is the one deliberate
//! exception to that lenient-default rule, and it is live,
//! not prep: `Reader::string`/`string_bounded` now reject
//! invalid UTF-8 atomically instead of decoding lossily.
//! `Writer::string` can only emit valid UTF-8, packets.rs
//! `rd_string` already rejected invalid UTF-8 for the same
//! field class, and real callers (server.rs loom pattern,
//! ItemStackRequest filter strings, ingredient names,
//! modal-form JSON) were silently getting U+FFFD-rewritten
//! values for hostile bytes. Valid-input bytes/values are
//! unchanged; only malformed input that no 766 client
//! emits changes outcome (None, `pos` restored). Not
//! phone-proven; no cargo run in this lane.
//!
//! Recount (wave13, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites **548**
//! (234 `.varint(` + 314 `.varuint(`) — packets.rs 403
//! (+1 `.varuint(` vs wave11's 402, **unclassified**; the
//! wave7 9 + wave9 6 + wave13 1 packets.rs deltas and the
//! entities.rs -2 must be classified field-by-field before
//! Phase 0 signs off, and the 98/418/11 split still
//! describes only the wave5 531), server.rs 93,
//! entities.rs 31, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 (FP),
//! live48/end_gateway.rs 5 (FP). Helper call sites
//! unchanged: **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. Wave13 prep closes
//! the canonical gap wave11 left: canonical existed only
//! for scalar varints, so a length prefix could not be
//! checked at all — after `framed_packet`/`string` returns,
//! the caller cannot tell a minimal prefix from an overlong
//! one inside 5 bytes. Adds opt-in canonical length-prefix
//! readers (`framed_packet_canonical`, `bytes32_canonical`,
//! `string_canonical`, `string_ref_canonical`, each with a
//! `_bounded` form, plus `count32_canonical` /
//! `*_wide_canonical` scalar mirrors and matching peeks):
//! overlong prefix refused atomically, plain readers keep
//! accepting it. Prep only: 0 call sites for the new names
//! at addition, nothing here is live/phone-proven from
//! codec tests alone, and canonical prefix readers must
//! not replace tolerant batch/string dispatch (or the
//! HeavyGate classifier, wave7) without a per-field spec
//! check.
//!
//! Recount (wave14, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): unchanged from wave13 —
//! bare sites **548** (234 `.varint(` + 314 `.varuint(`;
//! packets.rs 403, server.rs 93, entities.rs 31,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP),
//! helper call sites **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. The wave7 9 +
//! wave9 6 + wave13 1 packets.rs deltas and the
//! entities.rs -2 stay unclassified; the 98/418/11 split
//! still describes only the wave5 531. Wave14 prep makes
//! the strictness axes compose, which they previously did
//! not: canonical existed for scalars and length prefixes
//! but not together with a range bound, and not at all
//! for the composite fields (`block_pos` components,
//! `packet_header` reserved bits + minimal width), so a
//! strict lane had to choose one axis and hand-roll the
//! other after the bytes were already consumed. Adds
//! opt-in `*_canonical_bounded` scalar readers (32/64,
//! wide mirrors), `block_pos_canonical` /
//! `signed_block_pos_canonical` (+ wide), `packet_header_
//! canonical` / `packet_header_strict_canonical`,
//! range-bounded genuine-64 helpers (`try_varint64_
//! bounded` writers, `varint64_bounded` readers, sizing),
//! the missing peeks (`peek_lef64_finite`, wide-canonical,
//! unbounded framed/string_ref canonical, bytes32), and
//! `block_pos_len`/`signed_block_pos_len` sizing. One
//! non-opt-in fix: `framed_packet` failure is now atomic
//! even when `pos` was left past the buffer end (public
//! field) — the body slice failure previously kept the
//! consumed prefix; valid-input behaviour is unchanged.
//! Prep only otherwise: 0 call sites for the new names at
//! addition, nothing here is live/phone-proven from codec
//! tests alone, and canonical/strict composite readers
//! must not replace tolerant dispatch or the HeavyGate
//! classifier (wave7) without a per-field spec check.
//!
//! Recount (wave15, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): unchanged from wave14 —
//! bare sites **548** (234 `.varint(` + 314 `.varuint(`;
//! packets.rs 403, server.rs 93, entities.rs 31,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP),
//! helper call sites **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. The wave7 9 +
//! wave9 6 + wave13 1 packets.rs deltas and the
//! entities.rs -2 stay unclassified; the 98/418/11 split
//! still describes only the wave5 531. Wave15 prep adds
//! range-bounded positions (`try_*block_pos*_bounded`
//! writers, `*block_pos*_bounded` readers, sizing, peeks):
//! scalar enum/range fields got atomic bounds in wave10,
//! but a hostile coordinate triple still had to be read
//! whole and validated after consumption, and a writer
//! could saturate an out-of-world coordinate into an
//! aliased in-world block. Bounds are per-component
//! `min`/`max` triples; any empty component range refuses
//! everything, and the wide forms still require i32 fit
//! (a wide range never widens the wire). It also closes
//! the plain-peek mirror gap: peeks existed for the
//! strict/canonical/bounded/finite variants but not for
//! the plain tolerant readers (`peek_bool`, `peek_i8`,
//! `peek_*_wide`, `peek_bytes`, `peek_bytes32`,
//! `peek_*block_pos*`, `peek_vec2`/`vec3`, `peek_uuid`),
//! so classify-before-commit on a plain field meant
//! hand-cloning `Reader` at the call site. One non-opt-in
//! hardening, valid-input behaviour unchanged:
//! `Reader::at_end` is now exact (`pos == buf.len()`) —
//! a cursor left past the buffer end (public field)
//! previously reported `remaining() == 0`, so the
//! trailing-bytes check passed on a corrupt cursor.
//! Prep only otherwise: 0 call sites for the new names at
//! addition, nothing here is live/phone-proven from codec
//! tests alone.
//!
//! Recount (wave16, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): unchanged from wave15 —
//! bare sites **548** (234 `.varint(` + 314 `.varuint(`;
//! packets.rs 403, server.rs 93, entities.rs 31,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP),
//! helper call sites **4** direct + 16 `rd_varuint32(`/
//! `rd_varint32(` occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. The wave7 9 +
//! wave9 6 + wave13 1 packets.rs deltas and the
//! entities.rs -2 stay unclassified; the 98/418/11 split
//! still describes only the wave5 531. Wave16 prep makes
//! the position strictness axes compose, as wave14 did
//! for scalars: canonical positions (wave14) and bounded
//! positions (wave15) existed separately, so a strict
//! lane had to choose minimal encoding or the world box
//! and hand-roll the other after the bytes were already
//! consumed (component widths are unrecoverable after a
//! bounded read; the box check after a canonical read
//! has already committed). Adds opt-in
//! `*block_pos*_canonical_bounded` readers (+ wide) and
//! matching peeks: overlong component, out-of-box
//! coordinate, or empty component range refuses the
//! whole position atomically. Writers/sizing need no
//! mirror (they already emit canonical bytes and the
//! bounded sizing checks the same box). Prep only: 0
//! call sites for the new names at addition, nothing
//! here is live/phone-proven from codec tests alone,
//! and canonical-bounded position readers must not
//! replace tolerant position dispatch without a
//! per-field spec check.
//!
//! Recount (wave17, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites **550**
//! (235 `.varint(` + 315 `.varuint(`) — packets.rs 403,
//! server.rs 95 (+2 vs wave16's 93, one of each,
//! **unclassified**; the wave7 9 + wave9 6 + wave13 1
//! packets.rs deltas, this server.rs +2, and the
//! entities.rs -2 must be classified field-by-field
//! before Phase 0 signs off, and the 98/418/11 split
//! still describes only the wave5 531), entities.rs 31,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP.
//! Helper call sites unchanged: **4** direct + 16
//! `rd_varuint32(`/`rd_varint32(` occurrences (incl. 2
//! definitions), old `rd_varuint(`/`rd_varint(` still 84.
//! Wave17 completes the fixed-width axis, the one
//! primitive family wave15's plain peeks skipped:
//! big-endian floats (`bef32`/`bef64` writers+readers,
//! finite-only mirrors) were missing beside the
//! big-endian ints (big-endian NBT float/double tags
//! had no codec form at all, so a lane hand-rolled
//! `to_be_bytes`), and no fixed-width reader had a
//! peek, so classify-before-commit on a plain
//! le/be field meant hand-cloning `Reader`. Adds
//! `peek_*` for every fixed-width reader plus the
//! `bef*_finite` peeks. Prep only: 0 call sites for
//! the new names at addition, nothing here is
//! live/phone-proven from codec tests alone, and
//! plain fixed-width forms keep bit-exact NaN-payload
//! round-trip (finite forms are opt-in).
//!
//! Recount (wave18, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): unchanged from
//! wave17 — bare sites **550** (235 `.varint(` + 315
//! `.varuint(`; packets.rs 403, server.rs 95,
//! entities.rs 31, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), helper call sites
//! **4** direct + 16 `rd_varuint32(`/`rd_varint32(`
//! occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` still 84. The wave7 9 +
//! wave9 6 + wave13 1 packets.rs deltas, the server.rs
//! +2, and the entities.rs -2 stay unclassified; the
//! 98/418/11 split still describes only the wave5 531.
//! Wave18 makes the float axes compose, as wave14/16
//! did for scalars/positions: integer positions got a
//! range box in wave15 and float fields got finite-only
//! forms in wave11/17, but a finite float position
//! (entity/player `vec3`, rotation `vec2`) still had
//! no box — a finite 1e38 coordinate passed
//! `vec3_finite` and poisoned downstream math exactly
//! like the NaN it excluded, and validating after a
//! plain read had already consumed the vector. Adds
//! opt-in `*_finite_bounded` writers/readers/peeks for
//! `lef32`/`lef64`/`bef32`/`bef64`/`vec2`/`vec3`:
//! value and both bounds must be finite and the value
//! inside `min..=max` (per-component for vecs), all
//! checked before any byte moves; a non-finite or
//! empty bound refuses everything, so `max = inf`
//! cannot smuggle an infinite coordinate back in.
//! Prep only: 0 call sites for the new names at
//! addition, nothing here is live/phone-proven from
//! codec tests alone, and plain/finite forms keep
//! their exact previous tolerance.
//!
//! Recount (wave19, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file): bare sites **551**
//! (236 `.varint(` + 315 `.varuint(`; packets.rs 403,
//! server.rs 95, entities.rs 32 (+1 `.varint(` vs
//! wave18's 31, landed from a concurrent lane during
//! this wave, **unclassified**), worldgen.rs 8,
//! dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), helper call sites
//! **4** direct + 28 `rd_varuint32(`/`rd_varint32(`
//! occurrences (incl. 2 definitions), old
//! `rd_varuint(`/`rd_varint(` now **66** on recount
//! (30 + 36; down from the 84 quoted through wave18
//! and 78 at this wave's start — a concurrent
//! packets.rs lane is migrating `rd_*` callers to
//! `rd_*32` in flight, so these two counts are a
//! moving snapshot: recount before quoting them,
//! and the drop is not by itself evidence of a
//! bare-site migration). The wave7 9 +
//! wave9 6 + wave13 1 packets.rs deltas, the server.rs
//! +2, the entities.rs -2, and this wave's entities.rs
//! +1 stay unclassified; the
//! 98/418/11 split still describes only the wave5 531.
//! Wave19 adds whole-batch pre-validation
//! (`validate_framed_batch` + canonical form): batch
//! dispatch could only discover a truncated/over-cap
//! tail *after* the packets before it were already
//! dispatched, because `framed_packet` validates one
//! frame at a time and there was no non-consuming way
//! to prove the whole remaining buffer is exactly
//! `<= max_packets` frames of `<= max_packet_len`
//! ending at the buffer end. The validator walks a
//! clone, never moves `pos`, counts empty frames
//! (they consume the packet cap in dispatch too), and
//! refuses a cursor past the buffer end instead of
//! reporting an empty batch. Prep only: 0 call sites
//! for the new names at addition (raknet.rs dispatch
//! still validates frame-by-frame until its owner
//! adopts this), nothing here is live/phone-proven
//! from codec tests alone, and the canonical form
//! must not replace tolerant batch dispatch without
//! a per-field spec check (wave7 HeavyGate note).
//! Wave19 also adds range-bounded fixed-width
//! integer helpers (`try_*_bounded` writers,
//! `*_bounded` readers, `peek_*_bounded` for
//! u8/i8/le16..lei64/be16..bei64): the last
//! primitive family without an atomic range box
//! (varints wave10/14, positions wave15, floats
//! wave18), so a fixed-width enum/range field no
//! longer needs validate-after-consume hand-rolls.
//! Empty range refuses everything; in-range bytes
//! are identical to the plain forms, which keep
//! their exact previous tolerance. Prep only: 0
//! call sites for the new names at addition,
//! nothing here is live/phone-proven from codec
//! tests alone.
//!
//! Wave20 closes the same hole in the NBT block-state
//! encoders, the one family with no checked form:
//! `state_byte`/`state_int` wrap (`256` encodes as
//! byte `0`, `2^32` as int `0`) and `state_str`
//! truncates past the u16 limit, so a corrupt or
//! unvalidated state value silently hashes to the
//! runtime id of a *different* valid block state
//! instead of being refused. Adds `try_state_byte` /
//! `try_state_int` / `try_state_str`: `None` out of
//! the tag's range (i8 / i32 / u16 length), bytes
//! identical to the plain forms in range, which keep
//! their pinned wrapping/truncating contract for
//! existing callers. Prep only: 0 call sites for the
//! new names at addition (registry.rs still encodes
//! through the plain forms until its owner adopts
//! these and decides what a refused state means for
//! registry construction), nothing here is
//! live/phone-proven from codec tests alone.
//!
//! Recount (wave21, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file, snapshot at lane start;
//! concurrent lanes are moving these counts, recount
//! before quoting): bare sites **576** (245 `.varint(` +
//! 331 `.varuint(`; packets.rs 432, server.rs 89,
//! entities.rs 34, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP) — the wave19 551 and all
//! earlier deltas stay unclassified, and the 98/418/11
//! split still describes only the wave5 531. Direct
//! helper occurrences **6** (packets.rs `rd_*32` wrapper
//! inners 2, server.rs `packet_header`, raknet.rs
//! `framed_packet`, crafting.rs test `packet_header` +
//! `varuint32`), `rd_varuint32(`/`rd_varint32(`
//! occurrences **29** incl. 2 definitions, old
//! `rd_varuint(`/`rd_varint(` **22** incl. 2 definitions.
//! Note: this lane was briefed from a wave19 snapshot
//! (5509 lines), but the file at lane start was already
//! 6109 lines with wave20 `try_state_*` landed and
//! 0 external call sites for it, so wave20 was not
//! redone; this is the next step, not a duplicate.
//! Wave21 closes the hole wave20 left around
//! `block_hash` itself: checked encoders refuse aliasing
//! values, but the hash still truncated an over-long
//! block name / state key into another state's NBT,
//! accepted duplicate state names, and hashed raw
//! (tag, value) pairs whose tag and payload length
//! disagree (tag 1 with 2 bytes, tag 8 with a lying
//! length prefix or invalid UTF-8, tag 0/10 at all) —
//! every one a runtime id for NBT that cannot exist.
//! Adds `try_block_hash` / `try_block_hash_bounded`
//! (caller-capped state count): `None` for any of the
//! above, hash identical to `block_hash` for every
//! well-formed input (tags 1/3/8 with exact payloads,
//! names/keys/string values within the u16 limit),
//! whose plain form keeps its pinned truncating /
//! duplicate-tolerant contract for existing callers.
//! Prep only: 0 call sites for the new names at
//! addition (registry.rs still hashes through
//! `block_hash` until its owner adopts these and
//! decides what a refused state means for registry
//! construction), nothing here is live/phone-proven
//! from codec tests alone.
//!
//! Recount (wave22, 2026-12-16 Asia/Tehran, `src/` only,
//! occurrences outside this file, snapshot at lane start;
//! concurrent lanes are moving these counts, recount
//! before quoting): bare sites **576**, same per-file
//! split as wave21 (245 `.varint(` + 331 `.varuint(`;
//! packets.rs 432, server.rs 89, entities.rs 34,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP);
//! `try_block_hash` / `try_state_*` external occurrences
//! still **0**, plain `block_hash(` 3 (registry.rs).
//! One adoption since wave19: `validate_framed_batch`
//! now has 1 external occurrence (raknet.rs) — that
//! family's prep is no longer entirely unadopted, but
//! nothing in this wave is. Wave22 composes the
//! semantic-range axis wave20/21 left open: checked
//! encoders refuse values the *tag* cannot hold and
//! `try_block_hash` refuses NBT that cannot exist, but
//! neither refuses a value the *state* cannot take —
//! age `100` in a byte state, facing `"northh"` —
//! which still hashes to the runtime id of a block
//! state no registry contains. Adds
//! `try_state_byte_bounded` / `try_state_int_bounded`
//! (inclusive caller range), `try_state_str_bounded`
//! (caller length cap), and `try_state_byte_one_of` /
//! `try_state_int_one_of` / `try_state_str_one_of`
//! (caller allowed set, for enum states): `None`
//! outside the range/set/cap, bytes identical to the
//! wave20 checked forms (hence the plain forms) inside
//! it. Empty range/set refuses everything; bounds
//! wider than the tag never widen it (a byte bound of
//! 255 still refuses 128, a string cap past u16 still
//! refuses past u16), so no aliasing path reopens.
//! Prep only: 0 call sites for the new names at
//! addition (registry.rs/server.rs still encode
//! through the plain `state_*` forms until their
//! owners adopt these per state), nothing here is
//! live/phone-proven from codec tests alone.
//!
//! Recount (wave23, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start — verified identical to the wave22
//! brief: this file 6485 lines, standalone tests
//! 54/54): bare sites **576**, same per-file split
//! as wave21/22 (245 `.varint(` + 331 `.varuint(`;
//! packets.rs 432, server.rs 89, entities.rs 34,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP);
//! wave20-22 `try_state_*` / `try_block_hash*`
//! external occurrences still **0**. Wave23 composes
//! wave21+22, which still did not compose with each
//! other: the semantic encoders validate one value
//! at construction, but `try_block_hash` itself
//! accepts any well-formed state set — an unknown
//! state name, a missing required state, an extra
//! state, the right name under the wrong tag, or a
//! raw age-`100` payload that never went through
//! `try_state_byte_bounded` all hash to runtime ids
//! no registry contains. Adds `StateSpec` +
//! `try_block_hash_schema`: the state set must match
//! the caller's schema exactly (same names, no
//! missing/extra/duplicate on either side, tag per
//! spec) and every decoded value must satisfy its
//! wave22 range/set/cap, on top of every wave21
//! well-formedness refusal. Schema-conforming input
//! hashes identically to `block_hash`; an empty
//! schema admits only the stateless hash. Prep
//! only: 0 call sites for the new names at addition
//! (registry.rs still hashes through `block_hash`
//! until its owner supplies per-block schemas and
//! decides what a refused state means for registry
//! construction), nothing here is
//! live/phone-proven from codec tests alone.
//!
//! Recount (wave24, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start — verified identical to the wave23
//! landing: this file 6752 lines): bare sites
//! **576**, same per-file split as wave21-23 (245
//! `.varint(` + 331 `.varuint(`; packets.rs 432,
//! server.rs 89, entities.rs 34, worldgen.rs 8,
//! dimensions.rs 5, registry.rs 1, persistence.rs
//! 2 FP, live48/end_gateway.rs 5 FP); wave20-23
//! `try_state_*` / `try_block_hash*` / `StateSpec`
//! external occurrences still **0** (the one adopted
//! helper remains `validate_framed_batch` in
//! raknet.rs). Wave24 brings the wave22 allowed-set
//! axis to wire strings, which never got it: enum
//! string fields (facing/axis/mode names) could be
//! length-capped (`string_bounded`) and UTF-8-strict
//! (`string_strict`), but `"northh"` / `"North"`
//! still passed both, and matching after a plain
//! read loses atomicity — the value is consumed
//! before the caller learns it is impossible, so
//! there is no fallback re-read and (for `string`)
//! an allocation is spent on a refused value. Adds
//! `Writer::try_string_one_of`,
//! `Reader::string_ref_one_of` / `string_one_of`,
//! canonical-prefix variants, and peeks: exact
//! match only (no case folding, no prefix match),
//! empty set refuses everything, refusal is atomic
//! (`pos` / buffer unchanged), and the reader cap
//! is the longest allowed entry, so an over-long
//! hostile prefix refuses before the UTF-8 scan.
//! Plain tolerance is preserved (overlong length
//! prefix inside 5 bytes passes the non-canonical
//! forms). Prep only: 0 call sites for the new
//! names at addition, nothing here is
//! live/phone-proven from codec tests alone.
//!
//! Recount (wave25, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start — file 6961 lines, standalone tests
//! 56/56, both as briefed): bare sites **581**, not
//! the briefed 576 (245+331 at wave21-24 recount;
//! now packets.rs 436, server.rs 89, entities.rs
//! 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP — the +4 packets.rs
//! and +1 entities.rs landed from concurrent lanes
//! and are **unclassified**; do not fold them into
//! the wave5 98/418/11 split, which still describes
//! only that 531); wave24 `*_string_one_of` /
//! `string*_one_of` external occurrences still
//! **0**. Wave25 brings the wave22/24 allowed-set
//! axis to wire scalars, which never got it: enum
//! varint fields could be range-bounded (wave10/14)
//! and canonical-checked (wave11/14), but a sparse
//! enum (values 0, 1, 3 — no 2) still accepted the
//! hole value through both, and matching after a
//! plain read loses atomicity exactly as wave24
//! described for strings. Adds `try_*_one_of`
//! writers, `*_one_of` / `*_canonical_one_of`
//! readers, peeks, and `*_one_of_len` sizing for
//! varint32/varuint32 (+ wide mirrors) and the
//! genuine-64 pair: exact membership only, empty
//! set refuses everything, refusal is atomic
//! (`pos` / buffer unchanged), and a listed wide
//! value past the 32-bit width still refuses (the
//! set narrows the checked writer, never widens
//! the wire). Plain tolerance is preserved
//! (overlong encodings inside the width pass the
//! non-canonical forms). Prep only: 0 call sites
//! for the new names at addition, nothing here is
//! live/phone-proven from codec tests alone, and
//! one_of readers must not replace tolerant enum
//! dispatch without a per-field spec check (a
//! future vanilla value is refused, by design).
//!
//! Recount (wave26, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the wave25
//! landing as briefed: this file 7526 lines,
//! standalone tests 57/57): bare sites **582**
//! (246 `.varint(` + 336 `.varuint(`; packets.rs
//! 437, server.rs 89, entities.rs 35, worldgen.rs
//! 8, dimensions.rs 5, registry.rs 1, persistence.rs
//! 2 FP, live48/end_gateway.rs 5 FP) -- the +1
//! packets.rs vs wave25's 581 landed from a
//! concurrent lane and is **unclassified**; do not
//! fold it into the wave5 98/418/11 split, which
//! still describes only that 531. Wave20-25 prep
//! names (`try_state_*`, `try_block_hash*`,
//! `StateSpec`, `*_one_of`) external occurrences
//! still **0**. Wave26 brings the wave22/24/25
//! allowed-set axis to fixed-width integers, the
//! last primitive family without it: they got an
//! atomic range box in wave19, but a sparse
//! fixed-width enum (a `u8` mode 0/1/3, a `lei32`
//! gamemode with a hole, a big-endian NBT short
//! tag set) still accepted the hole value through
//! the bounded forms, and matching after a plain
//! read loses atomicity exactly as wave24/25
//! described. Adds `try_*_one_of` writers,
//! `*_one_of` readers, and `peek_*_one_of` for
//! u8/i8/le16..lei64/be16..bei64: exact membership
//! only, empty set refuses everything, duplicates
//! are harmless, refusal is atomic (`pos` / buffer
//! unchanged, truncation included), and listed
//! bytes are identical to the plain writers. No
//! sizing mirror (constant width, as wave19) and
//! no canonical form (fixed width has no overlong
//! encoding to refuse). Prep only: 0 call sites
//! for the new names at addition, nothing here is
//! live/phone-proven from codec tests alone, and
//! one_of readers must not replace tolerant enum
//! dispatch without a per-field spec check (a
//! future vanilla value is refused, by design).
//!
//! Recount (wave27, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 8059 lines, standalone tests 58/58):
//! bare sites **584** (246 `.varint(` + 338
//! `.varuint(`; packets.rs 439, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP) -- the +2 packets.rs
//! vs wave26's 582 landed from concurrent lanes and
//! is **unclassified**; do not fold it into the
//! wave5 98/418/11 split, which still describes
//! only that 531. Wave20-26 prep names
//! (`try_state_*`, `try_block_hash*`, `StateSpec`,
//! `*_one_of`) external occurrences still **0**.
//! Wave27 brings the wave22/24/25/26 allowed-set
//! axis to composite positions, the one composite
//! family without it: positions got a range box in
//! wave15 and canonical+bounded in wave16, but a
//! sparse anchor set (portal/structure/spawn
//! triples) still accepted every in-box hole
//! triple through the bounded forms, and matching
//! after a plain read loses atomicity exactly as
//! wave24-26 described -- worse here, because the
//! component widths are unrecoverable after
//! consumption, so there is no fallback re-read at
//! a known offset. Adds `try_*block_pos*_one_of`
//! writers, `*block_pos*_one_of` readers (plain
//! and canonical, signed and wide mirrors),
//! `peek_*block_pos*_one_of`, and
//! `*block_pos*_one_of_len` sizing: exact triple
//! membership only (a triple whose components are
//! each listed in some other triple still
//! refuses), empty set refuses everything,
//! duplicates are harmless, refusal is atomic
//! (`pos` / buffer unchanged, truncation
//! included), a listed wide triple past the i32
//! width still refuses (the set narrows, never
//! widens the wire), and listed bytes are
//! identical to the plain writers. Plain
//! tolerance is preserved (overlong components
//! inside 5 bytes pass the non-canonical forms).
//! Prep only: 0 call sites for the new names at
//! addition, nothing here is live/phone-proven
//! from codec tests alone, and one_of position
//! readers must not replace tolerant position
//! dispatch without a per-field spec check (a
//! future vanilla anchor is refused, by design).
//!
//! Recount (wave28, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- the brief said standalone 58/58,
//! but wave27 had already landed: this file 8596
//! lines, standalone tests 59/59): bare sites
//! **585** (247 `.varint(` + 338 `.varuint(`;
//! packets.rs 440, server.rs 89, entities.rs 35,
//! worldgen.rs 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs 5 FP)
//! -- the +1 packets.rs vs wave27's 584 landed from
//! a concurrent lane and is **unclassified**; do
//! not fold it into the wave5 98/418/11 split,
//! which still describes only that 531. Wave20-27
//! prep names (`try_state_*`, `try_block_hash*`,
//! `StateSpec`, `*_one_of`) external occurrences
//! still **0**. Wave28 brings the wave22/24/25/26/27
//! allowed-set axis to floats and float vectors,
//! the last primitive family without it: they got
//! finite-only forms in wave11/17 and a finite
//! range box in wave18, but a sparse float enum
//! (a scale/rotation step of 0, 1, 3 -- no 2) or a
//! sparse anchor-vector set still accepted every
//! in-box hole value through the bounded forms,
//! and matching after a plain read loses atomicity
//! exactly as wave24-27 described. Adds
//! `try_*f*_one_of` / `try_vec*_one_of` writers,
//! `*f*_one_of` / `vec*_one_of` readers, and
//! matching peeks, each also in a `*_finite_one_of`
//! form composing the wave11 finite axis.
//! Membership is **bit-exact** (`to_bits`), never
//! float equality: `0.0` does not admit `-0.0`, a
//! listed NaN admits only its own payload (plain
//! forms only; the finite forms refuse a listed
//! NaN/inf, so a set cannot smuggle a non-finite
//! coordinate back in, as wave18's bounds could
//! not), and a vec tuple whose components are each
//! listed in some other tuple still refuses.
//! Empty set refuses everything, duplicates are
//! harmless, refusal is atomic (`pos` / buffer
//! unchanged, truncation included), and listed
//! bytes are identical to the plain writers. No
//! sizing mirror (constant width, as wave19/26)
//! and no canonical form (fixed width has no
//! overlong encoding to refuse). Prep only: 0 call
//! sites for the new names at addition, nothing
//! here is live/phone-proven from codec tests
//! alone, and one_of float/vec readers must not
//! replace tolerant float dispatch without a
//! per-field spec check (a future vanilla step or
//! anchor is refused, by design).
//!
//! Recount (wave29, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 9224 lines, standalone tests 60/60):
//! bare sites **585** (247 `.varint(` + 338
//! `.varuint(`; packets.rs 440, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), unchanged from
//! wave28 -- no new unclassified delta this wave,
//! and the 98/418/11 split still describes only
//! the wave5 531. Wave20-28 prep names
//! (`try_state_*`, `try_block_hash*`, `StateSpec`,
//! `*_one_of`) external occurrences still **0**.
//! Wave29 brings the wave22/24/25/26/27/28
//! allowed-set axis to the packet header, the one
//! composite dispatch field without it: the header
//! got strict reserved bits in wave11 and
//! canonical width in wave14, but a dispatch lane
//! that may only accept a sparse set of packet ids
//! (a handshake/state phase, a heavy-packet class)
//! still accepted every in-field hole id through
//! both, and matching after a plain
//! `packet_header` read loses atomicity exactly as
//! wave24-28 described -- the header is consumed
//! before the caller learns the id is impossible
//! in this phase, so there is no fallback re-read
//! at a known offset. Adds `try_packet_one_of` /
//! `try_packet_header_one_of` writers,
//! `packet_header_one_of` readers composing with
//! the strict and canonical axes
//! (`_strict_one_of`, `_canonical_one_of`,
//! `_strict_canonical_one_of`), matching peeks,
//! and `packet*_one_of_len` sizing: exact packet
//! id membership only (the sub-clients are range-
//! checked as in `try_packet_header`, never
//! set-matched), empty set refuses everything,
//! duplicates are harmless, refusal is atomic
//! (`pos` / buffer unchanged, truncation
//! included), a listed id past the 10-bit field
//! still refuses (the set narrows, never widens
//! the wire), and listed bytes are identical to
//! the plain writers. Plain tolerance is
//! preserved (reserved bits above 13 are ignored
//! by the non-strict forms and an overlong header
//! inside 5 bytes passes the non-canonical
//! forms). Prep only: 0 call sites for the new
//! names at addition, nothing here is
//! live/phone-proven from codec tests alone, and
//! one_of header readers must not replace
//! tolerant dispatch or the HeavyGate classifier
//! (wave7) without a per-phase spec check (a
//! future vanilla packet id is refused, by
//! design).
//!
//! Recount (wave30, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 9517 lines, standalone tests 61/61):
//! bare sites **585** (247 `.varint(` + 338
//! `.varuint(`; packets.rs 440, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), unchanged from
//! wave28/29 -- no new unclassified delta this
//! wave, and the 98/418/11 split still describes
//! only the wave5 531. Wave20-29 prep names
//! (`try_state_*`, `try_block_hash*`, `StateSpec`,
//! `*_one_of`) external occurrences still **0**.
//! Wave30 brings the wave22/24/25/26/27/28/29
//! allowed-set axis to element counts, the one
//! length-prefix family without it: counts got a
//! cap in wave8/9 and canonical width in wave13,
//! but a sparse count set (a list field that may
//! hold only 0, 1, or 4 entries) still accepted
//! the hole counts 2/3 through both -- the cap
//! cannot express the holes -- and matching after
//! a plain `count32` read loses atomicity exactly
//! as wave24-29 described, worse here because the
//! count sizes the allocation/loop that follows
//! and its prefix width is unrecoverable after
//! consumption, so there is no fallback re-read
//! at a known offset. Adds `try_count32_one_of`
//! writer, `count32_one_of` /
//! `count32_canonical_one_of` readers, matching
//! peeks, and `count32_one_of_len` sizing: exact
//! membership only, empty set refuses everything,
//! duplicates are harmless, refusal is atomic
//! (`pos` / buffer unchanged, truncation
//! included), a listed count past u32::MAX still
//! refuses (the set narrows, never widens the
//! wire), and listed bytes are identical to
//! `count32`. Plain tolerance is preserved (an
//! overlong count prefix inside 5 bytes passes
//! the non-canonical forms). Prep only: 0 call
//! sites for the new names at addition, nothing
//! here is live/phone-proven from codec tests
//! alone, and one_of count readers must not
//! replace tolerant count dispatch without a
//! per-field spec check (a future vanilla count
//! is refused, by design).
//!
//! Recount (wave31, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 9728 lines, standalone tests 62/62):
//! bare sites **585** (247 `.varint(` + 338
//! `.varuint(`; packets.rs 440, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), unchanged from
//! wave28-30 -- no new unclassified delta this
//! wave, and the 98/418/11 split still describes
//! only the wave5 531. Wave20-30 prep names
//! (`try_state_*`, `try_block_hash*`, `StateSpec`,
//! `*_one_of`) external occurrences still **0**;
//! plain `uuid(` writers are 4 (packets.rs), with
//! no external `uuid` reader at all. Wave31 brings
//! the wave22/24-30 allowed-set axis to the UUID,
//! the one composite identity field without it:
//! it had a plain writer/reader/peek only, so a
//! lane that may only accept a known identity set
//! (an operator/allowlist, the session's own
//! player) still accepted every other UUID, and
//! matching after a plain read loses atomicity
//! exactly as wave24-30 described -- 16 bytes are
//! consumed before the caller learns the identity
//! is impossible here, so there is no fallback
//! re-read at a known offset. Adds
//! `try_uuid_one_of` writer, `uuid_one_of` reader,
//! `peek_uuid_one_of`, and `uuid_one_of_len`
//! sizing: exact membership of the *decoded*
//! UUID only (the wire halves are byte-reversed,
//! so a set matched against raw wire bytes would
//! admit the half-reversed twin of a listed
//! identity and refuse the identity itself), the
//! nil UUID admits only when listed, empty set
//! refuses everything, duplicates are harmless,
//! refusal is atomic (`pos` / buffer unchanged,
//! truncation included), and listed bytes are
//! identical to `uuid`. No canonical form (fixed
//! width, no overlong encoding to refuse). Prep
//! only: 0 call sites for the new names at
//! addition, nothing here is live/phone-proven
//! from codec tests alone, and one_of UUID
//! readers must not replace tolerant identity
//! dispatch without a per-field spec check (a
//! future legitimate player is refused, by
//! design).
//!
//! Recount (wave32, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 9919 lines, standalone tests 63/63):
//! bare sites **585** (247 `.varint(` + 338
//! `.varuint(`; packets.rs 440, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP), unchanged from
//! wave28-31 -- no new unclassified delta this
//! wave, and the 98/418/11 split still describes
//! only the wave5 531. Wave20-31 prep names
//! (`try_state_*`, `try_block_hash*`, `StateSpec`,
//! `*_one_of`) external occurrences still **0**;
//! plain `.bytes32(` writers are 3 and `.framed(`
//! 1, `framed_packet` occurrences 3, outside this
//! file. Wave32 brings the wave22/24-31
//! allowed-set axis to the length-prefixed raw
//! blob, the one length-prefixed family without
//! it: strings got it in wave24 and counts in
//! wave30, but a blob field that may only hold a
//! known payload set (a magic/empty-NBT/sentinel
//! body) still accepted every other body through
//! the bounded/canonical forms -- a cap cannot
//! express the set -- and matching after a plain
//! `bytes32`/`framed_packet` read loses atomicity
//! exactly as wave24-31 described, worse here
//! because the prefix width is unrecoverable
//! after consumption, so there is no fallback
//! re-read at a known offset. Adds
//! `try_bytes32_one_of` / `try_framed_one_of`
//! writers, `bytes32_one_of` /
//! `framed_packet_one_of` readers (each also
//! `_canonical_one_of`), matching peeks, and
//! `framed32_one_of_len` sizing: exact body
//! membership only (a body that is a prefix of,
//! or has as a prefix, a listed body still
//! refuses), the empty body admits only when
//! listed, empty set refuses everything,
//! duplicates are harmless, refusal is atomic
//! (`pos` / buffer unchanged, truncation
//! included), a listed body past u32::MAX still
//! refuses (the set narrows, never widens the
//! wire), and listed bytes are identical to
//! `bytes32`/`framed`. The reader cap is the
//! longest allowed body (as wave24), so an
//! over-long hostile prefix refuses before the
//! body is sliced. Plain tolerance is preserved
//! (an overlong length prefix inside 5 bytes
//! passes the non-canonical forms). Prep only:
//! 0 call sites for the new names at addition,
//! nothing here is live/phone-proven from codec
//! tests alone, and one_of blob readers must not
//! replace tolerant blob/batch dispatch without
//! a per-field spec check (a future vanilla
//! payload is refused, by design).
//!
//! Recount (wave33, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 10236 lines, standalone tests 64/64
//! debug and 65/65 release): bare sites **588**
//! (249 `.varint(` + 339 `.varuint(`; packets.rs
//! 443, server.rs 89, entities.rs 35, worldgen.rs
//! 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs
//! 5 FP) -- +3 vs wave32, all packets.rs (+2
//! varint, +1 varuint, **unclassified**; the
//! 98/418/11 split still describes only the wave5
//! 531, do not force it back). Wave20-32 prep
//! names (`try_state_*`, `try_block_hash*`,
//! `StateSpec`, `*_one_of`) external occurrences
//! still **0**; plain `.bool(` occurrences are
//! 166 outside this file (writer and reader share
//! the name, so that count does not split them).
//! Wave33 brings the wave22/24-32 allowed-set
//! axis to the bool, the one scalar family
//! without it: fixed-width ints got it in wave26,
//! but `u8_one_of(&[1])` is not a bool set -- a
//! flag that may only be true still had to choose
//! between tolerant `bool` (any nonzero byte
//! admits, the false case included in the value
//! it returns) and matching after consumption,
//! which loses atomicity exactly as wave24-32
//! described, and no `u8` set expresses "true,
//! with nonzero-is-true tolerance" or its strict
//! twin "true, wire byte exactly 1". Adds
//! `try_bool_one_of` writer, `bool_one_of` /
//! `bool_strict_one_of` readers, matching peeks,
//! and `bool_one_of_len` sizing: membership is
//! on the *decoded* bool, so the tolerant form
//! admits 2/0xFF for a listed `true` (plain
//! tolerance preserved) while the strict form
//! refuses them even then, a listed `false`
//! admits only wire 0 in both, empty set refuses
//! everything, duplicates are harmless, refusal
//! is atomic (`pos` / buffer unchanged,
//! truncation included), and listed bytes are
//! identical to `bool`. Prep only: 0 call sites
//! for the new names at addition, nothing here
//! is live/phone-proven from codec tests alone,
//! and one_of bool readers must not replace
//! tolerant flag dispatch without a per-field
//! spec check (the opposite flag value is
//! refused, by design).
//!
//! Recount (wave34, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the brief:
//! this file 10469 lines, standalone tests 65/65
//! debug and 66/66 release): bare sites **588**
//! (249 `.varint(` + 339 `.varuint(`; packets.rs
//! 443, server.rs 89, entities.rs 35, worldgen.rs
//! 8, dimensions.rs 5, registry.rs 1,
//! persistence.rs 2 FP, live48/end_gateway.rs
//! 5 FP) -- unchanged vs wave33, so the
//! 98/418/11 split still describes only the wave5
//! 531, do not force it back. Wave20-33 prep
//! names (`try_state_*`, `try_block_hash*`,
//! `StateSpec`, `*_one_of`) external occurrences
//! still **0**. Adoption census for this wave's
//! family: plain `.bytes(` occurrences are 121
//! outside this file, splitting as 74
//! `Writer::bytes` + 20 `Reader::bytes(n)` + 27
//! `str::bytes()` false positives (empty argument,
//! never codec sites); `.peek_bytes(` is 0.
//! Wave34 brings the wave22/24-33 allowed-set
//! axis to the fixed-width raw bytes, the one
//! byte family without it: the length-prefixed
//! blob got it in wave32, but a fixed field that
//! may only hold a known magic/sentinel still
//! accepted every other same-width value through
//! plain `bytes(n)`, and matching after that read
//! loses atomicity exactly as wave24-33 described
//! (the width is known here, so a fallback
//! re-read is possible -- but only by hand-rolling
//! the save/restore this reader exists to own).
//! Adds `try_bytes_one_of` writer,
//! `bytes_one_of` reader, matching peek, and
//! `bytes_one_of_len` sizing: the reader takes
//! the fixed width `n` explicitly (as `bytes(n)`
//! does) and only a listed entry of exactly that
//! width admits -- a listed prefix, extension,
//! or other-width entry never matches -- the
//! empty field admits only when `&[]` is listed
//! at width 0, empty set refuses everything,
//! duplicates are harmless, refusal is atomic
//! (`pos` / buffer unchanged, truncation and a
//! cursor past the end included), and listed
//! bytes are identical to plain `bytes` (raw, no
//! length prefix -- that is wave32's family, and
//! the names stay greppable apart). Prep only:
//! 0 call sites for the new names at addition,
//! nothing here is live/phone-proven from codec
//! tests alone, and one_of fixed-bytes readers
//! must not replace tolerant raw dispatch without
//! a per-field spec check (a future vanilla
//! sentinel is refused, by design).
//!
//! Recount (wave35, 2026-12-16 Asia/Tehran, `src/`
//! only, occurrences outside this file, snapshot at
//! lane start -- verified identical to the wave34
//! landing: this file 10688 lines, standalone tests
//! 66/66 debug): bare sites **588** (249 `.varint(`
//! + 339 `.varuint(`; packets.rs 443, server.rs 89,
//! entities.rs 35, worldgen.rs 8, dimensions.rs 5,
//! registry.rs 1, persistence.rs 2 FP,
//! live48/end_gateway.rs 5 FP) -- unchanged vs
//! wave33/34, so the 98/418/11 split still
//! describes only the wave5 531, do not force it
//! back. Wave20-34 prep names (`try_state_*`,
//! `try_block_hash*`, `StateSpec`, `*_one_of`)
//! external occurrences still **0**; the one
//! adopted family remains plain
//! `validate_framed_batch` (1 occurrence,
//! raknet.rs). Wave35 composes the two clusters
//! that still did not compose: whole-batch
//! pre-validation (wave19) proves framing and caps
//! only, and the packet-header strict/canonical/
//! one_of axes (wave11/14/29) judge one header at
//! a time, so a phase lane that may only accept a
//! sparse id set (a handshake/state phase, a
//! heavy-packet class) still had to choose between
//! validating the batch and then hand-walking a
//! clone frame by frame to re-judge every header,
//! or dispatching frame by frame and discovering
//! a hole id only after the packets before it
//! were already dispatched -- exactly the
//! half-processed batch wave19 exists to prevent.
//! Adds `validate_framed_batch_strict` /
//! `_strict_canonical` and the four `_one_of`
//! compositions (`_one_of`, `_strict_one_of`,
//! `_canonical_one_of`, `_strict_canonical_one_of`):
//! every frame's header must parse under the same
//! axes as the matching `packet_header_*` reader
//! (listed id, reserved bits above 13 zero under
//! strict, minimal header encoding under
//! canonical -- canonical also keeps wave19's
//! minimal length prefix, so both widths are
//! judged), the caps and exact-end rule are
//! wave19's, and `pos` never moves. Two deliberate
//! differences from plain validation, both by
//! design: an empty frame refuses here (it has no
//! header to judge, where plain validation counts
//! it toward the cap), and an exactly-empty
//! remainder is still `Some(0)` even with an empty
//! allowed set (no frame, no id to refuse -- a
//! lane that requires at least one packet checks
//! the count). Sub-clients are never set-matched
//! (wave29), a listed id past the 10-bit field
//! never matches, and payload bytes past the
//! header are not judged. Plain/canonical
//! validation keep their exact previous tolerance
//! (empty frames included). Prep only: 0 call
//! sites for the new names at addition (raknet.rs
//! still validates plainly until its owner adopts
//! a phase set), nothing here is live/phone-proven
//! from codec tests alone, and the strict/one_of
//! batch validators must not replace tolerant
//! batch dispatch or the HeavyGate classifier
//! (wave7) without a per-phase spec check (a
//! future vanilla packet id is refused, by
//! design).
//!
//! Wave36 (2026-12-17 Asia/Tehran) closes an
//! asymmetry defect in the allocating string
//! readers: `string` had canonical, bounded,
//! canonical+bounded, and one_of forms, and the
//! zero-copy reader had `string_ref_canonical_
//! one_of`, but the allocating canonical+one_of
//! composition was missing -- a caller needing an
//! owned canonical enum string had to hand-roll
//! read-then-match, losing atomicity (the value
//! consumed before the set/canonical check) and
//! allocating for refused values, exactly what
//! wave24/13 exist to prevent. Adds
//! `Reader::string_canonical_one_of` only:
//! listed value + minimal length prefix, refusal
//! atomic, allocation only for a listed value;
//! plain `string_one_of` keeps accepting overlong
//! prefixes. No recount this wave (counts above
//! are their waves' snapshots; recount before
//! quoting). Prep only: 0 call sites for the new
//! name at addition, nothing here is
//! live/phone-proven from codec tests alone.
//!
//! Wave37 (2026-12-17 Asia/Tehran) closes the
//! sizing asymmetry left by wave32:
//! `framed32_one_of_len` sizes the allowed-set
//! `bytes32`/`framed` writers, but the allowed-set
//! string writer (`try_string_one_of`, wave24) had
//! no sizing counterpart -- its set is `&[&str]`,
//! which cannot be passed where `&[&[u8]]` is
//! expected, so reserve/batch code sizing an enum
//! string field had to hand-roll membership or
//! reserve for a hole value the writer refuses.
//! Adds `string_one_of_len` only: `Some` total
//! (Varuint32 prefix + body) exactly when
//! `try_string_one_of` would write, `None` for an
//! unlisted/empty-set value and for a listed value
//! past u32::MAX. No recount this wave. Prep
//! only: 0 call sites for the new name at
//! addition, nothing here is live/phone-proven
//! from codec tests alone.
//!
//! Wave38 (2026-12-18 Asia/Tehran) fixes an
//! allocation defect in the block-hash family,
//! no wire/API change: `block_hash` heap-
//! allocated a sorted-refs `Vec` for every
//! unsorted state list, however small (a block
//! has a handful of states), and
//! `try_block_hash_bounded` /
//! `try_block_hash_schema` allocated + sorted a
//! keys/names `Vec` on every call even when the
//! input was already name-sorted -- the common
//! registry order `block_hash` itself already
//! fast-paths -- while the schema form also
//! hashed before checking `admits`, paying the
//! hash for inputs it then refused. Now:
//! unsorted lists of <= 16 states sort indices
//! on the stack, duplicate checks scan adjacent
//! keys when already sorted (allocating only
//! for genuinely unsorted input), and the
//! schema validates before hashing. Hashes and
//! refusals are byte-for-byte unchanged
//! (`block_hash` is live via registry.rs; the
//! `try_*` forms still have 0 call sites, so
//! nothing here is phone-proven from codec
//! tests alone). No recount this wave.
//!
//! Wave44 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: wave43 made plain
//! batch *validation* a single offset walk, but
//! dispatch still re-parsed every validated
//! frame through three layered calls
//! (`varuint32` + `remaining()` + `bytes()`,
//! each re-slicing/re-checking, `pos` written
//! then restored on refusal). `framed_packet_
//! inner` (plain + canonical, hence `bytes32`)
//! now scans prefix and body over one borrowed
//! tail and commits `pos` once, failure atomic
//! by construction. Prefix contract unchanged:
//! at most 5 bytes, 5th byte bits 28..=31 only,
//! overlong inside 5 bytes accepted plain /
//! refused canonical, length compared in u64
//! before any cast, corrupt cursor past the
//! end refused unmoved. No recount this wave;
//! nothing here is phone-proven from codec
//! tests alone.
//!
//! Wave45 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: wave44 gave the
//! framed/`bytes32` body reader the single
//! tail scan, but the string family
//! (`string`/`string_ref` and their bounded/
//! canonical/one_of forms, plus
//! `bytes32_one_of`) still read the identical
//! Varuint32-prefix + body wire through the
//! old three layered calls (`varuint32` +
//! `remaining()` + `bytes()`, `pos` written
//! then restored on every refusal).
//! `string_bytes_inner` now rides the wave44
//! scan and adds only its cap check: an
//! over-cap body is refused atomically
//! (`pos` restored, incl. prefix) before any
//! UTF-8 scan or allocation in the caller,
//! exactly as the layered form refused it
//! before slicing -- slicing is zero-copy, so
//! checking the cap on the sliced length
//! spends nothing the old order saved.
//! Prefix/canonical/corrupt-cursor contract
//! is wave44's, unchanged. No recount this
//! wave; nothing here is phone-proven from
//! codec tests alone.
//!
//! Wave46 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the fixed-width
//! readers (`le16`..`bef64`, hence every
//! bounded/one_of/finite/peek form layered on
//! them) plus `vec2`/`vec3`/`uuid` still read
//! through the dynamic `bytes(n)` -- a
//! `checked_add`, a two-ended range slice, and
//! a `try_into` length branch whose error arm
//! is unreachable -- for a width known at
//! compile time. They now share one
//! const-generic `fixed::<N>` tail scan
//! (`get(pos..)` + `first_chunk::<N>()`,
//! `pos` committed once, only on success):
//! truncation and a corrupt cursor past the
//! end (incl. near `usize::MAX`, where the
//! old `checked_add` was the guard) refuse
//! atomically by construction, and float
//! NaN payloads stay bit-exact. Dynamic
//! `bytes(n)` itself is unchanged for
//! genuinely variable widths. No recount
//! this wave; nothing here is phone-proven
//! from codec tests alone.
//!
//! Wave47 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: wave43's plain
//! batch-validation walk (the live raknet.rs
//! pre-validation, run before dispatch
//! re-parses every frame) still sent every
//! frame through the generic prefix loop --
//! a bounds-checked `get`, the 5th-byte
//! check, a shift/OR and the continuation
//! test -- even when the length prefix is
//! the single byte wave41 (reader) and
//! wave44 (dispatch) already fast-path: any
//! frame body under 128 bytes, the common
//! small-packet case in a batch. The walk
//! now takes that same single-byte branch
//! and enters the loop only for a
//! continuation first byte, seeded with it.
//! Prefix contract unchanged: at most
//! 5 bytes, 5th byte bits 28..=31 only,
//! overlong inside 5 bytes accepted (an
//! overlong small length still takes the
//! loop and passes), caps/empty-frame/
//! exact-end/corrupt-cursor rules are
//! wave43's. No recount this wave; nothing
//! here is phone-proven from codec tests
//! alone.
//!
//! Wave49 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the varuint
//! fast paths stopped at one byte (writer
//! wave41-era, reader wave41/48), but the
//! common multi-byte values are two bytes
//! (packet headers, counts/ids < 16384) and
//! three (larger counts/positions) -- those
//! still paid the generic encode loop plus a
//! variable-length `extend_from_slice` on
//! write, and the generic bounded loop
//! (per-byte last-byte check, shift/OR) on
//! read. `Writer::varuint` now extends a
//! fixed 2-/3-byte array for those widths
//! and `Reader::varuint_bounded` returns a
//! terminal second byte directly (the
//! two-byte budget still owes its overflow
//! check, as the one-byte budget did in
//! wave41). Bytes, overlong tolerance,
//! atomic refusal, and corrupt-cursor rules
//! are unchanged. No recount this wave;
//! nothing here is phone-proven from codec
//! tests alone.
//!
//! Wave50 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: wave49's writer
//! fast paths stopped at three bytes, but
//! every Varuint32/Varint32 field is at most
//! five -- zigzag block positions and larger
//! counts/ids routinely land in the four-
//! and five-byte widths, which still paid
//! the generic encode loop plus a
//! variable-length `extend_from_slice`.
//! `Writer::varuint` now extends a fixed
//! 4-/5-byte array for `n < 2^32` (one extra
//! compare for genuinely 64-bit values past
//! that, which keep the loop). Bytes are
//! unchanged at and around both boundaries
//! (2^28, 2^32). No recount this wave;
//! nothing here is phone-proven from codec
//! tests alone.
//!
//! Wave51 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the reader fast
//! paths stopped at two bytes (wave49) while
//! the writer now extends fixed arrays
//! through five (wave49/50), so every
//! three-byte value (larger counts/ids,
//! zigzag positions < 2^21) still built the
//! borrowed tail and ran the generic bounded
//! loop, which re-read the second byte the
//! two-byte branch had already judged.
//! `Reader::varuint_bounded` now returns a
//! terminal third byte directly (the
//! three-byte budget still owes its overflow
//! check, as the one-/two-byte budgets did)
//! and seeds the loop with the first three
//! bytes folded in for 4+-byte forms. Bytes,
//! overlong tolerance, atomic refusal, and
//! corrupt-cursor rules are unchanged. No
//! recount this wave; nothing here is
//! phone-proven from codec tests alone.
//!
//! Wave52 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the reader fast
//! paths stopped at three bytes (wave51)
//! while the writer extends fixed arrays
//! through five (wave49/50), so every four-/
//! five-byte value -- the rest of the
//! Varuint32/Varint32 range, zigzag block
//! positions included -- still built the
//! borrowed tail and ran the generic bounded
//! loop. `Reader::varuint_bounded` now
//! returns a terminal fourth/fifth byte
//! directly (the four-/five-byte budgets
//! still owe their overflow checks, as the
//! narrower budgets did) and seeds the loop
//! with the first five bytes folded in for
//! genuinely 64-bit 6+-byte forms. Bytes,
//! overlong tolerance, atomic refusal, and
//! corrupt-cursor rules are unchanged. No
//! recount this wave; nothing here is
//! phone-proven from codec tests alone.
//!
//! Wave53 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the scalar
//! reader fast paths now run through five
//! bytes (wave49/51/52), but the position
//! reader (`varuint32_triple`, wave42) still
//! sent every multi-byte component through
//! its generic loop -- and a position is read
//! for nearly every block/entity packet, its
//! components routinely two bytes (zigzag
//! |x|,|z| in 64..8192, y in 128..16384) or
//! three (larger coordinates). The triple
//! scan now returns a terminal second/third
//! byte per component directly and seeds the
//! loop with the first three bytes folded in
//! for four-/five-byte components, mirroring
//! wave49/51. Component contract unchanged:
//! at most 5 bytes, 5th byte bits 28..=31
//! only, overlong inside 5 bytes accepted,
//! failure atomic (`pos` committed once,
//! after all three components parse). No
//! recount this wave; nothing here is
//! phone-proven from codec tests alone.
//!
//! Wave54 (2026-12-18 Asia/Tehran) is speed
//! only, no wire/API change: the scalar and
//! position readers return a terminal
//! second/third byte directly (wave49/51/53),
//! but the two length-prefix scans every
//! batch runs twice -- plain validation
//! (wave43/47, single-byte branch only) and
//! dispatch (`framed_packet_inner`, wave44,
//! hence `bytes32`/string bodies) -- still
//! sent every two-/three-byte prefix through
//! their generic loops, and those are the
//! common frame sizes (body 128..16383 and
//! 16384..2^21, chunk packets included).
//! Both scans now return a terminal second/
//! third prefix byte directly and seed the
//! loop with the first three bytes folded in
//! for four-/five-byte prefixes, mirroring
//! wave53. Prefix contract unchanged: at
//! most 5 bytes, 5th byte bits 28..=31 only,
//! overlong inside 5 bytes accepted plain /
//! refused canonical, caps/empty-frame/
//! exact-end/corrupt-cursor rules and atomic
//! refusal are wave43/44's. No recount this
//! wave; nothing here is phone-proven from
//! codec tests alone.

/// Body length that fits a Varuint32 length prefix. A longer
/// body cannot be framed in 766 at all; clamping the body to
/// the prefix (instead of wrapping `len as u32` while writing
/// every byte) keeps the stream parseable in release builds,
/// same saturate-not-wrap contract as `varint32_wide`.
const fn len32(n: usize) -> usize {
    if n > u32::MAX as usize { u32::MAX as usize } else { n }
}

/// `s` capped at `limit` bytes, backing up to a UTF-8 char
/// boundary so the cut never splits a multi-byte char. Inputs
/// within the limit are returned untouched.
fn truncate_utf8(s: &str, limit: usize) -> &[u8] {
    let mut end = s.len().min(limit);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s.as_bytes()[..end]
}

/// Per-component inclusive range test for bounded
/// positions (wave15): any empty component range
/// (`min > max` on x, y, or z) refuses every position,
/// never wraps open — same contract as the wave10
/// scalar bounded helpers.
fn pos_in_range<T: PartialOrd + Copy>(
    p: (T, T, T), min: (T, T, T), max: (T, T, T),
) -> bool {
    p.0 >= min.0 && p.0 <= max.0
        && p.1 >= min.1 && p.1 <= max.1
        && p.2 >= min.2 && p.2 <= max.2
}

/// Finite + inclusive-range test for bounded floats
/// (wave18): the value *and both bounds* must be
/// finite — a plain `v >= min && v <= max` would let
/// `max = inf` admit an infinite coordinate and a NaN
/// bound silently refuse by comparison fallthrough
/// rather than by contract. Empty range (`min > max`)
/// refuses everything, never wraps open.
fn f32_in_range(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && min.is_finite() && max.is_finite()
        && v >= min && v <= max
}

/// `f64` counterpart of `f32_in_range`.
fn f64_in_range(v: f64, min: f64, max: f64) -> bool {
    v.is_finite() && min.is_finite() && max.is_finite()
        && v >= min && v <= max
}

/// Bit-exact allowed-set test for floats (wave28):
/// membership by `to_bits`, never float equality --
/// `0.0 == -0.0` would admit a sign the set did not
/// list, and `NaN != NaN` would make a listed NaN
/// payload unmatchable while a different payload
/// slipped the same check. Empty set refuses
/// everything, as every wave22-27 one_of helper.
fn f32_one_of(v: f32, allowed: &[f32]) -> bool {
    allowed.iter().any(|a| a.to_bits() == v.to_bits())
}

/// `f64` counterpart of `f32_one_of`.
fn f64_one_of(v: f64, allowed: &[f64]) -> bool {
    allowed.iter().any(|a| a.to_bits() == v.to_bits())
}

/// Bit-exact allowed-set test for `vec2` (wave28):
/// the whole tuple must be listed; components each
/// listed in some other tuple do not compose.
fn vec2_one_of(v: (f32, f32), allowed: &[(f32, f32)]) -> bool {
    allowed.iter().any(|a| {
        a.0.to_bits() == v.0.to_bits()
            && a.1.to_bits() == v.1.to_bits()
    })
}

/// Bit-exact allowed-set test for `vec3`; see
/// `vec2_one_of`.
fn vec3_one_of(
    v: (f32, f32, f32), allowed: &[(f32, f32, f32)],
) -> bool {
    allowed.iter().any(|a| {
        a.0.to_bits() == v.0.to_bits()
            && a.1.to_bits() == v.1.to_bits()
            && a.2.to_bits() == v.2.to_bits()
    })
}

#[derive(Default, Clone)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new() -> Self { Self(Vec::with_capacity(256)) }
    pub fn with_capacity(c: usize) -> Self { Self(Vec::with_capacity(c)) }
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self { self.0.extend_from_slice(b); self }
    pub fn u8(&mut self, v: u8) -> &mut Self { self.0.push(v); self }
    /// Signed Byte (766 `byte` fields): two's-complement single
    /// byte, not a varint. Callers previously hand-cast via
    /// `u8(v as u8)`, which reads as unsigned at the call site.
    pub fn i8(&mut self, v: i8) -> &mut Self { self.u8(v as u8) }
    pub fn bool(&mut self, v: bool) -> &mut Self { self.u8(v as u8) }
    /// Allowed-set `bool` writer (wave33) for a
    /// flag that may only hold one value here:
    /// `None` (nothing written) unless `v` is
    /// listed exactly. Empty set refuses
    /// everything; duplicates are harmless.
    /// Listed bytes identical to `bool` (0/1).
    pub fn try_bool_one_of(&mut self, v: bool, allowed: &[bool])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.bool(v))
    }
    pub fn varuint(&mut self, mut n: u64) -> &mut Self {
        // Hot path: most counts/ids fit one byte. Wider values are
        // encoded on the stack and appended in one extend, instead
        // of a capacity-checked push per byte. Bytes unchanged.
        if n < 0x80 { self.0.push(n as u8); return self; }
        // Wave49 speed: two-/three-byte values (packet
        // headers, counts/ids < 16384, larger counts and
        // zigzag positions < 2^21) extend a fixed-size
        // array instead of the generic loop plus a
        // variable-length extend, whose length the
        // compiler cannot turn into fixed stores.
        if n < 0x4000 {
            self.0.extend_from_slice(
                &[(n as u8 & 0x7F) | 0x80, (n >> 7) as u8]);
            return self;
        }
        if n < 0x20_0000 {
            self.0.extend_from_slice(&[
                (n as u8 & 0x7F) | 0x80,
                ((n >> 7) as u8 & 0x7F) | 0x80,
                (n >> 14) as u8,
            ]);
            return self;
        }
        // Wave50 speed: four-/five-byte values --
        // every remaining Varuint32/Varint32 field
        // (zigzag positions, larger counts/ids) --
        // fixed-size extends as above, instead of
        // the generic loop. One compare gates both
        // widths, so genuinely 64-bit values past
        // u32::MAX pay a single extra test before
        // the loop. Last byte needs no mask: the
        // width bound already caps it below 0x80
        // (below 0x10 at five bytes).
        if n < 0x1_0000_0000 {
            if n < 0x1000_0000 {
                self.0.extend_from_slice(&[
                    (n as u8 & 0x7F) | 0x80,
                    ((n >> 7) as u8 & 0x7F) | 0x80,
                    ((n >> 14) as u8 & 0x7F) | 0x80,
                    (n >> 21) as u8,
                ]);
            } else {
                self.0.extend_from_slice(&[
                    (n as u8 & 0x7F) | 0x80,
                    ((n >> 7) as u8 & 0x7F) | 0x80,
                    ((n >> 14) as u8 & 0x7F) | 0x80,
                    ((n >> 21) as u8 & 0x7F) | 0x80,
                    (n >> 28) as u8,
                ]);
            }
            return self;
        }
        let mut buf = [0u8; 10];
        let mut len = 0usize;
        loop {
            let b = (n & 0x7F) as u8;
            n >>= 7;
            if n == 0 { buf[len] = b; len += 1; break; }
            buf[len] = b | 0x80;
            len += 1;
        }
        self.0.extend_from_slice(&buf[..len]);
        self
    }
    pub fn varint(&mut self, n: i64) -> &mut Self {
        // BH-lane1: unsigned shift avoids overflow panic on i64::MIN
        // in debug builds (n << 1 overflows for |n| >= 2^62).
        self.varuint(((n as u64) << 1) ^ ((n >> 63) as u64))
    }
    /// 32-bit UnsignedVarInt (max 5 bytes on the wire).
    pub fn varuint32(&mut self, n: u32) -> &mut Self { self.varuint(n as u64) }
    /// 32-bit VarInt: ZigZag over i32, max 5 bytes on the wire.
    pub fn varint32(&mut self, n: i32) -> &mut Self {
        self.varuint(zigzag32(n) as u64)
    }
    /// Migration adapter: `varint32` for callers holding an i64
    /// (the type `varint` took). In-range bytes are identical to
    /// `varint(n)`; see module doc. Out-of-range is a caller bug
    /// (field is really 64-bit, or value unvalidated): debug builds
    /// assert, release saturates to the i32 bound rather than
    /// wrapping into an aliased small value.
    pub fn varint32_wide(&mut self, n: i64) -> &mut Self {
        debug_assert!(i32::try_from(n).is_ok(), "varint32_wide out of range: {n}");
        self.varint32(n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }
    /// Migration adapter: `varuint32` for callers holding a u64.
    /// Same contract as `varint32_wide`.
    pub fn varuint32_wide(&mut self, n: u64) -> &mut Self {
        debug_assert!(u32::try_from(n).is_ok(), "varuint32_wide out of range: {n}");
        self.varuint32(n.min(u32::MAX as u64) as u32)
    }
    /// Migration adapter for the `varuint(x.len() as u64)` count
    /// prefix pattern: a Varuint32 element count from a `usize`.
    /// Same contract as `varint32_wide` (a >u32::MAX count cannot
    /// be framed in 766 at all).
    pub fn count32(&mut self, n: usize) -> &mut Self {
        debug_assert!(u32::try_from(n).is_ok(), "count32 out of range: {n}");
        self.varuint32(n.min(u32::MAX as usize) as u32)
    }
    /// Explicit genuinely-64-bit Varint64 (migration class A).
    /// Byte-identical to `varint`; the name is the point — it marks
    /// a field that must never migrate to a 32-bit helper.
    pub fn varint64(&mut self, n: i64) -> &mut Self { self.varint(n) }
    /// Explicit genuinely-64-bit Varuint64; see `varint64`.
    pub fn varuint64(&mut self, n: u64) -> &mut Self { self.varuint(n) }
    /// Checked `varint32_wide` for unvalidated values: writes
    /// nothing and returns `None` out of i32 range, instead of
    /// debug-assert/saturate. Buffer is unchanged on failure.
    pub fn try_varint32_wide(&mut self, n: i64) -> Option<&mut Self> {
        match i32::try_from(n) {
            Ok(v) => Some(self.varint32(v)),
            Err(_) => None,
        }
    }
    /// Checked `varuint32_wide`; see `try_varint32_wide`.
    pub fn try_varuint32_wide(&mut self, n: u64) -> Option<&mut Self> {
        match u32::try_from(n) {
            Ok(v) => Some(self.varuint32(v)),
            Err(_) => None,
        }
    }
    /// Checked `count32` for unvalidated counts: writes nothing
    /// and returns `None` past u32::MAX, instead of
    /// debug-assert/saturate. Buffer is unchanged on failure.
    pub fn try_count32(&mut self, n: usize) -> Option<&mut Self> {
        match u32::try_from(n) {
            Ok(v) => Some(self.varuint32(v)),
            Err(_) => None,
        }
    }
    /// Varuint32 length prefix + body (migration class B), for
    /// byte-blob fields. Same bytes as `framed`; the separate name
    /// keeps batch framing and blob fields greppable apart.
    pub fn bytes32(&mut self, b: &[u8]) -> &mut Self {
        debug_assert!(b.len() <= u32::MAX as usize);
        let b = &b[..len32(b.len())];
        self.0.reserve(varuint_len(b.len() as u64) + b.len());
        self.varuint32(b.len() as u32);
        self.bytes(b)
    }
    pub fn string(&mut self, s: &str) -> &mut Self {
        // 766 string length is a Varuint32 (gophertunnel String);
        // a >u32::MAX string cannot be framed on this wire at all,
        // so release builds clamp at a char boundary (see len32)
        // instead of wrapping the prefix over the full body.
        debug_assert!(s.len() <= u32::MAX as usize);
        let b = truncate_utf8(s, u32::MAX as usize);
        // BH-lane13: reserve prefix+body once; a long string (skin /
        // login payload) otherwise reallocates mid-write.
        self.0.reserve(varuint_len(b.len() as u64) + b.len());
        self.varuint32(b.len() as u32);
        self.bytes(b)
    }
    /// BH-lane13: one length-prefixed packet (`varuint len + bytes`),
    /// the Bedrock batch framing. Reserves the exact total up front
    /// so batch building is one allocation, not a doubling chain.
    pub fn framed(&mut self, packet: &[u8]) -> &mut Self {
        // Batch framing length is likewise a Varuint32 in 766;
        // clamp like `bytes32` so prefix and body always agree.
        debug_assert!(packet.len() <= u32::MAX as usize);
        let packet = &packet[..len32(packet.len())];
        self.0.reserve(varuint_len(packet.len() as u64) + packet.len());
        self.varuint32(packet.len() as u32);
        self.bytes(packet)
    }
    /// Checked `bytes32` for unvalidated bodies: writes nothing
    /// and returns `None` past u32::MAX, instead of the
    /// debug-assert/clamp contract. Buffer unchanged on failure,
    /// so a caller can drop the whole packet, never emit a
    /// truncated blob under a valid-looking prefix.
    pub fn try_bytes32(&mut self, b: &[u8]) -> Option<&mut Self> {
        if b.len() > u32::MAX as usize { return None; }
        Some(self.bytes32(b))
    }
    /// Checked `framed`; see `try_bytes32`. Batch builders with
    /// an unvalidated packet length must use this (or check
    /// `framed32_len` first): clamping a framed packet silently
    /// splits one packet into a valid prefix + orphan tail.
    pub fn try_framed(&mut self, packet: &[u8]) -> Option<&mut Self> {
        if packet.len() > u32::MAX as usize { return None; }
        Some(self.framed(packet))
    }
    /// Checked `string`: `None` (nothing written) past
    /// u32::MAX instead of truncating at a char boundary — a
    /// truncated name/id/JSON is a different valid-looking
    /// value, which is exactly what unvalidated callers must
    /// not emit. In-range bytes identical to `string`.
    pub fn try_string(&mut self, s: &str) -> Option<&mut Self> {
        if s.len() > u32::MAX as usize { return None; }
        Some(self.string(s))
    }
    /// `try_bytes32` with a caller cap (writer mirror of
    /// `Reader::bytes32_bounded`): an over-cap body is refused
    /// whole (`None`, buffer unchanged) instead of being
    /// clamped by `bytes32` into a shorter valid-looking blob.
    /// Cap is checked before any byte is written.
    pub fn try_bytes32_bounded(&mut self, b: &[u8], max: usize)
        -> Option<&mut Self>
    {
        if b.len() > max { return None; }
        self.try_bytes32(b)
    }
    /// `try_framed` with a caller cap; see `try_bytes32_bounded`.
    /// Batch builders cap at the group/packet limit so one
    /// oversized packet is dropped whole, never split into a
    /// valid prefix + orphan tail (see `try_framed`).
    pub fn try_framed_bounded(&mut self, packet: &[u8], max: usize)
        -> Option<&mut Self>
    {
        if packet.len() > max { return None; }
        self.try_framed(packet)
    }
    /// `try_string` with a caller cap (writer mirror of
    /// `Reader::string_bounded`): over-cap names/ids/JSON are
    /// refused whole, never truncated into a different value.
    pub fn try_string_bounded(&mut self, s: &str, max: usize)
        -> Option<&mut Self>
    {
        if s.len() > max { return None; }
        self.try_string(s)
    }
    /// Allowed-set `try_string` (wave24) for enum
    /// string fields: `None` (nothing written) unless
    /// `s` is listed exactly — no case folding, no
    /// prefix match, so `"North"` / `"northh"` refuse
    /// instead of emitting a value no reader-side
    /// enum contains. Empty set refuses everything;
    /// duplicate entries are harmless. A listed
    /// value past u32::MAX still refuses (the set
    /// narrows `try_string`, never widens it).
    /// Listed in-range bytes identical to `string`.
    pub fn try_string_one_of(
        &mut self, s: &str, allowed: &[&str],
    ) -> Option<&mut Self> {
        if !allowed.contains(&s) { return None; }
        self.try_string(s)
    }
    /// Allowed-set `try_bytes32` (wave32) for blob
    /// fields that may only hold a known payload
    /// set: `None` (nothing written) unless the
    /// body is listed exactly -- a body that is a
    /// prefix of, or has as a prefix, a listed
    /// body still refuses, and the empty body
    /// admits only when listed. Empty set refuses
    /// everything; duplicates are harmless. A
    /// listed body past u32::MAX still refuses
    /// (the set narrows `try_bytes32`, never
    /// widens it). Listed bytes identical to
    /// `bytes32`.
    pub fn try_bytes32_one_of(
        &mut self, b: &[u8], allowed: &[&[u8]],
    ) -> Option<&mut Self> {
        if !allowed.contains(&b) { return None; }
        self.try_bytes32(b)
    }
    /// Allowed-set `try_framed`; see
    /// `try_bytes32_one_of`. Same wire bytes, the
    /// separate name keeps batch framing and blob
    /// fields greppable apart, as `framed` does.
    pub fn try_framed_one_of(
        &mut self, packet: &[u8], allowed: &[&[u8]],
    ) -> Option<&mut Self> {
        if !allowed.contains(&packet) { return None; }
        self.try_framed(packet)
    }
    /// Allowed-set fixed-width raw `bytes`
    /// (wave34) for a magic/sentinel field that
    /// may only hold a known value: `None`
    /// (nothing written) unless `b` is listed
    /// exactly -- a prefix of, or extension of,
    /// a listed entry still refuses, and the
    /// empty value admits only when listed.
    /// Empty set refuses everything; duplicates
    /// are harmless. Listed bytes identical to
    /// plain `bytes` (raw, no length prefix;
    /// see `try_bytes32_one_of` for that wire).
    pub fn try_bytes_one_of(
        &mut self, b: &[u8], allowed: &[&[u8]],
    ) -> Option<&mut Self> {
        if !allowed.contains(&b) { return None; }
        Some(self.bytes(b))
    }
    /// `try_count32` with a caller cap (writer mirror of
    /// `Reader::count32_bounded`, the one bounded reader
    /// that had no bounded writer): a count past `max` is
    /// refused whole (`None`, buffer unchanged) instead of
    /// emitting a prefix the bounded reader would reject —
    /// writer and reader caps must agree or the packet is
    /// dead on arrival.
    pub fn try_count32_bounded(&mut self, n: usize, max: usize)
        -> Option<&mut Self>
    {
        if n > max { return None; }
        self.try_count32(n)
    }
    /// Allowed-set `count32` writer (wave30): `None`
    /// (nothing written) unless `n` is listed exactly
    /// -- a caller cap cannot express a sparse count
    /// set ("0, 1, 4 but not 2/3"), so the hole
    /// count used to emit cleanly and size a loop
    /// the field can never legitimately hold. Empty
    /// set refuses everything; duplicates are
    /// harmless; a listed count past u32::MAX still
    /// refuses (the set never widens the wire).
    /// Listed bytes identical to `count32`.
    pub fn try_count32_one_of(&mut self, n: usize, allowed: &[usize])
        -> Option<&mut Self>
    {
        if !allowed.contains(&n) { return None; }
        self.try_count32(n)
    }
    /// Range-bounded `varint32` writer (wave10): a value
    /// outside `min..=max` is refused whole (`None`, buffer
    /// unchanged), never clamped into a different enum/range
    /// value the way the saturating adapters clamp width.
    /// Empty range (`min > max`) refuses everything.
    pub fn try_varint32_bounded(&mut self, n: i32, min: i32, max: i32)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        Some(self.varint32(n))
    }
    /// Range-bounded `try_varint32_wide`: range and i32
    /// width are both checked before any byte is written,
    /// so an out-of-range i64 enum held by a migrating
    /// caller cannot emit a saturated alias. Bounds may
    /// themselves exceed i32; the width check still applies.
    pub fn try_varint32_wide_bounded(&mut self, n: i64, min: i64, max: i64)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        self.try_varint32_wide(n)
    }
    /// Range-bounded `varuint32` writer; see
    /// `try_varint32_bounded`.
    pub fn try_varuint32_bounded(&mut self, n: u32, min: u32, max: u32)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        Some(self.varuint32(n))
    }
    /// Range-bounded `try_varuint32_wide`; see
    /// `try_varint32_wide_bounded`.
    pub fn try_varuint32_wide_bounded(&mut self, n: u64, min: u64, max: u64)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        self.try_varuint32_wide(n)
    }
    /// Range-bounded genuine-64 `varint64` writer (wave14):
    /// class-A fields with a real range (e.g. time-of-day)
    /// had only the 32-bit bounded writers, so bounding one
    /// meant narrowing it — exactly what class A forbids.
    /// Out of range (or empty range) refuses whole.
    pub fn try_varint64_bounded(&mut self, n: i64, min: i64, max: i64)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        Some(self.varint64(n))
    }
    /// Range-bounded genuine-64 `varuint64` writer; see
    /// `try_varint64_bounded`.
    pub fn try_varuint64_bounded(&mut self, n: u64, min: u64, max: u64)
        -> Option<&mut Self>
    {
        if n < min || n > max { return None; }
        Some(self.varuint64(n))
    }
    /// Allowed-set `varint32` writer (wave25) for
    /// sparse enum fields: `None` (nothing written)
    /// unless `n` is listed exactly — a range bound
    /// cannot express "0, 1, 3 but not 2", so the
    /// hole value used to emit cleanly. Empty set
    /// refuses everything; duplicates are harmless.
    /// Listed bytes identical to `varint32`.
    pub fn try_varint32_one_of(&mut self, n: i32, allowed: &[i32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&n) { return None; }
        Some(self.varint32(n))
    }
    /// Allowed-set `varuint32` writer; see
    /// `try_varint32_one_of`.
    pub fn try_varuint32_one_of(&mut self, n: u32, allowed: &[u32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&n) { return None; }
        Some(self.varuint32(n))
    }
    /// Allowed-set `try_varint32_wide`: membership
    /// and i32 width both checked before any byte
    /// is written, so a listed i64 past i32 still
    /// refuses instead of saturating into a listed
    /// alias. The set never widens the wire.
    pub fn try_varint32_wide_one_of(
        &mut self, n: i64, allowed: &[i64],
    ) -> Option<&mut Self> {
        if !allowed.contains(&n) { return None; }
        self.try_varint32_wide(n)
    }
    /// Allowed-set `try_varuint32_wide`; see
    /// `try_varint32_wide_one_of`.
    pub fn try_varuint32_wide_one_of(
        &mut self, n: u64, allowed: &[u64],
    ) -> Option<&mut Self> {
        if !allowed.contains(&n) { return None; }
        self.try_varuint32_wide(n)
    }
    /// Allowed-set genuine-64 `varint64` writer:
    /// class-A sparse enums keep their 64-bit width
    /// (bounding one must not mean narrowing it).
    pub fn try_varint64_one_of(&mut self, n: i64, allowed: &[i64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&n) { return None; }
        Some(self.varint64(n))
    }
    /// Allowed-set genuine-64 `varuint64` writer;
    /// see `try_varint64_one_of`.
    pub fn try_varuint64_one_of(&mut self, n: u64, allowed: &[u64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&n) { return None; }
        Some(self.varuint64(n))
    }
    pub fn le16(&mut self, v: u16) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei16(&mut self, v: i16) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn le32(&mut self, v: u32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei32(&mut self, v: i32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn le64(&mut self, v: u64) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei64(&mut self, v: i64) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lef32(&mut self, v: f32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lef64(&mut self, v: f64) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn be16(&mut self, v: u16) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn bei16(&mut self, v: i16) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn be32(&mut self, v: u32) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn bei32(&mut self, v: i32) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn be64(&mut self, v: u64) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn bei64(&mut self, v: i64) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    /// Big-endian f32 (wave17): the float counterpart the
    /// `be*` int family lacked (big-endian NBT float tag);
    /// bit-exact like `lef32`, NaN payloads included.
    pub fn bef32(&mut self, v: f32) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    /// Big-endian f64 (big-endian NBT double tag); see `bef32`.
    pub fn bef64(&mut self, v: f64) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn uuid(&mut self, u: &[u8; 16]) -> &mut Self {
        // Wave40 speed: one stack-built 16-byte extend
        // instead of a capacity-checked extend per
        // 8-byte half (same single-transfer treatment
        // wave39 gave vec2/vec3). Wire bytes unchanged:
        // each half still byte-reversed.
        let mut b = [0u8; 16];
        b[0..8].copy_from_slice(&u[0..8]);
        b[8..16].copy_from_slice(&u[8..16]);
        b[0..8].reverse();
        b[8..16].reverse();
        self.bytes(&b)
    }
    /// Allowed-set `uuid` writer (wave31): `None`
    /// (nothing written) unless the identity is
    /// listed exactly -- a lane that may only emit
    /// a known identity set (operator/allowlist,
    /// the session's own player) used to emit any
    /// UUID cleanly. Membership is on the logical
    /// UUID, not the byte-reversed wire halves.
    /// Empty set refuses everything, the nil UUID
    /// included unless listed; duplicates are
    /// harmless; listed bytes identical to `uuid`.
    pub fn try_uuid_one_of(
        &mut self, u: &[u8; 16], allowed: &[[u8; 16]],
    ) -> Option<&mut Self> {
        if !allowed.contains(u) { return None; }
        Some(self.uuid(u))
    }
    /// Wave40 speed: three Varuint32 components encoded
    /// into one stack buffer (max 5 bytes each) and
    /// appended in a single extend, instead of three
    /// capacity-checked push/extend transfers -- a
    /// position is written for nearly every block/entity
    /// packet. Bytes are exactly the three sequential
    /// `varuint32` encodings, in order.
    fn varuint32_triple(&mut self, a: u32, b: u32, c: u32)
        -> &mut Self
    {
        // Speed: the common position shapes get a
        // fixed-size extend (fixed stores, no loop,
        // no variable-length slice) instead of the
        // generic loop below -- all-1-byte (near
        // origin), 2+1+2 (`block_pos` with |x|,|z|
        // in 64..8192 and y in 0..128), and 2+2+2
        // (`signed_block_pos` at the same scale,
        // y zigzagged). One gate compare sends
        // every wider shape (3+-byte components,
        // negative-y `block_pos` bit pattern) to
        // the loop unchanged, so those pay a
        // single test. Bytes are exactly the
        // sequential `varuint32` encodings either
        // way; the second byte needs no mask, the
        // gate already caps it below 0x80.
        if (a | b | c) < 0x4000 {
            if (a | b | c) < 0x80 {
                return self.bytes(
                    &[a as u8, b as u8, c as u8]);
            }
            if a >= 0x80 && c >= 0x80 {
                if b < 0x80 {
                    return self.bytes(&[
                        (a as u8 & 0x7F) | 0x80,
                        (a >> 7) as u8,
                        b as u8,
                        (c as u8 & 0x7F) | 0x80,
                        (c >> 7) as u8,
                    ]);
                }
                return self.bytes(&[
                    (a as u8 & 0x7F) | 0x80,
                    (a >> 7) as u8,
                    (b as u8 & 0x7F) | 0x80,
                    (b >> 7) as u8,
                    (c as u8 & 0x7F) | 0x80,
                    (c >> 7) as u8,
                ]);
            }
        }
        let mut buf = [0u8; 15];
        let mut len = 0usize;
        for mut n in [a, b, c] {
            loop {
                let byte = (n & 0x7F) as u8;
                n >>= 7;
                if n == 0 {
                    buf[len] = byte;
                    len += 1;
                    break;
                }
                buf[len] = byte | 0x80;
                len += 1;
            }
        }
        self.bytes(&buf[..len])
    }
    /// UBlockPos: Varint32 x, Varuint32 y (negative y as its u32
    /// bit pattern), Varint32 z. This is the form most 766
    /// packets use; see `signed_block_pos` for plain BlockPos.
    pub fn block_pos(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
        self.varuint32_triple(zigzag32(x), y as u32, zigzag32(z))
    }
    /// BlockPos: three Varint32s (signed y).
    pub fn signed_block_pos(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
        self.varuint32_triple(
            zigzag32(x), zigzag32(y), zigzag32(z))
    }
    /// `block_pos` for callers holding i64 coordinates (class F):
    /// in-range bytes identical; out-of-range saturates per
    /// component like `varint32_wide` (debug-asserts), never wraps
    /// into an aliased block. Negative y keeps its u32 pattern.
    pub fn block_pos_wide(&mut self, x: i64, y: i64, z: i64) -> &mut Self {
        // Same debug-asserts (order and messages) and
        // per-component saturation as the chained
        // `varint32_wide` form, then one single-transfer
        // `block_pos` (wave40).
        debug_assert!(i32::try_from(x).is_ok(), "varint32_wide out of range: {x}");
        debug_assert!(i32::try_from(y).is_ok(), "block_pos_wide y out of range: {y}");
        debug_assert!(i32::try_from(z).is_ok(), "varint32_wide out of range: {z}");
        self.block_pos(
            x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            y.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            z.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        )
    }
    /// `signed_block_pos` for i64 coordinates; see `block_pos_wide`.
    pub fn signed_block_pos_wide(&mut self, x: i64, y: i64, z: i64) -> &mut Self {
        debug_assert!(i32::try_from(x).is_ok(), "varint32_wide out of range: {x}");
        debug_assert!(i32::try_from(y).is_ok(), "varint32_wide out of range: {y}");
        debug_assert!(i32::try_from(z).is_ok(), "varint32_wide out of range: {z}");
        self.signed_block_pos(
            x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            y.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            z.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        )
    }
    /// Checked `block_pos_wide` for unvalidated coordinates.
    /// All three components are validated *before* any byte is
    /// written: chaining three `try_varint32_wide` calls would
    /// leave a half-written position in the buffer on failure,
    /// desyncing every field after it. `None` = buffer
    /// unchanged; in-range bytes identical to `block_pos_wide`.
    pub fn try_block_pos_wide(&mut self, x: i64, y: i64, z: i64)
        -> Option<&mut Self>
    {
        let (x, y, z) = (i32::try_from(x).ok()?,
                         i32::try_from(y).ok()?,
                         i32::try_from(z).ok()?);
        Some(self.block_pos(x, y, z))
    }
    /// Checked `signed_block_pos_wide`; see `try_block_pos_wide`.
    pub fn try_signed_block_pos_wide(&mut self, x: i64, y: i64, z: i64)
        -> Option<&mut Self>
    {
        let (x, y, z) = (i32::try_from(x).ok()?,
                         i32::try_from(y).ok()?,
                         i32::try_from(z).ok()?);
        Some(self.signed_block_pos(x, y, z))
    }
    /// Range-bounded `block_pos` writer (wave15): a
    /// coordinate outside the per-component `min..=max`
    /// box is refused whole (`None`, buffer unchanged),
    /// never saturated/clamped into an aliased in-world
    /// block. All three components are checked before any
    /// byte is written. Empty component range refuses all.
    pub fn try_block_pos_bounded(
        &mut self, x: i32, y: i32, z: i32,
        min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<&mut Self> {
        if !pos_in_range((x, y, z), min, max) { return None; }
        Some(self.block_pos(x, y, z))
    }
    /// Range-bounded `signed_block_pos` writer; see
    /// `try_block_pos_bounded` (only the y encoding
    /// differs, the range contract is identical).
    pub fn try_signed_block_pos_bounded(
        &mut self, x: i32, y: i32, z: i32,
        min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<&mut Self> {
        if !pos_in_range((x, y, z), min, max) { return None; }
        Some(self.signed_block_pos(x, y, z))
    }
    /// Range-bounded `try_block_pos_wide`: the i64 box
    /// and the i32 wire fit are both checked before any
    /// byte is written, so a wide range cannot smuggle a
    /// >i32 coordinate into a saturated alias.
    pub fn try_block_pos_wide_bounded(
        &mut self, x: i64, y: i64, z: i64,
        min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<&mut Self> {
        if !pos_in_range((x, y, z), min, max) { return None; }
        self.try_block_pos_wide(x, y, z)
    }
    /// Range-bounded `try_signed_block_pos_wide`; see
    /// `try_block_pos_wide_bounded`.
    pub fn try_signed_block_pos_wide_bounded(
        &mut self, x: i64, y: i64, z: i64,
        min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<&mut Self> {
        if !pos_in_range((x, y, z), min, max) { return None; }
        self.try_signed_block_pos_wide(x, y, z)
    }
    /// Allowed-set `block_pos` writer (wave27): the
    /// wave15 range box cannot express a sparse
    /// anchor set, so an in-box hole triple used to
    /// emit cleanly through `try_block_pos_bounded`.
    /// `None` (nothing written) unless the exact
    /// `(x, y, z)` triple is listed -- components
    /// listed in other triples do not combine.
    /// Empty set refuses everything, duplicates are
    /// harmless, listed bytes identical to
    /// `block_pos`.
    pub fn try_block_pos_one_of(
        &mut self, x: i32, y: i32, z: i32,
        allowed: &[(i32, i32, i32)],
    ) -> Option<&mut Self> {
        if !allowed.contains(&(x, y, z)) { return None; }
        Some(self.block_pos(x, y, z))
    }
    /// Allowed-set `signed_block_pos` writer; see
    /// `try_block_pos_one_of` (only the y encoding
    /// differs, the membership contract is
    /// identical).
    pub fn try_signed_block_pos_one_of(
        &mut self, x: i32, y: i32, z: i32,
        allowed: &[(i32, i32, i32)],
    ) -> Option<&mut Self> {
        if !allowed.contains(&(x, y, z)) { return None; }
        Some(self.signed_block_pos(x, y, z))
    }
    /// Allowed-set `try_block_pos_wide`: membership
    /// and the i32 wire fit are both checked before
    /// any byte is written, so a listed triple past
    /// the i32 width still refuses -- the set
    /// narrows the checked writer, never widens
    /// the wire into a saturated alias.
    pub fn try_block_pos_wide_one_of(
        &mut self, x: i64, y: i64, z: i64,
        allowed: &[(i64, i64, i64)],
    ) -> Option<&mut Self> {
        if !allowed.contains(&(x, y, z)) { return None; }
        self.try_block_pos_wide(x, y, z)
    }
    /// Allowed-set `try_signed_block_pos_wide`; see
    /// `try_block_pos_wide_one_of`.
    pub fn try_signed_block_pos_wide_one_of(
        &mut self, x: i64, y: i64, z: i64,
        allowed: &[(i64, i64, i64)],
    ) -> Option<&mut Self> {
        if !allowed.contains(&(x, y, z)) { return None; }
        self.try_signed_block_pos_wide(x, y, z)
    }
    /// Vec2: two little-endian f32 (e.g. vehicle rotation).
    /// Wave39 speed: one stack-built 8/12-byte extend instead
    /// of a capacity-checked `extend_from_slice` per component
    /// -- vec3 is written for position+velocity of every entity
    /// in movement packets. Bytes are bit-exactly unchanged
    /// (NaN payloads and -0.0 included, as `lef32` was).
    pub fn vec2(&mut self, x: f32, y: f32) -> &mut Self {
        let mut b = [0u8; 8];
        b[0..4].copy_from_slice(&x.to_le_bytes());
        b[4..8].copy_from_slice(&y.to_le_bytes());
        self.bytes(&b)
    }
    pub fn vec3(&mut self, x: f32, y: f32, z: f32) -> &mut Self {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(&x.to_le_bytes());
        b[4..8].copy_from_slice(&y.to_le_bytes());
        b[8..12].copy_from_slice(&z.to_le_bytes());
        self.bytes(&b)
    }
    /// Checked finite-only `lef32` (wave11): NaN/inf refused
    /// whole (`None`, buffer unchanged) for position/rotation
    /// fields where a non-finite value is never a real
    /// coordinate and would poison downstream math. The
    /// plain `lef32` keeps its bit-exact contract.
    pub fn try_lef32_finite(&mut self, v: f32) -> Option<&mut Self> {
        if !v.is_finite() { return None; }
        Some(self.lef32(v))
    }
    /// Checked finite-only `lef64`; see `try_lef32_finite`.
    pub fn try_lef64_finite(&mut self, v: f64) -> Option<&mut Self> {
        if !v.is_finite() { return None; }
        Some(self.lef64(v))
    }
    /// Checked finite-only `bef32` (wave17); see
    /// `try_lef32_finite`. Buffer unchanged on refusal.
    pub fn try_bef32_finite(&mut self, v: f32) -> Option<&mut Self> {
        if !v.is_finite() { return None; }
        Some(self.bef32(v))
    }
    /// Checked finite-only `bef64`; see `try_bef32_finite`.
    pub fn try_bef64_finite(&mut self, v: f64) -> Option<&mut Self> {
        if !v.is_finite() { return None; }
        Some(self.bef64(v))
    }
    /// Checked finite-only `vec2`: both components are
    /// validated before any byte is written, so a non-finite
    /// y cannot leave a half-written vector in the buffer.
    pub fn try_vec2_finite(&mut self, x: f32, y: f32)
        -> Option<&mut Self>
    {
        if !x.is_finite() || !y.is_finite() { return None; }
        Some(self.vec2(x, y))
    }
    /// Checked finite-only `vec3`; see `try_vec2_finite`.
    pub fn try_vec3_finite(&mut self, x: f32, y: f32, z: f32)
        -> Option<&mut Self>
    {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return None;
        }
        Some(self.vec3(x, y, z))
    }
    /// Finite + range-bounded `lef32` writer (wave18):
    /// a non-finite value/bound or a value outside
    /// `min..=max` is refused whole (`None`, buffer
    /// unchanged), never clamped into an in-box alias.
    /// In-range bytes identical to `lef32`.
    pub fn try_lef32_finite_bounded(
        &mut self, v: f32, min: f32, max: f32,
    ) -> Option<&mut Self> {
        if !f32_in_range(v, min, max) { return None; }
        Some(self.lef32(v))
    }
    /// Finite + range-bounded `lef64` writer; see
    /// `try_lef32_finite_bounded`.
    pub fn try_lef64_finite_bounded(
        &mut self, v: f64, min: f64, max: f64,
    ) -> Option<&mut Self> {
        if !f64_in_range(v, min, max) { return None; }
        Some(self.lef64(v))
    }
    /// Finite + range-bounded `bef32` writer; see
    /// `try_lef32_finite_bounded`.
    pub fn try_bef32_finite_bounded(
        &mut self, v: f32, min: f32, max: f32,
    ) -> Option<&mut Self> {
        if !f32_in_range(v, min, max) { return None; }
        Some(self.bef32(v))
    }
    /// Finite + range-bounded `bef64` writer; see
    /// `try_lef32_finite_bounded`.
    pub fn try_bef64_finite_bounded(
        &mut self, v: f64, min: f64, max: f64,
    ) -> Option<&mut Self> {
        if !f64_in_range(v, min, max) { return None; }
        Some(self.bef64(v))
    }
    /// Finite + per-component range-bounded `vec2`
    /// writer: both components are validated before
    /// any byte is written, so an out-of-box y cannot
    /// leave a half-written vector in the buffer.
    pub fn try_vec2_finite_bounded(
        &mut self, x: f32, y: f32,
        min: (f32, f32), max: (f32, f32),
    ) -> Option<&mut Self> {
        if !f32_in_range(x, min.0, max.0)
            || !f32_in_range(y, min.1, max.1)
        {
            return None;
        }
        Some(self.vec2(x, y))
    }
    /// Finite + per-component range-bounded `vec3`
    /// writer (float entity/player position box); see
    /// `try_vec2_finite_bounded`.
    pub fn try_vec3_finite_bounded(
        &mut self, x: f32, y: f32, z: f32,
        min: (f32, f32, f32), max: (f32, f32, f32),
    ) -> Option<&mut Self> {
        if !f32_in_range(x, min.0, max.0)
            || !f32_in_range(y, min.1, max.1)
            || !f32_in_range(z, min.2, max.2)
        {
            return None;
        }
        Some(self.vec3(x, y, z))
    }
    /// Allowed-set float writers (wave28): the
    /// wave18 finite range box cannot express a
    /// sparse float enum ("0, 1, 3 but not 2"), so
    /// the hole value of a scale/rotation-step field
    /// used to emit cleanly through
    /// `try_*_finite_bounded`. `None` (nothing
    /// written) unless `v` is listed bit-exactly
    /// (see `f32_one_of`: `0.0` does not admit
    /// `-0.0`, a listed NaN admits only its own
    /// payload); empty set refuses everything,
    /// duplicates are harmless, and listed bytes
    /// are identical to the plain writer. No sizing
    /// mirror: the width is constant.
    pub fn try_lef32_one_of(&mut self, v: f32, allowed: &[f32])
        -> Option<&mut Self>
    {
        if !f32_one_of(v, allowed) { return None; }
        Some(self.lef32(v))
    }
    /// Allowed-set `lef64` writer; see
    /// `try_lef32_one_of`.
    pub fn try_lef64_one_of(&mut self, v: f64, allowed: &[f64])
        -> Option<&mut Self>
    {
        if !f64_one_of(v, allowed) { return None; }
        Some(self.lef64(v))
    }
    /// Allowed-set `bef32` writer; see
    /// `try_lef32_one_of`.
    pub fn try_bef32_one_of(&mut self, v: f32, allowed: &[f32])
        -> Option<&mut Self>
    {
        if !f32_one_of(v, allowed) { return None; }
        Some(self.bef32(v))
    }
    /// Allowed-set `bef64` writer; see
    /// `try_lef32_one_of`.
    pub fn try_bef64_one_of(&mut self, v: f64, allowed: &[f64])
        -> Option<&mut Self>
    {
        if !f64_one_of(v, allowed) { return None; }
        Some(self.bef64(v))
    }
    /// Finite + allowed-set `lef32` writer (wave28,
    /// composing wave11 with wave28): a listed
    /// NaN/inf still refuses, so the set cannot
    /// smuggle a non-finite coordinate back in.
    /// Buffer unchanged on refusal.
    pub fn try_lef32_finite_one_of(
        &mut self, v: f32, allowed: &[f32],
    ) -> Option<&mut Self> {
        if !v.is_finite() || !f32_one_of(v, allowed) {
            return None;
        }
        Some(self.lef32(v))
    }
    /// Finite + allowed-set `lef64` writer; see
    /// `try_lef32_finite_one_of`.
    pub fn try_lef64_finite_one_of(
        &mut self, v: f64, allowed: &[f64],
    ) -> Option<&mut Self> {
        if !v.is_finite() || !f64_one_of(v, allowed) {
            return None;
        }
        Some(self.lef64(v))
    }
    /// Finite + allowed-set `bef32` writer; see
    /// `try_lef32_finite_one_of`.
    pub fn try_bef32_finite_one_of(
        &mut self, v: f32, allowed: &[f32],
    ) -> Option<&mut Self> {
        if !v.is_finite() || !f32_one_of(v, allowed) {
            return None;
        }
        Some(self.bef32(v))
    }
    /// Finite + allowed-set `bef64` writer; see
    /// `try_lef32_finite_one_of`.
    pub fn try_bef64_finite_one_of(
        &mut self, v: f64, allowed: &[f64],
    ) -> Option<&mut Self> {
        if !v.is_finite() || !f64_one_of(v, allowed) {
            return None;
        }
        Some(self.bef64(v))
    }
    /// Allowed-set `vec2` writer (wave28): the
    /// whole tuple must be listed bit-exactly; a
    /// tuple whose components are each listed in
    /// some other tuple still refuses, and nothing
    /// is written on refusal.
    pub fn try_vec2_one_of(
        &mut self, x: f32, y: f32, allowed: &[(f32, f32)],
    ) -> Option<&mut Self> {
        if !vec2_one_of((x, y), allowed) { return None; }
        Some(self.vec2(x, y))
    }
    /// Allowed-set `vec3` writer; see
    /// `try_vec2_one_of`.
    pub fn try_vec3_one_of(
        &mut self, x: f32, y: f32, z: f32,
        allowed: &[(f32, f32, f32)],
    ) -> Option<&mut Self> {
        if !vec3_one_of((x, y, z), allowed) { return None; }
        Some(self.vec3(x, y, z))
    }
    /// Finite + allowed-set `vec2` writer: a listed
    /// tuple with a NaN/inf component still refuses
    /// whole, before any byte is written.
    pub fn try_vec2_finite_one_of(
        &mut self, x: f32, y: f32, allowed: &[(f32, f32)],
    ) -> Option<&mut Self> {
        if !x.is_finite() || !y.is_finite()
            || !vec2_one_of((x, y), allowed)
        {
            return None;
        }
        Some(self.vec2(x, y))
    }
    /// Finite + allowed-set `vec3` writer; see
    /// `try_vec2_finite_one_of`.
    pub fn try_vec3_finite_one_of(
        &mut self, x: f32, y: f32, z: f32,
        allowed: &[(f32, f32, f32)],
    ) -> Option<&mut Self> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite()
            || !vec3_one_of((x, y, z), allowed)
        {
            return None;
        }
        Some(self.vec3(x, y, z))
    }
    /// Range-bounded fixed-width writers (wave19):
    /// varint scalars (wave10/14), positions (wave15)
    /// and floats (wave18) all got an atomic range
    /// box, but a fixed-width enum/range field
    /// (`lei32` dimension/gamemode, `le16` slot/count,
    /// big-endian NBT short/int/long) still had to be
    /// written plain and validated by hand, so an
    /// out-of-range value was emitted before any check
    /// could refuse it. An out-of-range value or an
    /// empty range (`min > max`) writes nothing and
    /// returns `None`; in-range bytes are identical to
    /// the plain writer. No sizing mirror: the width
    /// is constant, unlike the varint forms.
    pub fn try_u8_bounded(&mut self, v: u8, min: u8, max: u8)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.u8(v))
    }
    /// Range-bounded `i8` writer; see `try_u8_bounded`.
    pub fn try_i8_bounded(&mut self, v: i8, min: i8, max: i8)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.i8(v))
    }
    /// Range-bounded `le16` writer; see `try_u8_bounded`.
    pub fn try_le16_bounded(&mut self, v: u16, min: u16, max: u16)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.le16(v))
    }
    /// Range-bounded `lei16` writer; see `try_u8_bounded`.
    pub fn try_lei16_bounded(&mut self, v: i16, min: i16, max: i16)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.lei16(v))
    }
    /// Range-bounded `le32` writer; see `try_u8_bounded`.
    pub fn try_le32_bounded(&mut self, v: u32, min: u32, max: u32)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.le32(v))
    }
    /// Range-bounded `lei32` writer; see `try_u8_bounded`.
    pub fn try_lei32_bounded(&mut self, v: i32, min: i32, max: i32)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.lei32(v))
    }
    /// Range-bounded `le64` writer; see `try_u8_bounded`.
    pub fn try_le64_bounded(&mut self, v: u64, min: u64, max: u64)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.le64(v))
    }
    /// Range-bounded `lei64` writer; see `try_u8_bounded`.
    pub fn try_lei64_bounded(&mut self, v: i64, min: i64, max: i64)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.lei64(v))
    }
    /// Range-bounded `be16` writer; see `try_u8_bounded`.
    pub fn try_be16_bounded(&mut self, v: u16, min: u16, max: u16)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.be16(v))
    }
    /// Range-bounded `bei16` writer; see `try_u8_bounded`.
    pub fn try_bei16_bounded(&mut self, v: i16, min: i16, max: i16)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.bei16(v))
    }
    /// Range-bounded `be32` writer; see `try_u8_bounded`.
    pub fn try_be32_bounded(&mut self, v: u32, min: u32, max: u32)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.be32(v))
    }
    /// Range-bounded `bei32` writer; see `try_u8_bounded`.
    pub fn try_bei32_bounded(&mut self, v: i32, min: i32, max: i32)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.bei32(v))
    }
    /// Range-bounded `be64` writer; see `try_u8_bounded`.
    pub fn try_be64_bounded(&mut self, v: u64, min: u64, max: u64)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.be64(v))
    }
    /// Range-bounded `bei64` writer; see `try_u8_bounded`.
    pub fn try_bei64_bounded(&mut self, v: i64, min: i64, max: i64)
        -> Option<&mut Self>
    {
        if v < min || v > max { return None; }
        Some(self.bei64(v))
    }
    /// Allowed-set fixed-width writers (wave26):
    /// the wave19 range box cannot express a sparse
    /// enum ("0, 1, 3 but not 2"), so the hole value
    /// of a fixed-width mode/gamemode/tag field used
    /// to emit cleanly through `try_*_bounded`.
    /// `None` (nothing written) unless `v` is listed
    /// exactly; empty set refuses everything,
    /// duplicates are harmless, and listed bytes are
    /// identical to the plain writer. No sizing
    /// mirror: the width is constant.
    pub fn try_u8_one_of(&mut self, v: u8, allowed: &[u8])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.u8(v))
    }
    /// Allowed-set `i8` writer; see `try_u8_one_of`.
    pub fn try_i8_one_of(&mut self, v: i8, allowed: &[i8])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.i8(v))
    }
    /// Allowed-set `le16` writer; see `try_u8_one_of`.
    pub fn try_le16_one_of(&mut self, v: u16, allowed: &[u16])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.le16(v))
    }
    /// Allowed-set `lei16` writer; see `try_u8_one_of`.
    pub fn try_lei16_one_of(&mut self, v: i16, allowed: &[i16])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.lei16(v))
    }
    /// Allowed-set `le32` writer; see `try_u8_one_of`.
    pub fn try_le32_one_of(&mut self, v: u32, allowed: &[u32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.le32(v))
    }
    /// Allowed-set `lei32` writer; see `try_u8_one_of`.
    pub fn try_lei32_one_of(&mut self, v: i32, allowed: &[i32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.lei32(v))
    }
    /// Allowed-set `le64` writer; see `try_u8_one_of`.
    pub fn try_le64_one_of(&mut self, v: u64, allowed: &[u64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.le64(v))
    }
    /// Allowed-set `lei64` writer; see `try_u8_one_of`.
    pub fn try_lei64_one_of(&mut self, v: i64, allowed: &[i64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.lei64(v))
    }
    /// Allowed-set `be16` writer; see `try_u8_one_of`.
    pub fn try_be16_one_of(&mut self, v: u16, allowed: &[u16])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.be16(v))
    }
    /// Allowed-set `bei16` writer; see `try_u8_one_of`.
    pub fn try_bei16_one_of(&mut self, v: i16, allowed: &[i16])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.bei16(v))
    }
    /// Allowed-set `be32` writer; see `try_u8_one_of`.
    pub fn try_be32_one_of(&mut self, v: u32, allowed: &[u32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.be32(v))
    }
    /// Allowed-set `bei32` writer; see `try_u8_one_of`.
    pub fn try_bei32_one_of(&mut self, v: i32, allowed: &[i32])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.bei32(v))
    }
    /// Allowed-set `be64` writer; see `try_u8_one_of`.
    pub fn try_be64_one_of(&mut self, v: u64, allowed: &[u64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.be64(v))
    }
    /// Allowed-set `bei64` writer; see `try_u8_one_of`.
    pub fn try_bei64_one_of(&mut self, v: i64, allowed: &[i64])
        -> Option<&mut Self>
    {
        if !allowed.contains(&v) { return None; }
        Some(self.bei64(v))
    }
    /// Packet header: one Varuint32 = id (bits 0..10) |
    /// sender sub-client (bits 10..12) | target sub-client
    /// (bits 12..14), sub-clients 0 here. Masking the id keeps a
    /// stray pid from leaking into the sub-client bits or past
    /// bit 13 in release builds; every real 766 id is < 0x400,
    /// so bytes for valid callers are unchanged. An out-of-range
    /// pid is a caller bug (it would alias another packet), so
    /// debug builds assert — use `try_packet` for unvalidated ids.
    pub fn packet(&mut self, pid: u64) -> &mut Self {
        debug_assert!(pid <= 0x3FF, "packet id out of range: {pid:#x}");
        self.varuint32((pid & 0x3FF) as u32)
    }
    /// Checked `packet`: writes nothing and returns `None` past
    /// the 10-bit id field, instead of debug-assert/mask.
    /// Buffer is unchanged on failure.
    pub fn try_packet(&mut self, pid: u64) -> Option<&mut Self> {
        if pid > 0x3FF { return None; }
        Some(self.varuint32(pid as u32))
    }
    /// Full packet header with sub-clients (inverse of
    /// `Reader::packet_header`, which previously had no writer
    /// counterpart, so a nonzero sub-client could be read but
    /// never written). Same contract as `packet`: debug-asserts
    /// each field's range, release masks to its bit field.
    pub fn packet_header(&mut self, pid: u64, sender: u8, target: u8)
        -> &mut Self
    {
        debug_assert!(pid <= 0x3FF, "packet id out of range: {pid:#x}");
        debug_assert!(sender <= 0x3, "sender sub-client: {sender}");
        debug_assert!(target <= 0x3, "target sub-client: {target}");
        self.varuint32((pid & 0x3FF) as u32
            | ((sender as u32 & 0x3) << 10)
            | ((target as u32 & 0x3) << 12))
    }
    /// Checked `packet_header`; see `try_packet`.
    pub fn try_packet_header(&mut self, pid: u64, sender: u8, target: u8)
        -> Option<&mut Self>
    {
        if pid > 0x3FF || sender > 0x3 || target > 0x3 { return None; }
        Some(self.packet_header(pid, sender, target))
    }
    /// Allowed-set `packet` (wave29): writes nothing
    /// and returns `None` unless `pid` is listed in
    /// `allowed` (exact id only, empty set refuses
    /// everything); a listed id past the 10-bit field
    /// still refuses, as in `try_packet`. Listed
    /// bytes are identical to `packet`.
    pub fn try_packet_one_of(&mut self, pid: u64, allowed: &[u32])
        -> Option<&mut Self>
    {
        if pid > 0x3FF || !allowed.contains(&(pid as u32)) {
            return None;
        }
        self.try_packet(pid)
    }
    /// Allowed-set `packet_header`; see
    /// `try_packet_one_of`. The sub-clients are
    /// range-checked as in `try_packet_header`,
    /// never set-matched.
    pub fn try_packet_header_one_of(
        &mut self, pid: u64, sender: u8, target: u8,
        allowed: &[u32],
    ) -> Option<&mut Self> {
        if pid > 0x3FF || !allowed.contains(&(pid as u32)) {
            return None;
        }
        self.try_packet_header(pid, sender, target)
    }
    pub fn finish(self) -> Vec<u8> { self.0 }
}

/// BH-lane13: exact LEB128 byte count of `n` (1..=10). Batch
/// grouping used a flat +5 estimate per packet and flushed groups
/// early; exact sizing packs a full 32 KiB group.
pub const fn varuint_len(n: u64) -> usize {
    let bits = 64 - n.leading_zeros() as usize;
    if bits == 0 { 1 } else { bits.div_ceil(7) }
}

/// ZigZag encode an i32 (sign in bit 0). Shared by `Writer::varint32`
/// and sizing code; callers/tests hand-rolling this kept drifting.
pub const fn zigzag32(n: i32) -> u32 {
    ((n as u32) << 1) ^ ((n >> 31) as u32)
}
/// Inverse of `zigzag32`.
pub const fn unzigzag32(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}
/// Exact LEB128 byte count of a Varuint32 (1..=5), for reserve /
/// batch sizing at migrated call sites.
pub const fn varuint32_len(n: u32) -> usize { varuint_len(n as u64) }
/// Exact LEB128 byte count of a Varint32 (1..=5).
pub const fn varint32_len(n: i32) -> usize { varuint_len(zigzag32(n) as u64) }
/// ZigZag encode an i64 (genuinely-64-bit fields, class A).
pub const fn zigzag64(n: i64) -> u64 {
    ((n as u64) << 1) ^ ((n >> 63) as u64)
}
/// Inverse of `zigzag64`.
pub const fn unzigzag64(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}
/// Exact LEB128 byte count of a Varint64 (1..=10).
pub const fn varint64_len(n: i64) -> usize { varuint_len(zigzag64(n)) }
/// Exact LEB128 byte count of a Varuint64 (1..=10); explicit
/// class-A alias of `varuint_len`, so genuine-64 sizing code
/// greps with the fields it sizes.
pub const fn varuint64_len(n: u64) -> usize { varuint_len(n) }
/// Checked sizing for class C: `Some(varint32_len)` in i32 range,
/// `None` out of range — sizing code must not reserve for a value
/// the checked writer would refuse.
pub const fn varint32_wide_len(n: i64) -> Option<usize> {
    if n >= i32::MIN as i64 && n <= i32::MAX as i64 {
        Some(varint32_len(n as i32))
    } else {
        None
    }
}
/// Checked sizing for class D; see `varint32_wide_len`.
pub const fn varuint32_wide_len(n: u64) -> Option<usize> {
    if n <= u32::MAX as u64 {
        Some(varuint32_len(n as u32))
    } else {
        None
    }
}
/// Checked sizing for a `count32` prefix from a `usize`:
/// `None` past u32::MAX, where `try_count32` would refuse —
/// reserve/batch code must size with this, not saturate.
pub const fn count32_len(n: usize) -> Option<usize> {
    if n <= u32::MAX as usize {
        Some(varuint32_len(n as u32))
    } else {
        None
    }
}
/// Checked total size (Varuint32 prefix + body) of a
/// `bytes32`/`framed`/`string` field of body length `n`:
/// `None` past u32::MAX (the checked writers refuse there) or
/// if prefix+body would overflow `usize`. Sizing a batch with
/// the saturating writers' clamped length instead would
/// under-reserve and mis-pack the 32 KiB groups.
pub const fn framed32_len(n: usize) -> Option<usize> {
    // Prefix is at most 5 bytes; guard the add explicitly
    // (32-bit usize: u32::MAX body + prefix overflows).
    if n > u32::MAX as usize || n > usize::MAX - 5 {
        None
    } else {
        Some(varuint32_len(n as u32) + n)
    }
}
/// Checked total size of a `block_pos_wide` (class F):
/// `None` if any component is out of i32 range, matching
/// `try_block_pos_wide` — never size for a saturated alias.
pub const fn block_pos_wide_len(x: i64, y: i64, z: i64) -> Option<usize> {
    // y is Varuint32 of its i32 bit pattern, not zigzag.
    if x < i32::MIN as i64 || x > i32::MAX as i64
        || y < i32::MIN as i64 || y > i32::MAX as i64
        || z < i32::MIN as i64 || z > i32::MAX as i64
    {
        return None;
    }
    Some(varint32_len(x as i32)
        + varuint32_len(y as i32 as u32)
        + varint32_len(z as i32))
}
/// Checked size of a `packet` header: `None` past the 10-bit
/// id field, matching `try_packet` — sizing must not reserve
/// for the masked alias the saturating writer would emit.
pub const fn packet_len(pid: u64) -> Option<usize> {
    if pid > 0x3FF { None } else { Some(varuint32_len(pid as u32)) }
}
/// Checked size of a full `packet_header`; see `packet_len`.
pub const fn packet_header_len(pid: u64, sender: u8, target: u8)
    -> Option<usize>
{
    if pid > 0x3FF || sender > 0x3 || target > 0x3 {
        None
    } else {
        Some(varuint32_len((pid & 0x3FF) as u32
            | ((sender as u32) << 10)
            | ((target as u32) << 12)))
    }
}
/// Checked size of an allowed-set `packet` header
/// (wave29): `None` for an unlisted id or one past
/// the 10-bit field, matching `try_packet_one_of`
/// -- sizing must not reserve for a hole id the
/// writer would refuse.
pub const fn packet_one_of_len(pid: u64, allowed: &[u32])
    -> Option<usize>
{
    if pid > 0x3FF { return None; }
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == pid as u32 {
            return packet_len(pid);
        }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set full
/// `packet_header`; see `packet_one_of_len`.
pub const fn packet_header_one_of_len(
    pid: u64, sender: u8, target: u8, allowed: &[u32],
) -> Option<usize> {
    if pid > 0x3FF { return None; }
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == pid as u32 {
            return packet_header_len(pid, sender, target);
        }
        i += 1;
    }
    None
}
/// Checked total size of a `signed_block_pos_wide`;
/// see `block_pos_wide_len`.
pub const fn signed_block_pos_wide_len(x: i64, y: i64, z: i64)
    -> Option<usize>
{
    match (varint32_wide_len(x), varint32_wide_len(y),
           varint32_wide_len(z)) {
        (Some(a), Some(b), Some(c)) => Some(a + b + c),
        _ => None,
    }
}
/// Checked size of a range-bounded Varint32 (wave10):
/// `None` outside `min..=max` or i32 range, matching
/// `try_varint32_wide_bounded` — sizing must not reserve
/// for a value the bounded writer would refuse.
pub const fn varint32_wide_bounded_len(n: i64, min: i64, max: i64)
    -> Option<usize>
{
    if n < min || n > max { None } else { varint32_wide_len(n) }
}
/// Checked size of a range-bounded Varuint32; see
/// `varint32_wide_bounded_len`.
pub const fn varuint32_wide_bounded_len(n: u64, min: u64, max: u64)
    -> Option<usize>
{
    if n < min || n > max { None } else { varuint32_wide_len(n) }
}

/// Checked size of a range-bounded Varint32 held in i32
/// (non-wide mirror of `varint32_wide_bounded_len`).
pub const fn varint32_bounded_len(n: i32, min: i32, max: i32)
    -> Option<usize>
{
    if n < min || n > max { None } else { Some(varint32_len(n)) }
}
/// Checked size of a range-bounded Varuint32 held in u32.
pub const fn varuint32_bounded_len(n: u32, min: u32, max: u32)
    -> Option<usize>
{
    if n < min || n > max { None } else { Some(varuint32_len(n)) }
}
/// Checked size of a capped `count32` prefix: `None` past
/// `max`, matching `try_count32_bounded` /
/// `Reader::count32_bounded` — sizing must not reserve for
/// a count the bounded writer/reader pair would refuse.
pub const fn count32_bounded_len(n: usize, max: usize)
    -> Option<usize>
{
    if n > max { None } else { count32_len(n) }
}
/// Checked size of an allowed-set `count32` prefix
/// (wave30): `None` unless listed (and within
/// u32::MAX, where `try_count32_one_of` refuses),
/// matching the writer -- sizing must not reserve
/// for a hole count the writer would refuse.
pub const fn count32_one_of_len(n: usize, allowed: &[usize])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return count32_len(n); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set `uuid` (wave31):
/// `Some(16)` only when listed, matching
/// `Writer::try_uuid_one_of` -- sizing must not
/// reserve for an identity the writer would
/// refuse. Constant width, but the membership
/// check is the point, as in `count32_one_of_len`.
pub const fn uuid_one_of_len(
    u: &[u8; 16], allowed: &[[u8; 16]],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        let mut j = 0;
        while j < 16 && allowed[i][j] == u[j] { j += 1; }
        if j == 16 { return Some(16); }
        i += 1;
    }
    None
}
/// Checked total size (Varuint32 prefix + body) of
/// an allowed-set `bytes32`/`framed` field
/// (wave32): `None` for an unlisted body or one
/// past u32::MAX, matching
/// `Writer::try_bytes32_one_of` /
/// `try_framed_one_of` -- sizing must not reserve
/// for a payload the writer would refuse. One
/// sizing name for both writers, as `framed32_len`
/// already serves `bytes32`/`framed`/`string`.
pub const fn framed32_one_of_len(
    b: &[u8], allowed: &[&[u8]],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].len() == b.len() {
            let mut j = 0;
            while j < b.len() && allowed[i][j] == b[j] {
                j += 1;
            }
            if j == b.len() {
                return framed32_len(b.len());
            }
        }
        i += 1;
    }
    None
}
/// Checked total size (Varuint32 prefix + body) of
/// an allowed-set `string` field (wave37): `None`
/// for an unlisted value or one past u32::MAX,
/// matching `Writer::try_string_one_of` -- sizing
/// must not reserve for an enum value the writer
/// would refuse. The `&[&str]` set cannot reuse
/// `framed32_one_of_len` (which takes `&[&[u8]]`),
/// so membership is judged here on the exact
/// bytes, as the writer judges it: no case
/// folding, no prefix match, empty set refuses
/// everything, duplicates are harmless, and a
/// listed empty string sizes as the 1-byte prefix.
pub const fn string_one_of_len(
    s: &str, allowed: &[&str],
) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < allowed.len() {
        let a = allowed[i].as_bytes();
        if a.len() == b.len() {
            let mut j = 0;
            while j < b.len() && a[j] == b[j] {
                j += 1;
            }
            if j == b.len() {
                return framed32_len(b.len());
            }
        }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set `bool`
/// (wave33): `Some(1)` only when listed,
/// matching `Writer::try_bool_one_of` -- sizing
/// must not reserve for a flag value the writer
/// would refuse. Constant width, but the
/// membership check is the point, as in
/// `uuid_one_of_len`.
pub const fn bool_one_of_len(v: bool, allowed: &[bool])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == v { return Some(1); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set fixed-width
/// raw `bytes` field (wave34): `Some(b.len())`
/// only when listed exactly, matching
/// `Writer::try_bytes_one_of` -- sizing must
/// not reserve for a sentinel the writer would
/// refuse. No prefix term, unlike
/// `framed32_one_of_len`: the width is the size.
pub const fn bytes_one_of_len(
    b: &[u8], allowed: &[&[u8]],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].len() == b.len() {
            let mut j = 0;
            while j < b.len() && allowed[i][j] == b[j] {
                j += 1;
            }
            if j == b.len() { return Some(b.len()); }
        }
        i += 1;
    }
    None
}
/// Checked total size of a capped `bytes32`/`framed`/
/// `string` field: `None` past `max`, matching the
/// `try_*_bounded` writers.
pub const fn framed32_bounded_len(n: usize, max: usize)
    -> Option<usize>
{
    if n > max { None } else { framed32_len(n) }
}
/// Checked size of a range-bounded Varint64 (wave14);
/// `None` outside `min..=max`, matching
/// `Writer::try_varint64_bounded`.
pub const fn varint64_bounded_len(n: i64, min: i64, max: i64)
    -> Option<usize>
{
    if n < min || n > max { None } else { Some(varint64_len(n)) }
}
/// Checked size of a range-bounded Varuint64; see
/// `varint64_bounded_len`.
pub const fn varuint64_bounded_len(n: u64, min: u64, max: u64)
    -> Option<usize>
{
    if n < min || n > max { None } else { Some(varuint64_len(n)) }
}
/// Checked size of an allowed-set Varint32 (wave25):
/// `None` unless listed, matching
/// `Writer::try_varint32_one_of` — sizing must not
/// reserve for a hole value the writer would refuse.
pub const fn varint32_one_of_len(n: i32, allowed: &[i32])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return Some(varint32_len(n)); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set Varuint32; see
/// `varint32_one_of_len`.
pub const fn varuint32_one_of_len(n: u32, allowed: &[u32])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return Some(varuint32_len(n)); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set Varint32 held in
/// i64: a listed value past i32 is still `None`,
/// matching `try_varint32_wide_one_of`.
pub const fn varint32_wide_one_of_len(n: i64, allowed: &[i64])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return varint32_wide_len(n); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set Varuint32 held
/// in u64; see `varint32_wide_one_of_len`.
pub const fn varuint32_wide_one_of_len(n: u64, allowed: &[u64])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return varuint32_wide_len(n); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set Varint64;
/// see `varint32_one_of_len`.
pub const fn varint64_one_of_len(n: i64, allowed: &[i64])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return Some(varint64_len(n)); }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set Varuint64;
/// see `varint32_one_of_len`.
pub const fn varuint64_one_of_len(n: u64, allowed: &[u64])
    -> Option<usize>
{
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i] == n { return Some(varuint64_len(n)); }
        i += 1;
    }
    None
}
/// Exact size of a `block_pos` (i32 form; only the wide
/// form had sizing): Varint32 x + Varuint32 y-bit-pattern
/// + Varint32 z.
pub const fn block_pos_len(x: i32, y: i32, z: i32) -> usize {
    varint32_len(x) + varuint32_len(y as u32) + varint32_len(z)
}
/// Exact size of a `signed_block_pos`; see `block_pos_len`.
pub const fn signed_block_pos_len(x: i32, y: i32, z: i32) -> usize {
    varint32_len(x) + varint32_len(y) + varint32_len(z)
}
/// Checked size of a range-bounded `block_pos` (wave15):
/// `None` outside the per-component box (incl. any empty
/// component range), matching `try_block_pos_bounded` —
/// sizing must not reserve for a position the bounded
/// writer would refuse.
pub const fn block_pos_bounded_len(
    x: i32, y: i32, z: i32,
    min: (i32, i32, i32), max: (i32, i32, i32),
) -> Option<usize> {
    if x < min.0 || x > max.0 || y < min.1 || y > max.1
        || z < min.2 || z > max.2
    {
        None
    } else {
        Some(block_pos_len(x, y, z))
    }
}
/// Checked size of a range-bounded `signed_block_pos`;
/// see `block_pos_bounded_len`.
pub const fn signed_block_pos_bounded_len(
    x: i32, y: i32, z: i32,
    min: (i32, i32, i32), max: (i32, i32, i32),
) -> Option<usize> {
    if x < min.0 || x > max.0 || y < min.1 || y > max.1
        || z < min.2 || z > max.2
    {
        None
    } else {
        Some(signed_block_pos_len(x, y, z))
    }
}
/// Checked size of a range-bounded `block_pos_wide`:
/// `None` outside the i64 box or i32 wire fit, matching
/// `try_block_pos_wide_bounded`.
pub const fn block_pos_wide_bounded_len(
    x: i64, y: i64, z: i64,
    min: (i64, i64, i64), max: (i64, i64, i64),
) -> Option<usize> {
    if x < min.0 || x > max.0 || y < min.1 || y > max.1
        || z < min.2 || z > max.2
    {
        None
    } else {
        block_pos_wide_len(x, y, z)
    }
}
/// Checked size of a range-bounded
/// `signed_block_pos_wide`; see `block_pos_wide_bounded_len`.
pub const fn signed_block_pos_wide_bounded_len(
    x: i64, y: i64, z: i64,
    min: (i64, i64, i64), max: (i64, i64, i64),
) -> Option<usize> {
    if x < min.0 || x > max.0 || y < min.1 || y > max.1
        || z < min.2 || z > max.2
    {
        None
    } else {
        signed_block_pos_wide_len(x, y, z)
    }
}
/// Checked size of an allowed-set `block_pos`
/// (wave27): `None` unless the exact triple is
/// listed, matching `Writer::try_block_pos_one_of`
/// -- sizing must not reserve for an in-box hole
/// triple the writer would refuse.
pub const fn block_pos_one_of_len(
    x: i32, y: i32, z: i32, allowed: &[(i32, i32, i32)],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].0 == x && allowed[i].1 == y
            && allowed[i].2 == z
        {
            return Some(block_pos_len(x, y, z));
        }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set
/// `signed_block_pos`; see `block_pos_one_of_len`.
pub const fn signed_block_pos_one_of_len(
    x: i32, y: i32, z: i32, allowed: &[(i32, i32, i32)],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].0 == x && allowed[i].1 == y
            && allowed[i].2 == z
        {
            return Some(signed_block_pos_len(x, y, z));
        }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set `block_pos_wide`:
/// a listed triple past the i32 width is still
/// `None`, matching `try_block_pos_wide_one_of`.
pub const fn block_pos_wide_one_of_len(
    x: i64, y: i64, z: i64, allowed: &[(i64, i64, i64)],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].0 == x && allowed[i].1 == y
            && allowed[i].2 == z
        {
            return block_pos_wide_len(x, y, z);
        }
        i += 1;
    }
    None
}
/// Checked size of an allowed-set
/// `signed_block_pos_wide`; see
/// `block_pos_wide_one_of_len`.
pub const fn signed_block_pos_wide_one_of_len(
    x: i64, y: i64, z: i64, allowed: &[(i64, i64, i64)],
) -> Option<usize> {
    let mut i = 0;
    while i < allowed.len() {
        if allowed[i].0 == x && allowed[i].1 == y
            && allowed[i].2 == z
        {
            return signed_block_pos_wide_len(x, y, z);
        }
        i += 1;
    }
    None
}

pub struct Reader<'a> { pub buf: &'a [u8], pub pos: usize }

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    pub fn remaining(&self) -> usize { self.buf.len().saturating_sub(self.pos) }
    /// True when every byte is consumed exactly — the
    /// trailing-bytes check strict parsers end with
    /// (`remaining() != 0` hand-rolled at each site read
    /// as a length test, not the exact-consumption
    /// assertion it is). Exact, not `remaining() == 0`
    /// (wave15): a cursor left past the buffer end
    /// (public field) is corrupt, not finished, and must
    /// not pass the trailing-bytes check.
    pub fn at_end(&self) -> bool { self.pos == self.buf.len() }
    pub fn u8(&mut self) -> Option<u8> {
        let v = *self.buf.get(self.pos)?; self.pos += 1; Some(v)
    }
    /// Signed Byte; see `Writer::i8`.
    pub fn i8(&mut self) -> Option<i8> { self.u8().map(|v| v as i8) }
    pub fn bool(&mut self) -> Option<bool> { Some(self.u8()? != 0) }
    /// Strict `bool` (wave11): only 0/1 are accepted; any
    /// other byte is rejected atomically (`pos` restored),
    /// so the caller can re-read it leniently for logging.
    /// Opt-in only — `bool` keeps nonzero-is-true tolerance.
    pub fn bool_strict(&mut self) -> Option<bool> {
        match self.buf.get(self.pos) {
            Some(0) => { self.pos += 1; Some(false) }
            Some(1) => { self.pos += 1; Some(true) }
            _ => None,
        }
    }
    /// Allowed-set `bool` (wave33, mirror of
    /// `Writer::try_bool_one_of`): membership is
    /// on the decoded bool with plain tolerance
    /// preserved, so a listed `true` admits any
    /// nonzero wire byte (2, 0xFF) and a listed
    /// `false` admits only 0. An unlisted value
    /// (or empty set, or truncation) refuses
    /// atomically (`pos` unchanged), so the
    /// caller can still re-read it plainly.
    pub fn bool_one_of(&mut self, allowed: &[bool])
        -> Option<bool>
    {
        match self.buf.get(self.pos) {
            Some(&b) if allowed.contains(&(b != 0)) => {
                self.pos += 1;
                Some(b != 0)
            }
            _ => None,
        }
    }
    /// Strict `bool_one_of`: only wire 0/1, and
    /// the decoded value must be listed -- a
    /// nonzero byte past 1 refuses even when
    /// `true` is listed, where `bool_one_of`
    /// admits it. Refusal is atomic. Opt-in
    /// only, as `bool_strict`.
    pub fn bool_strict_one_of(&mut self, allowed: &[bool])
        -> Option<bool>
    {
        match self.buf.get(self.pos) {
            Some(0) if allowed.contains(&false) => {
                self.pos += 1;
                Some(false)
            }
            Some(1) if allowed.contains(&true) => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }
    /// BH-lane13: lookahead without consuming (transport dispatch).
    pub fn peek_u8(&self) -> Option<u8> { self.buf.get(self.pos).copied() }
    /// BH-lane13: skip `n` bytes; false (pos unchanged) on truncation.
    pub fn skip(&mut self, n: usize) -> bool {
        match self.pos.checked_add(n) {
            Some(end) if end <= self.buf.len() => { self.pos = end; true }
            _ => false,
        }
    }
    /// BH-lane13: one length-prefixed packet, zero-copy. The length
    /// is compared against `remaining()` before the `as usize` cast
    /// (hostile prefix truncating on 32-bit), same guard `string`
    /// and the old hand-rolled batch loop each had to remember.
    /// Failure is atomic (`pos` restored, incl. the prefix), like
    /// `skip`/`bytes`: a caller probing a fallback framing must not
    /// silently lose the length prefix of a truncated packet.
    pub fn framed_packet(&mut self) -> Option<&'a [u8]> {
        self.framed_packet_inner(false)
    }
    /// Canonical-only `framed_packet` (wave13): an overlong
    /// (non-minimal) length prefix inside 5 bytes is refused
    /// atomically, where `framed_packet` accepts it for
    /// vanilla tolerance. The caller cannot recover this
    /// check after a plain read (prefix width is gone), so
    /// it has to live in the reader. Opt-in only; must not
    /// replace tolerant batch dispatch without a spec check.
    pub fn framed_packet_canonical(&mut self) -> Option<&'a [u8]> {
        self.framed_packet_inner(true)
    }
    fn framed_packet_inner(&mut self, canonical: bool)
        -> Option<&'a [u8]>
    {
        // Wave44 speed: scan prefix + body over one
        // borrowed tail and commit `pos` once, instead
        // of three layered calls per dispatched packet
        // (`varuint32` re-slicing the tail and writing
        // `pos`, `remaining()` saturating-subtracting,
        // `bytes()` re-checking `pos + n` and re-slicing)
        // plus restore writes on every refusal. This is
        // the dispatch counterpart of wave43's validator
        // walk: validation already proved the batch, so
        // dispatch re-parses every frame through here.
        // Semantics are exactly the layered form's:
        // Varuint32 prefix (at most 5 bytes, 5th byte
        // only bits 28..=31, overlong forms inside
        // 5 bytes accepted unless `canonical`), length
        // compared in u64 before any `as usize` cast
        // (hostile prefix truncating on 32-bit), body
        // must fit the tail, and failure is atomic by
        // construction -- `pos` is written only after
        // prefix and body both parse, including when
        // `pos` was left past the buffer end (public
        // field), which reads as no tail at all.
        let tail: &'a [u8] = self.buf.get(self.pos..)?;
        let b0 = *tail.first()?;
        let (ln, width) = if b0 < 0x80 {
            (b0 as u32, 1usize)
        } else {
            // Wave54 speed: terminal second/third
            // prefix byte returned directly (body
            // 128..2^21 -- the common frame/string
            // sizes), instead of the generic loop's
            // per-byte last-byte check and shift/OR,
            // mirroring wave53's position scan. A
            // missing byte is truncation, refused
            // unmoved; overlong two-/three-byte
            // forms still pass plain and refuse
            // canonical below, as before.
            let b1 = *tail.get(1)?;
            if b1 < 0x80 {
                ((b0 & 0x7F) as u32
                    | (b1 as u32) << 7, 2usize)
            } else {
                let b2 = *tail.get(2)?;
                if b2 < 0x80 {
                    ((b0 & 0x7F) as u32
                        | ((b1 & 0x7F) as u32) << 7
                        | (b2 as u32) << 14, 3usize)
                } else {
                    // Seed the loop with the first
                    // three bytes folded in, so
                    // four-/five-byte prefixes no
                    // longer re-read judged bytes.
                    let mut v = (b0 & 0x7F) as u32
                        | ((b1 & 0x7F) as u32) << 7
                        | ((b2 & 0x7F) as u32) << 14;
                    let mut done = None;
                    for i in 3..5usize {
                        let b = *tail.get(i)?;
                        let low = (b & 0x7F) as u32;
                        if i == 4 && low > 0x0F {
                            return None; // past u32
                        }
                        v |= low << (i * 7);
                        if b & 0x80 == 0 {
                            done = Some((v, i + 1));
                            break;
                        }
                    }
                    done? // 6-byte prefix: malformed
                }
            }
        };
        if canonical && width != varuint32_len(ln) {
            return None;
        }
        // `width <= tail.len()`: every prefix byte was
        // read from the tail above.
        if ln as u64 > (tail.len() - width) as u64 {
            return None;
        }
        let end = width + ln as usize;
        let body = &tail[width..end];
        self.pos += end;
        Some(body)
    }
    /// `framed_packet` with a caller cap on the packet length
    /// (batch counterpart of `bytes32_bounded`, whose name
    /// reads as a blob field): an over-cap packet is rejected
    /// atomically (`pos` restored, incl. prefix) even when its
    /// bytes are present, so a hostile batch cannot make the
    /// dispatcher slice past the configured packet limit.
    pub fn framed_packet_bounded(&mut self, max: usize)
        -> Option<&'a [u8]>
    {
        let start = self.pos;
        match self.framed_packet() {
            Some(p) if p.len() <= max => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// `framed_packet_canonical` with a caller cap: both
    /// the minimal-prefix rule and the cap refuse atomically
    /// (`pos` restored, incl. prefix).
    pub fn framed_packet_canonical_bounded(&mut self, max: usize)
        -> Option<&'a [u8]>
    {
        let start = self.pos;
        match self.framed_packet_canonical() {
            Some(p) if p.len() <= max => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `framed_packet` (wave32, mirror
    /// of `Writer::try_framed_one_of`): an unlisted
    /// body is rejected atomically (`pos` restored,
    /// incl. prefix) before it can be dispatched,
    /// so the caller can still re-read it plainly
    /// for logging/fallback; matching after a plain
    /// read cannot offer that. The body cap is the
    /// longest allowed entry (empty set: cap 0,
    /// then the membership check refuses even the
    /// empty body), so an over-long hostile prefix
    /// refuses before the body is sliced. Overlong
    /// length prefixes inside 5 bytes pass, as in
    /// `framed_packet`.
    pub fn framed_packet_one_of(
        &mut self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        self.bytes32_one_of_inner(allowed, false)
    }
    /// Canonical-only `framed_packet_one_of`: an
    /// overlong length prefix refuses atomically
    /// even when the body itself is listed.
    /// Opt-in only; see `framed_packet_canonical`.
    pub fn framed_packet_canonical_one_of(
        &mut self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        self.bytes32_one_of_inner(allowed, true)
    }
    /// Whole-batch pre-validation (wave19): prove the
    /// remaining buffer is *exactly* a sequence of
    /// framed packets — at most `max_packets` frames,
    /// each at most `max_packet_len` body bytes, ending
    /// precisely at the buffer end — and return the
    /// frame count, without moving `pos`. Frame-by-frame
    /// dispatch (`framed_packet` in a loop) discovers a
    /// truncated or over-cap tail only after the packets
    /// before it have already been dispatched; a caller
    /// that validates first can drop the whole batch
    /// atomically instead. Empty frames count toward
    /// `max_packets` (they consume a dispatch slot too).
    /// An exactly-empty remainder is `Some(0)`; a cursor
    /// left past the buffer end (public field) is corrupt,
    /// not an empty batch, and is refused. `max_packets
    /// == 0` therefore accepts only the empty remainder.
    /// Plain tolerance is preserved: overlong length
    /// prefixes inside 5 bytes pass, as in
    /// `framed_packet`.
    pub fn validate_framed_batch(
        &self, max_packets: usize, max_packet_len: usize,
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, false, false, None)
    }
    /// Canonical-only `validate_framed_batch` (wave19):
    /// every frame's length prefix must additionally be
    /// minimal, which cannot be recovered after a plain
    /// dispatch loop has consumed the prefixes. Opt-in
    /// only; must not replace tolerant batch dispatch
    /// (or the HeavyGate classifier, wave7) without a
    /// per-field spec check.
    pub fn validate_framed_batch_canonical(
        &self, max_packets: usize, max_packet_len: usize,
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, true, false, None)
    }
    /// Strict-header `validate_framed_batch` (wave35):
    /// wave19 framing/caps plus every frame's header
    /// judged as `packet_header_strict` judges it
    /// (reserved bits above 13 zero), so a batch with
    /// a reserved-bit frame anywhere is refused whole,
    /// before any of it dispatches. An empty frame
    /// refuses (no header to judge), where plain
    /// validation counts it toward the cap; an
    /// exactly-empty remainder is still `Some(0)`.
    /// Overlong length prefixes and headers inside
    /// 5 bytes pass, as in the plain forms. Opt-in
    /// only; must not replace tolerant batch dispatch
    /// or the HeavyGate classifier (wave7) without a
    /// per-phase spec check.
    pub fn validate_framed_batch_strict(
        &self, max_packets: usize, max_packet_len: usize,
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, false, true, None)
    }
    /// Strict + canonical `validate_framed_batch`:
    /// minimal length prefix (wave19) *and* strict,
    /// minimal header (wave11/14) on every frame, in
    /// one non-consuming walk -- neither width can be
    /// recovered after a dispatch loop consumes it.
    /// Empty-frame / empty-remainder rules as
    /// `validate_framed_batch_strict`. Opt-in only.
    pub fn validate_framed_batch_strict_canonical(
        &self, max_packets: usize, max_packet_len: usize,
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, true, true, None)
    }
    /// Allowed-set `validate_framed_batch` (wave35):
    /// every frame's packet id must be listed in
    /// `allowed` (exact id only, as
    /// `packet_header_one_of`), so a phase lane can
    /// prove the whole batch belongs to its phase
    /// before dispatching any of it, instead of
    /// discovering a hole id mid-dispatch. Empty set
    /// refuses every frame (an exactly-empty
    /// remainder is still `Some(0)` -- no id to
    /// refuse); an empty frame refuses (no header);
    /// a listed id past the 10-bit field never
    /// matches; sub-clients are never set-matched.
    /// Reserved bits and overlong encodings inside
    /// 5 bytes pass, as in `packet_header_one_of`.
    /// Opt-in only; a future vanilla packet id is
    /// refused, by design.
    pub fn validate_framed_batch_one_of(
        &self, max_packets: usize, max_packet_len: usize,
        allowed: &[u32],
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, false, false,
            Some(allowed))
    }
    /// Allowed-set + strict `validate_framed_batch`:
    /// listed id *and* reserved bits above 13 zero
    /// on every frame; see
    /// `validate_framed_batch_one_of`.
    pub fn validate_framed_batch_strict_one_of(
        &self, max_packets: usize, max_packet_len: usize,
        allowed: &[u32],
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, false, true,
            Some(allowed))
    }
    /// Allowed-set + canonical
    /// `validate_framed_batch`: listed id, minimal
    /// header encoding, *and* minimal length prefix
    /// on every frame (canonical judges both widths
    /// here, wave19 + wave14); reserved bits still
    /// ignored. See `validate_framed_batch_one_of`.
    pub fn validate_framed_batch_canonical_one_of(
        &self, max_packets: usize, max_packet_len: usize,
        allowed: &[u32],
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, true, false,
            Some(allowed))
    }
    /// Allowed-set + strict + canonical
    /// `validate_framed_batch`: all three header
    /// axes plus the minimal length prefix, on
    /// every frame, in one non-consuming walk --
    /// none of them can be chained after the fact,
    /// dispatch consumes the frames. See
    /// `validate_framed_batch_one_of`.
    pub fn validate_framed_batch_strict_canonical_one_of(
        &self, max_packets: usize, max_packet_len: usize,
        allowed: &[u32],
    ) -> Option<usize> {
        self.validate_framed_batch_inner(
            max_packets, max_packet_len, true, true,
            Some(allowed))
    }
    fn validate_framed_batch_inner(
        &self, max_packets: usize, max_packet_len: usize,
        canonical: bool, strict: bool,
        allowed: Option<&[u32]>,
    ) -> Option<usize> {
        if self.pos > self.buf.len() { return None; }
        // Wave43 speed: the plain form is the adopted
        // live path (raknet.rs batch pre-validation,
        // run before dispatch re-parses every frame),
        // so walk offsets over one borrowed tail
        // instead of three layered calls per frame
        // (`framed_packet_bounded` -> `framed_packet`
        // -> `framed_packet_inner`, each re-slicing,
        // re-checking `remaining()`/`bytes()` bounds
        // and building a body slice the validator
        // never reads). Semantics are exactly the
        // layered form's: Varuint32 prefix (at most
        // 5 bytes, 5th byte only bits 28..=31,
        // overlong forms inside 5 bytes accepted),
        // cap checked before each frame, empty
        // frames counted, exact end required, `pos`
        // never moves. The canonical/strict/one_of
        // axes keep the layered path below -- they
        // judge header/prefix widths this walk does
        // not, and have no live caller to speed up.
        if !canonical && !strict && allowed.is_none() {
            let tail = &self.buf[self.pos..];
            let mut off = 0usize;
            let mut count = 0usize;
            while off < tail.len() {
                if count >= max_packets { return None; }
                // Wave47 speed: single-byte length
                // prefix (body < 128, the common
                // small frame) without entering the
                // generic loop -- no bounds-checked
                // `get`, 5th-byte check, shift/OR or
                // continuation test, mirroring the
                // wave41 reader / wave44 dispatch
                // fast paths this walk missed.
                // Wave54: terminal second/third byte
                // likewise (body 128..2^21), seeded
                // loop only for four-/five-byte
                // prefixes, mirroring dispatch's
                // wave54 branch so validation and
                // dispatch judge identical widths.
                // Overlong small lengths still parse
                // exactly as before.
                let b0 = tail[off];
                let (ln, width) = if b0 < 0x80 {
                    (b0 as u64, 1usize)
                } else {
                    let b1 = *tail.get(off + 1)?;
                    if b1 < 0x80 {
                        ((b0 & 0x7F) as u64
                            | (b1 as u64) << 7, 2usize)
                    } else {
                        let b2 = *tail.get(off + 2)?;
                        if b2 < 0x80 {
                            ((b0 & 0x7F) as u64
                                | ((b1 & 0x7F) as u64) << 7
                                | (b2 as u64) << 14, 3usize)
                        } else {
                            let mut ln = (b0 & 0x7F) as u64
                                | ((b1 & 0x7F) as u64) << 7
                                | ((b2 & 0x7F) as u64) << 14;
                            let mut width = 3usize;
                            loop {
                                if width == 5 {
                                    return None; // 6-byte
                                }
                                let b = *tail
                                    .get(off + width)?;
                                if width == 4
                                    && (b & 0x7F) > 0x0F
                                {
                                    return None; // past u32
                                }
                                ln |= ((b & 0x7F) as u64)
                                    << (width * 7);
                                width += 1;
                                if b & 0x80 == 0 { break; }
                            }
                            (ln, width)
                        }
                    }
                };
                if ln > max_packet_len as u64 {
                    return None;
                }
                let body = off + width;
                if ln > (tail.len() - body) as u64 {
                    return None;
                }
                off = body + ln as usize;
                count += 1;
            }
            return Some(count);
        }
        let mut probe = Reader { buf: self.buf, pos: self.pos };
        let mut count = 0usize;
        while !probe.at_end() {
            // Cap checked before the frame is accepted, so
            // count can never overflow past max_packets
            // (incl. usize::MAX) on a hostile empty-frame
            // flood: each frame is >= 1 prefix byte, so the
            // walk is bounded by the buffer length anyway.
            if count >= max_packets { return None; }
            let frame = if canonical {
                probe.framed_packet_canonical_bounded(max_packet_len)
            } else {
                probe.framed_packet_bounded(max_packet_len)
            };
            let frame = frame?;
            // Header axes (wave35) judge the frame body
            // only when strict or a set is in play: plain
            // and canonical-only validation keep their
            // exact wave19 tolerance, empty frames
            // included. Payload past the header is
            // dispatch's to judge, not the validator's.
            if strict || allowed.is_some() {
                Reader::new(frame).packet_header_inner(
                    strict, canonical, allowed)?;
            }
            count += 1;
        }
        Some(count)
    }
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        // BH-lane1: checked_add — a hostile varuint length near
        // usize::MAX overflowed pos + n (panic in debug, wrap in
        // release) instead of cleanly returning None.
        let end = self.pos.checked_add(n)?;
        let s = self.buf.get(self.pos..end)?; self.pos = end; Some(s)
    }
    /// Wave46 speed: fixed-width counterpart of
    /// `bytes(n)` for widths known at compile
    /// time. One borrowed tail + `first_chunk`
    /// replaces the dynamic form's `checked_add`,
    /// two-ended range slice and unreachable
    /// `try_into` error branch; `pos` is written
    /// only after the whole chunk is present, so
    /// truncation -- and a corrupt cursor past
    /// the end, incl. near `usize::MAX` -- refuse
    /// atomically with no restore path. On
    /// success `pos + N <= buf.len()` by
    /// construction, so the commit cannot
    /// overflow.
    fn fixed<const N: usize>(&mut self) -> Option<&'a [u8; N]> {
        let b = self.buf.get(self.pos..)?.first_chunk::<N>()?;
        self.pos += N;
        Some(b)
    }
    /// Allowed-set fixed-width `bytes` (wave34,
    /// mirror of `Writer::try_bytes_one_of`):
    /// exactly `n` raw bytes, admitted only when
    /// listed exactly -- a listed entry of any
    /// other width (prefix or extension) never
    /// matches, and width 0 admits only a listed
    /// `&[]`. An unlisted value, empty set, or
    /// truncation refuses atomically (`pos`
    /// unchanged), so the caller can still
    /// re-read it plainly with `bytes(n)`.
    pub fn bytes_one_of(
        &mut self, n: usize, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        let start = self.pos;
        match self.bytes(n) {
            Some(b) if allowed.contains(&b) => Some(b),
            _ => { self.pos = start; None }
        }
    }
    /// Overlong (non-canonical) encodings within 10 bytes are
    /// accepted, matching PocketMine/vanilla tolerance; only
    /// overflow past bit 63 or an 11th byte is rejected.
    /// Failure is atomic: `pos` is restored, so a truncated/overflow
    /// sequence is never half-consumed (consistent with `bytes`).
    pub fn varuint(&mut self) -> Option<u64> {
        // BH-lane1: strict 64-bit LEB128 (PocketMine Binary::readUnsignedVarLong
        // rejects >10 bytes / overflow). The old loop shifted by 70 on
        // an 11-byte sequence — shift-overflow panic in debug builds,
        // silent wrap in release — on fully attacker-controlled bytes.
        self.varuint_bounded(10, 1)
    }
    /// 32-bit UnsignedVarInt: at most 5 bytes, value must fit u32.
    /// `varuint` alone cannot enforce this bound — a 6-to-10-byte
    /// encoding of a small value (or a value past u32::MAX that a
    /// caller then casts) was accepted for 32-bit protocol fields.
    /// Overlong forms within 5 bytes stay accepted, as in `varuint`.
    /// Failure is atomic (`pos` restored).
    pub fn varuint32(&mut self) -> Option<u32> {
        // 5th byte may carry only bits 28..=31.
        self.varuint_bounded(5, 0x0F).map(|v| v as u32)
    }
    fn varuint_bounded(&mut self, max_bytes: u32, last_low_max: u64) -> Option<u64> {
        // Scan a borrowed tail and commit `pos` only on success:
        // failure stays atomic without restore writes, and the hot
        // path avoids a bounds-checked `u8()` call per byte. A
        // `pos` past the end (defensive) reads as empty, not panic.
        if max_bytes == 0 { return None; }
        let start = self.pos;
        // Wave41 speed: most counts/ids/pos components fit one
        // byte (mirrors the `Writer::varuint` fast path) -- return
        // without entering the loop, its per-byte last-byte check
        // and shift/OR. A one-byte budget still owes the overflow
        // check, since there the first byte *is* the last byte.
        // Wave48 speed: judge that byte through a single
        // `get(start)` before building the borrowed tail slice
        // (range check + length subtraction) only the multi-byte
        // loop below reads; a corrupt `pos` past the end refuses
        // here exactly as the empty tail did.
        let b0 = *self.buf.get(start)?;
        if b0 < 0x80 {
            if max_bytes == 1 && b0 as u64 > last_low_max {
                return None; // would overflow the bounded width
            }
            self.pos = start + 1;
            return Some(b0 as u64);
        }
        if max_bytes == 1 {
            return None; // continuation bit past the one-byte budget
        }
        // Wave49 speed: two-byte form (packet headers,
        // counts/ids < 16384 -- the common multi-byte
        // case) without entering the loop, its per-byte
        // last-byte check and shift/OR, or building the
        // tail slice only the loop reads. A two-byte
        // budget still owes the overflow check, since
        // there the second byte *is* the last byte
        // (mirrors the wave41 one-byte check); a missing
        // second byte is truncation, refused unmoved.
        // Overlong two-byte forms (0x80 0x00) still pass
        // plain and refuse canonical, as before.
        let b1 = *self.buf.get(start + 1)?;
        if b1 < 0x80 {
            if max_bytes == 2 && b1 as u64 > last_low_max {
                return None; // would overflow the bounded width
            }
            self.pos = start + 2;
            return Some((b0 & 0x7F) as u64 | (b1 as u64) << 7);
        }
        if max_bytes == 2 {
            return None; // continuation bit past the two-byte budget
        }
        // Wave51 speed: three-byte form (larger
        // counts/ids and zigzag positions < 2^21 --
        // the width wave49 gave the writer a fixed
        // extend for) without entering the loop or
        // building the tail slice only the loop
        // reads, mirroring the wave49 two-byte
        // branch. A three-byte budget still owes
        // the overflow check, since there the
        // third byte *is* the last byte; a missing
        // third byte is truncation, refused
        // unmoved. Overlong three-byte forms
        // (0x80 0x80 0x00) still pass plain and
        // refuse canonical, as before.
        let b2 = *self.buf.get(start + 2)?;
        if b2 < 0x80 {
            if max_bytes == 3 && b2 as u64 > last_low_max {
                return None; // would overflow the bounded width
            }
            self.pos = start + 3;
            return Some((b0 & 0x7F) as u64
                | ((b1 & 0x7F) as u64) << 7
                | (b2 as u64) << 14);
        }
        if max_bytes == 3 {
            return None; // continuation bit past the three-byte budget
        }
        // Wave52 speed: four-/five-byte forms --
        // every remaining Varuint32/Varint32 field
        // (zigzag positions, larger counts/ids),
        // the widths wave50 gave the writer fixed
        // extends for -- returned directly instead
        // of building the tail slice and running
        // the generic loop, mirroring the wave51
        // three-byte branch. A four-/five-byte
        // budget still owes its overflow check
        // (there the fourth/fifth byte *is* the
        // last byte; under the 32-bit budget the
        // fifth byte carries only bits 28..=31);
        // a missing byte is truncation, refused
        // unmoved. Overlong four-/five-byte forms
        // still pass plain and refuse canonical,
        // as before. A continuation fifth byte
        // seeds the loop below with all five
        // bytes folded in, so genuinely 64-bit
        // 6+-byte forms no longer re-read bytes
        // the fast paths already judged; under a
        // five-byte budget that loop is empty and
        // the continuation refuses, exactly as
        // the unseeded loop refused it.
        let b3 = *self.buf.get(start + 3)?;
        if b3 < 0x80 {
            if max_bytes == 4 && b3 as u64 > last_low_max {
                return None; // would overflow the bounded width
            }
            self.pos = start + 4;
            return Some((b0 & 0x7F) as u64
                | ((b1 & 0x7F) as u64) << 7
                | ((b2 & 0x7F) as u64) << 14
                | (b3 as u64) << 21);
        }
        if max_bytes == 4 {
            return None; // continuation bit past the four-byte budget
        }
        let b4 = *self.buf.get(start + 4)?;
        if b4 < 0x80 {
            if max_bytes == 5 && b4 as u64 > last_low_max {
                return None; // would overflow the bounded width
            }
            self.pos = start + 5;
            return Some((b0 & 0x7F) as u64
                | ((b1 & 0x7F) as u64) << 7
                | ((b2 & 0x7F) as u64) << 14
                | ((b3 & 0x7F) as u64) << 21
                | (b4 as u64) << 28);
        }
        // `start < buf.len()` (b0 was read there), so the tail
        // slice cannot fail; `unwrap_or` keeps it panic-free
        // without an unreachable branch the caller must trust.
        let tail = self.buf.get(start..).unwrap_or(&[]);
        let mut result = (b0 & 0x7F) as u64
            | ((b1 & 0x7F) as u64) << 7
            | ((b2 & 0x7F) as u64) << 14
            | ((b3 & 0x7F) as u64) << 21
            | ((b4 & 0x7F) as u64) << 28;
        for i in 5..max_bytes {
            let b = *tail.get(i as usize)?;
            let low = (b & 0x7F) as u64;
            if i == max_bytes - 1 && low > last_low_max {
                return None; // would overflow the bounded width
            }
            result |= low << (i * 7);
            if b & 0x80 == 0 {
                self.pos = start + i as usize + 1;
                return Some(result);
            }
        }
        None // continuation bit still set after max_bytes
    }
    pub fn varint(&mut self) -> Option<i64> {
        let v = self.varuint()?;
        Some(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
    /// 32-bit VarInt (ZigZag i32, max 5 bytes); see `varuint32`.
    pub fn varint32(&mut self) -> Option<i32> {
        self.varuint32().map(unzigzag32)
    }
    /// Migration adapter: `varint32` widened to the i64 the old
    /// `varint` returned, so migrated callers keep their types.
    /// Still rejects 6-to-10-byte encodings (that is the point).
    pub fn varint32_wide(&mut self) -> Option<i64> {
        self.varint32().map(i64::from)
    }
    /// Migration adapter: `varuint32` widened to u64; see above.
    pub fn varuint32_wide(&mut self) -> Option<u64> {
        self.varuint32().map(u64::from)
    }
    /// Varuint32 element count as `usize` (inverse of
    /// `Writer::count32`). Failure is atomic (`pos` restored).
    pub fn count32(&mut self) -> Option<usize> {
        self.varuint32().map(|v| v as usize)
    }
    /// `count32` with a caller cap, for counts that size an
    /// allocation or a loop: a hostile count above `max` is
    /// rejected atomically instead of being trusted downstream.
    pub fn count32_bounded(&mut self, max: usize) -> Option<usize> {
        let start = self.pos;
        match self.count32() {
            Some(n) if n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `count32` reader (wave30, mirror
    /// of `Writer::try_count32_one_of`): a hole count
    /// in a sparse count set is rejected atomically
    /// (`pos` restored) before it can size an
    /// allocation/loop, so the caller can still
    /// re-read it plainly for logging/fallback.
    /// Empty set rejects all; overlong prefixes
    /// inside 5 bytes pass, as in `count32`.
    pub fn count32_one_of(&mut self, allowed: &[usize])
        -> Option<usize>
    {
        let start = self.pos;
        match self.count32() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `varint32` reader (wave10, mirror of
    /// `Writer::try_varint32_bounded`): an out-of-range
    /// enum/range value is rejected atomically (`pos`
    /// restored), so the caller can still re-read it
    /// unbounded for logging/fallback instead of finding
    /// the field already consumed. Empty range rejects all.
    pub fn varint32_bounded(&mut self, min: i32, max: i32)
        -> Option<i32>
    {
        let start = self.pos;
        match self.varint32() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `varint32_wide`; bounds may exceed
    /// i32 (they then simply never bind on that side).
    pub fn varint32_wide_bounded(&mut self, min: i64, max: i64)
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint32_wide() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `varuint32` reader; see
    /// `varint32_bounded`.
    pub fn varuint32_bounded(&mut self, min: u32, max: u32)
        -> Option<u32>
    {
        let start = self.pos;
        match self.varuint32() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `varuint32_wide`; see
    /// `varint32_wide_bounded`.
    pub fn varuint32_wide_bounded(&mut self, min: u64, max: u64)
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint32_wide() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded genuine-64 `varint64` reader (wave14,
    /// mirror of `Writer::try_varint64_bounded`): class-A
    /// range fields keep their 64-bit width and still
    /// reject out-of-range atomically. Empty range
    /// rejects all.
    pub fn varint64_bounded(&mut self, min: i64, max: i64)
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint64() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded genuine-64 `varuint64` reader; see
    /// `varint64_bounded`.
    pub fn varuint64_bounded(&mut self, min: u64, max: u64)
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint64() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `varint32` reader (wave25, mirror
    /// of `Writer::try_varint32_one_of`): a hole
    /// value in a sparse enum is rejected atomically
    /// (`pos` restored), so the caller can still
    /// re-read it plainly for logging/fallback.
    /// Empty set rejects all; overlong encodings
    /// inside 5 bytes pass, as in `varint32`.
    pub fn varint32_one_of(&mut self, allowed: &[i32])
        -> Option<i32>
    {
        let start = self.pos;
        match self.varint32() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `varuint32` reader; see
    /// `varint32_one_of`.
    pub fn varuint32_one_of(&mut self, allowed: &[u32])
        -> Option<u32>
    {
        let start = self.pos;
        match self.varuint32() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `varint32_wide` (i64 migration
    /// type); listed values past i32 can never
    /// match a 32-bit wire value, by construction.
    pub fn varint32_wide_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint32_wide() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `varuint32_wide`; see
    /// `varint32_wide_one_of`.
    pub fn varuint32_wide_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint32_wide() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set genuine-64 `varint64` reader:
    /// class-A width with exact membership.
    pub fn varint64_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint64() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set genuine-64 `varuint64` reader;
    /// see `varint64_one_of`.
    pub fn varuint64_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint64() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Explicit genuinely-64-bit Varint64 read (class A/E);
    /// byte-identical to `varint`, name marks do-not-migrate.
    pub fn varint64(&mut self) -> Option<i64> { self.varint() }
    /// Explicit genuinely-64-bit Varuint64 read; see `varint64`.
    pub fn varuint64(&mut self) -> Option<u64> { self.varuint() }
    /// Canonical-only `varuint32` (wave11): overlong
    /// (non-minimal) encodings are rejected atomically,
    /// where `varuint32` accepts them within 5 bytes for
    /// vanilla tolerance. Opt-in for fields whose spec
    /// check says minimal encoding is required; never a
    /// blanket replacement for tolerant dispatch.
    pub fn varuint32_canonical(&mut self) -> Option<u32> {
        let start = self.pos;
        match self.varuint32() {
            Some(v) if self.pos - start == varuint32_len(v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `varint32`; see `varuint32_canonical`.
    pub fn varint32_canonical(&mut self) -> Option<i32> {
        let start = self.pos;
        match self.varint32() {
            Some(v) if self.pos - start == varint32_len(v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `varuint64` (class A width); see
    /// `varuint32_canonical`.
    pub fn varuint64_canonical(&mut self) -> Option<u64> {
        let start = self.pos;
        match self.varuint64() {
            Some(v) if self.pos - start == varuint64_len(v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `varint64`; see `varuint32_canonical`.
    pub fn varint64_canonical(&mut self) -> Option<i64> {
        let start = self.pos;
        match self.varint64() {
            Some(v) if self.pos - start == varint64_len(v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `varint32_wide` (wave13 mirror): the
    /// i64-typed migration reader with the minimal-encoding
    /// rule, so a canonical field held in i64 needs no cast
    /// hunt. Failure is atomic (`pos` restored).
    pub fn varint32_wide_canonical(&mut self) -> Option<i64> {
        self.varint32_canonical().map(i64::from)
    }
    /// Canonical-only `varuint32_wide`; see above.
    pub fn varuint32_wide_canonical(&mut self) -> Option<u64> {
        self.varuint32_canonical().map(u64::from)
    }
    /// Canonical-only `count32`: an overlong element-count
    /// prefix is refused atomically instead of sizing an
    /// allocation/loop from a non-minimal encoding.
    pub fn count32_canonical(&mut self) -> Option<usize> {
        self.varuint32_canonical().map(|v| v as usize)
    }
    /// `count32_canonical` with a caller cap; both rules
    /// refuse atomically (`pos` restored).
    pub fn count32_canonical_bounded(&mut self, max: usize)
        -> Option<usize>
    {
        let start = self.pos;
        match self.count32_canonical() {
            Some(n) if n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `count32` (wave30):
    /// minimal encoding and exact membership in one
    /// atomic read, because neither axis can be
    /// checked after the other consumed the prefix.
    /// Opt-in only; plain/one_of/canonical count
    /// readers unchanged.
    pub fn count32_canonical_one_of(&mut self, allowed: &[usize])
        -> Option<usize>
    {
        let start = self.pos;
        match self.count32_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `varint32` (wave14): the
    /// two strictness axes compose in the reader, because
    /// neither can be checked after the other has consumed
    /// the field. Overlong encoding or out-of-range value
    /// (incl. empty range) refuses atomically. Opt-in
    /// only; plain/bounded/canonical readers unchanged.
    pub fn varint32_canonical_bounded(&mut self, min: i32, max: i32)
        -> Option<i32>
    {
        let start = self.pos;
        match self.varint32_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `varuint32`; see
    /// `varint32_canonical_bounded`.
    pub fn varuint32_canonical_bounded(&mut self, min: u32, max: u32)
        -> Option<u32>
    {
        let start = self.pos;
        match self.varuint32_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `varint32_wide` (i64
    /// migration type); bounds may exceed i32.
    pub fn varint32_wide_canonical_bounded(
        &mut self, min: i64, max: i64,
    ) -> Option<i64> {
        let start = self.pos;
        match self.varint32_wide_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `varuint32_wide`; see
    /// `varint32_wide_canonical_bounded`.
    pub fn varuint32_wide_canonical_bounded(
        &mut self, min: u64, max: u64,
    ) -> Option<u64> {
        let start = self.pos;
        match self.varuint32_wide_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded genuine-64 `varint64`:
    /// class-A width, minimal encoding, and range in one
    /// atomic read.
    pub fn varint64_canonical_bounded(&mut self, min: i64, max: i64)
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint64_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded genuine-64 `varuint64`;
    /// see `varint64_canonical_bounded`.
    pub fn varuint64_canonical_bounded(&mut self, min: u64, max: u64)
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint64_canonical() {
            Some(n) if n >= min && n <= max => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `varint32` (wave25):
    /// minimal encoding and exact membership in
    /// one atomic read, because neither axis can
    /// be checked after the other consumed the
    /// field. Opt-in only; plain/one_of/canonical
    /// readers unchanged.
    pub fn varint32_canonical_one_of(&mut self, allowed: &[i32])
        -> Option<i32>
    {
        let start = self.pos;
        match self.varint32_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `varuint32`; see
    /// `varint32_canonical_one_of`.
    pub fn varuint32_canonical_one_of(&mut self, allowed: &[u32])
        -> Option<u32>
    {
        let start = self.pos;
        match self.varuint32_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `varint32_wide`
    /// (i64 migration type).
    pub fn varint32_wide_canonical_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint32_wide_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `varuint32_wide`;
    /// see `varint32_wide_canonical_one_of`.
    pub fn varuint32_wide_canonical_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint32_wide_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set genuine-64
    /// `varint64`: class-A width, minimal
    /// encoding, exact membership, one read.
    pub fn varint64_canonical_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.varint64_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set genuine-64
    /// `varuint64`; see `varint64_canonical_one_of`.
    pub fn varuint64_canonical_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.varuint64_canonical() {
            Some(n) if allowed.contains(&n) => Some(n),
            _ => { self.pos = start; None }
        }
    }
    /// Inverse of `Writer::bytes32`: Varuint32 length + body,
    /// zero-copy. Failure is atomic (`pos` restored, incl. prefix).
    pub fn bytes32(&mut self) -> Option<&'a [u8]> {
        self.framed_packet()
    }
    /// `bytes32` with a caller cap on the body length, checked
    /// before slicing so a hostile prefix is rejected atomically
    /// even when the bytes are present.
    pub fn bytes32_bounded(&mut self, max: usize) -> Option<&'a [u8]> {
        let start = self.pos;
        match self.bytes32() {
            Some(b) if b.len() <= max => Some(b),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `bytes32` (wave13); see
    /// `framed_packet_canonical`. Failure is atomic.
    pub fn bytes32_canonical(&mut self) -> Option<&'a [u8]> {
        self.framed_packet_canonical()
    }
    /// `bytes32_canonical` with a caller cap; see
    /// `framed_packet_canonical_bounded`.
    pub fn bytes32_canonical_bounded(&mut self, max: usize)
        -> Option<&'a [u8]>
    {
        self.framed_packet_canonical_bounded(max)
    }
    /// Allowed-set `bytes32` (wave32, mirror of
    /// `Writer::try_bytes32_one_of`); see
    /// `framed_packet_one_of`. Same wire, the
    /// separate name keeps blob fields and batch
    /// framing greppable apart, as `bytes32` does.
    pub fn bytes32_one_of(
        &mut self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        self.bytes32_one_of_inner(allowed, false)
    }
    /// Canonical-only `bytes32_one_of`; see
    /// `framed_packet_canonical_one_of`.
    pub fn bytes32_canonical_one_of(
        &mut self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        self.bytes32_one_of_inner(allowed, true)
    }
    fn bytes32_one_of_inner(
        &mut self, allowed: &[&[u8]], canonical: bool,
    ) -> Option<&'a [u8]> {
        let start = self.pos;
        let max = allowed.iter().map(|b| b.len()).max()
            .unwrap_or(0);
        // Same Varuint32 prefix + body wire as the
        // string body reader, minus the UTF-8 scan:
        // its cap/canonical checks refuse atomically
        // before the body is sliced.
        match self.string_bytes_inner(max, canonical) {
            Some(b) if allowed.contains(&b) => Some(b),
            _ => { self.pos = start; None }
        }
    }
    /// Length-prefixed UTF-8, strictly validated (wave12).
    /// Invalid UTF-8 is rejected atomically, never decoded
    /// lossily: `Writer::string` can only emit valid UTF-8,
    /// so a lossy reader accepted byte strings no writer can
    /// produce and collapsed distinct hostile inputs onto the
    /// same U+FFFD value (e.g. server.rs loom-pattern /
    /// filter / ingredient strings, modal-form JSON — the
    /// same field class packets.rs `rd_string` already
    /// rejects strict). Unlike overlong varints / nonzero
    /// bools, invalid UTF-8 is not a vanilla tolerance case:
    /// a real 766 client never emits it in a string field.
    /// Valid-input bytes/values are unchanged.
    /// Failure is atomic (`pos` restored, incl. the prefix).
    pub fn string(&mut self) -> Option<String> {
        self.string_inner(usize::MAX, false)
    }
    /// Canonical-only `string` (wave13): strict UTF-8
    /// (wave12) plus a minimal length prefix — an overlong
    /// prefix inside 5 bytes is refused atomically, where
    /// `string` accepts it. Opt-in only.
    pub fn string_canonical(&mut self) -> Option<String> {
        self.string_inner(usize::MAX, true)
    }
    /// `string_canonical` with a caller cap; both rules
    /// refuse atomically before any allocation.
    pub fn string_canonical_bounded(&mut self, max: usize)
        -> Option<String>
    {
        self.string_inner(max, true)
    }
    /// `string` with a caller cap on the body length (the
    /// `bytes32_bounded` counterpart strings previously lacked):
    /// a hostile over-cap prefix is rejected atomically before
    /// any allocation, even when the bytes are present.
    /// Strict UTF-8 like `string` (wave12).
    pub fn string_bounded(&mut self, max: usize) -> Option<String> {
        self.string_inner(max, false)
    }
    /// Explicit strict alias of `string` (wave12 made the
    /// plain reader strict; kept so call sites that opted
    /// into strictness by name keep grepping as such).
    /// Failure is atomic (`pos` restored, incl. the prefix).
    pub fn string_strict(&mut self) -> Option<String> {
        self.string_inner(usize::MAX, false)
    }
    /// `string_strict` with a caller cap; see `string_bounded`.
    pub fn string_strict_bounded(&mut self, max: usize) -> Option<String> {
        self.string_inner(max, false)
    }
    /// Zero-copy strict `string`: borrows the body as `&str`
    /// instead of allocating (dispatch compares on
    /// name/id/command strings) and rejects invalid UTF-8
    /// like `string_strict` — a borrowed lossy form cannot
    /// exist, and silently rewriting the value is exactly
    /// what strict exists to prevent. Failure is atomic
    /// (`pos` restored, incl. the prefix).
    pub fn string_ref(&mut self) -> Option<&'a str> {
        self.string_ref_inner(usize::MAX, false)
    }
    /// `string_ref` with a caller cap; see `string_bounded`.
    pub fn string_ref_bounded(&mut self, max: usize) -> Option<&'a str> {
        self.string_ref_inner(max, false)
    }
    /// Canonical-only `string_ref` (wave13); see
    /// `string_canonical`. Failure is atomic.
    pub fn string_ref_canonical(&mut self) -> Option<&'a str> {
        self.string_ref_inner(usize::MAX, true)
    }
    /// `string_ref_canonical` with a caller cap.
    pub fn string_ref_canonical_bounded(&mut self, max: usize)
        -> Option<&'a str>
    {
        self.string_ref_inner(max, true)
    }
    /// Allowed-set `string_ref` (wave24): `None`
    /// unless the decoded value is listed exactly —
    /// see `Writer::try_string_one_of`. Failure is
    /// atomic (`pos` restored, incl. the prefix), so
    /// the caller can still re-read the refused
    /// value plainly for logging; matching after a
    /// plain read cannot offer that. The body cap
    /// is the longest allowed entry (empty set:
    /// cap 0, then the membership check refuses
    /// even the empty string), so a hostile
    /// over-long prefix refuses before the UTF-8
    /// scan, and no allocation is spent either way.
    /// Overlong length prefixes inside 5 bytes pass,
    /// as in `string_ref`.
    pub fn string_ref_one_of(&mut self, allowed: &[&str])
        -> Option<&'a str>
    {
        self.string_ref_one_of_inner(allowed, false)
    }
    /// Canonical-only `string_ref_one_of`: an
    /// overlong length prefix refuses atomically
    /// even when the value itself is listed.
    /// Opt-in only; see `string_canonical`.
    pub fn string_ref_canonical_one_of(
        &mut self, allowed: &[&str],
    ) -> Option<&'a str> {
        self.string_ref_one_of_inner(allowed, true)
    }
    fn string_ref_one_of_inner(
        &mut self, allowed: &[&str], canonical: bool,
    ) -> Option<&'a str> {
        let start = self.pos;
        let max = allowed.iter().map(|s| s.len()).max()
            .unwrap_or(0);
        match self.string_ref_inner(max, canonical) {
            Some(s) if allowed.contains(&s) => Some(s),
            _ => { self.pos = start; None }
        }
    }
    /// Allocating allowed-set `string`; see
    /// `string_ref_one_of`. The allocation happens
    /// only for a listed value.
    pub fn string_one_of(&mut self, allowed: &[&str])
        -> Option<String>
    {
        self.string_ref_one_of(allowed).map(str::to_owned)
    }
    /// Allocating canonical + allowed-set `string`:
    /// listed value and minimal length prefix in
    /// one atomic read (wave36) -- the composition
    /// `string_one_of` + `string_canonical` could
    /// not be chained into, because the first read
    /// consumes the prefix whose width the second
    /// would judge. An overlong prefix refuses even
    /// when the value is listed, where
    /// `string_one_of` admits it; refusal is atomic
    /// (`pos` restored, incl. prefix) and the
    /// allocation happens only for a listed value.
    /// Opt-in only; see `string_ref_one_of`.
    pub fn string_canonical_one_of(
        &mut self, allowed: &[&str],
    ) -> Option<String> {
        self.string_ref_canonical_one_of(allowed)
            .map(str::to_owned)
    }
    fn string_ref_inner(&mut self, max: usize, canonical: bool)
        -> Option<&'a str>
    {
        let start = self.pos;
        let b = self.string_bytes_inner(max, canonical)?;
        match std::str::from_utf8(b) {
            Ok(s) => Some(s),
            Err(_) => { self.pos = start; None }
        }
    }
    fn string_bytes_inner(&mut self, max: usize, canonical: bool)
        -> Option<&'a [u8]>
    {
        // Wave45 speed: same Varuint32 prefix + body
        // wire as `framed_packet`, so ride its wave44
        // single tail scan instead of the old three
        // layered calls (`varuint32` re-slicing the
        // tail and writing `pos`, `remaining()`
        // saturating-subtracting, `bytes()`
        // re-checking `pos + n`), each refusal
        // restoring `pos`. The scan already enforces
        // the whole prefix contract (at most 5 bytes,
        // 5th byte bits 28..=31 only, overlong inside
        // 5 bytes accepted plain / refused canonical,
        // length compared in u64 before any cast --
        // BH-laneQ's hostile-prefix guard -- body
        // must fit the tail, corrupt cursor past the
        // end refused unmoved) and is atomic by
        // construction. Only the caller cap is added
        // here: an over-cap body refuses with `pos`
        // restored (incl. prefix), before the
        // caller's UTF-8 scan/allocation, exactly as
        // the layered form refused it before slicing.
        let start = self.pos;
        match self.framed_packet_inner(canonical) {
            Some(b) if b.len() <= max => Some(b),
            _ => { self.pos = start; None }
        }
    }
    fn string_inner(&mut self, max: usize, canonical: bool)
        -> Option<String>
    {
        let start = self.pos;
        let b = self.string_bytes_inner(max, canonical)?;
        match std::str::from_utf8(b) {
            Ok(s) => Some(s.to_owned()),
            Err(_) => { self.pos = start; None }
        }
    }
    pub fn le16(&mut self) -> Option<u16> { Some(u16::from_le_bytes(*self.fixed()?)) }
    pub fn lei16(&mut self) -> Option<i16> { Some(i16::from_le_bytes(*self.fixed()?)) }
    pub fn le32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(*self.fixed()?)) }
    pub fn lei32(&mut self) -> Option<i32> { Some(i32::from_le_bytes(*self.fixed()?)) }
    pub fn le64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(*self.fixed()?)) }
    pub fn lei64(&mut self) -> Option<i64> { Some(i64::from_le_bytes(*self.fixed()?)) }
    pub fn lef32(&mut self) -> Option<f32> { Some(f32::from_le_bytes(*self.fixed()?)) }
    pub fn lef64(&mut self) -> Option<f64> { Some(f64::from_le_bytes(*self.fixed()?)) }
    pub fn be16(&mut self) -> Option<u16> { Some(u16::from_be_bytes(*self.fixed()?)) }
    pub fn bei16(&mut self) -> Option<i16> { Some(i16::from_be_bytes(*self.fixed()?)) }
    pub fn be32(&mut self) -> Option<u32> { Some(u32::from_be_bytes(*self.fixed()?)) }
    pub fn bei32(&mut self) -> Option<i32> { Some(i32::from_be_bytes(*self.fixed()?)) }
    pub fn be64(&mut self) -> Option<u64> { Some(u64::from_be_bytes(*self.fixed()?)) }
    pub fn bei64(&mut self) -> Option<i64> { Some(i64::from_be_bytes(*self.fixed()?)) }
    /// Big-endian f32 (wave17, inverse of `Writer::bef32`);
    /// bit-exact, NaN payloads included. Failure is atomic
    /// via `bytes` (truncation consumes nothing).
    pub fn bef32(&mut self) -> Option<f32> { Some(f32::from_be_bytes(*self.fixed()?)) }
    /// Big-endian f64; see `bef32`.
    pub fn bef64(&mut self) -> Option<f64> { Some(f64::from_be_bytes(*self.fixed()?)) }
    /// Finite-only `lef32` (wave11, mirror of
    /// `Writer::try_lef32_finite`): NaN/inf rejected
    /// atomically (`pos` restored), so a hostile position
    /// component cannot enter downstream math. Plain
    /// `lef32` keeps bit-exact NaN-payload round-trip.
    pub fn lef32_finite(&mut self) -> Option<f32> {
        let start = self.pos;
        match self.lef32() {
            Some(v) if v.is_finite() => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite-only `lef64`; see `lef32_finite`.
    pub fn lef64_finite(&mut self) -> Option<f64> {
        let start = self.pos;
        match self.lef64() {
            Some(v) if v.is_finite() => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite-only `bef32` (wave17, mirror of
    /// `Writer::try_bef32_finite`): NaN/inf rejected
    /// atomically. Plain `bef32` keeps bit-exact
    /// NaN-payload round-trip.
    pub fn bef32_finite(&mut self) -> Option<f32> {
        let start = self.pos;
        match self.bef32() {
            Some(v) if v.is_finite() => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite-only `bef64`; see `bef32_finite`.
    pub fn bef64_finite(&mut self) -> Option<f64> {
        let start = self.pos;
        match self.bef64() {
            Some(v) if v.is_finite() => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + range-bounded `lef32` (wave18, mirror
    /// of `Writer::try_lef32_finite_bounded`): a
    /// non-finite value/bound or an out-of-range value
    /// is rejected atomically (`pos` restored), so the
    /// caller can still re-read it plainly for logging.
    /// Plain/finite readers unchanged.
    pub fn lef32_finite_bounded(&mut self, min: f32, max: f32)
        -> Option<f32>
    {
        let start = self.pos;
        match self.lef32() {
            Some(v) if f32_in_range(v, min, max) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + range-bounded `lef64`; see
    /// `lef32_finite_bounded`.
    pub fn lef64_finite_bounded(&mut self, min: f64, max: f64)
        -> Option<f64>
    {
        let start = self.pos;
        match self.lef64() {
            Some(v) if f64_in_range(v, min, max) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + range-bounded `bef32`; see
    /// `lef32_finite_bounded`.
    pub fn bef32_finite_bounded(&mut self, min: f32, max: f32)
        -> Option<f32>
    {
        let start = self.pos;
        match self.bef32() {
            Some(v) if f32_in_range(v, min, max) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + range-bounded `bef64`; see
    /// `lef32_finite_bounded`.
    pub fn bef64_finite_bounded(&mut self, min: f64, max: f64)
        -> Option<f64>
    {
        let start = self.pos;
        match self.bef64() {
            Some(v) if f64_in_range(v, min, max) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set float readers (wave28, mirror
    /// of `Writer::try_lef32_one_of`): a value not
    /// listed bit-exactly (hole value, `-0.0` under
    /// a `0.0` listing, a different NaN payload),
    /// an empty set, or truncation is refused
    /// atomically (`pos` restored), so the caller
    /// can still re-read the field plainly for
    /// logging. Plain/finite/bounded readers keep
    /// their exact previous tolerance.
    pub fn lef32_one_of(&mut self, allowed: &[f32])
        -> Option<f32>
    {
        let start = self.pos;
        match self.lef32() {
            Some(v) if f32_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `lef64` reader; see
    /// `lef32_one_of`.
    pub fn lef64_one_of(&mut self, allowed: &[f64])
        -> Option<f64>
    {
        let start = self.pos;
        match self.lef64() {
            Some(v) if f64_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `bef32` reader; see
    /// `lef32_one_of`.
    pub fn bef32_one_of(&mut self, allowed: &[f32])
        -> Option<f32>
    {
        let start = self.pos;
        match self.bef32() {
            Some(v) if f32_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `bef64` reader; see
    /// `lef32_one_of`.
    pub fn bef64_one_of(&mut self, allowed: &[f64])
        -> Option<f64>
    {
        let start = self.pos;
        match self.bef64() {
            Some(v) if f64_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `lef32` reader (wave28,
    /// mirror of `Writer::try_lef32_finite_one_of`):
    /// a listed NaN/inf still refuses atomically.
    pub fn lef32_finite_one_of(&mut self, allowed: &[f32])
        -> Option<f32>
    {
        let start = self.pos;
        match self.lef32() {
            Some(v) if v.is_finite()
                && f32_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `lef64` reader; see
    /// `lef32_finite_one_of`.
    pub fn lef64_finite_one_of(&mut self, allowed: &[f64])
        -> Option<f64>
    {
        let start = self.pos;
        match self.lef64() {
            Some(v) if v.is_finite()
                && f64_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `bef32` reader; see
    /// `lef32_finite_one_of`.
    pub fn bef32_finite_one_of(&mut self, allowed: &[f32])
        -> Option<f32>
    {
        let start = self.pos;
        match self.bef32() {
            Some(v) if v.is_finite()
                && f32_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `bef64` reader; see
    /// `lef32_finite_one_of`.
    pub fn bef64_finite_one_of(&mut self, allowed: &[f64])
        -> Option<f64>
    {
        let start = self.pos;
        match self.bef64() {
            Some(v) if v.is_finite()
                && f64_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded fixed-width readers (wave19,
    /// mirror of `Writer::try_u8_bounded`): an
    /// out-of-range value, an empty range
    /// (`min > max`), or truncation is refused
    /// atomically (`pos` restored), so the caller can
    /// still re-read the field plainly for logging
    /// instead of finding it already consumed. Plain
    /// fixed-width readers keep their exact previous
    /// tolerance (full type range, bit-exact floats).
    pub fn u8_bounded(&mut self, min: u8, max: u8)
        -> Option<u8>
    {
        let start = self.pos;
        match self.u8() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `i8` reader; see `u8_bounded`.
    pub fn i8_bounded(&mut self, min: i8, max: i8)
        -> Option<i8>
    {
        let start = self.pos;
        match self.i8() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `le16` reader; see `u8_bounded`.
    pub fn le16_bounded(&mut self, min: u16, max: u16)
        -> Option<u16>
    {
        let start = self.pos;
        match self.le16() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `lei16` reader; see `u8_bounded`.
    pub fn lei16_bounded(&mut self, min: i16, max: i16)
        -> Option<i16>
    {
        let start = self.pos;
        match self.lei16() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `le32` reader; see `u8_bounded`.
    pub fn le32_bounded(&mut self, min: u32, max: u32)
        -> Option<u32>
    {
        let start = self.pos;
        match self.le32() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `lei32` reader; see `u8_bounded`.
    pub fn lei32_bounded(&mut self, min: i32, max: i32)
        -> Option<i32>
    {
        let start = self.pos;
        match self.lei32() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `le64` reader; see `u8_bounded`.
    pub fn le64_bounded(&mut self, min: u64, max: u64)
        -> Option<u64>
    {
        let start = self.pos;
        match self.le64() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `lei64` reader; see `u8_bounded`.
    pub fn lei64_bounded(&mut self, min: i64, max: i64)
        -> Option<i64>
    {
        let start = self.pos;
        match self.lei64() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `be16` reader; see `u8_bounded`.
    pub fn be16_bounded(&mut self, min: u16, max: u16)
        -> Option<u16>
    {
        let start = self.pos;
        match self.be16() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `bei16` reader; see `u8_bounded`.
    pub fn bei16_bounded(&mut self, min: i16, max: i16)
        -> Option<i16>
    {
        let start = self.pos;
        match self.bei16() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `be32` reader; see `u8_bounded`.
    pub fn be32_bounded(&mut self, min: u32, max: u32)
        -> Option<u32>
    {
        let start = self.pos;
        match self.be32() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `bei32` reader; see `u8_bounded`.
    pub fn bei32_bounded(&mut self, min: i32, max: i32)
        -> Option<i32>
    {
        let start = self.pos;
        match self.bei32() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `be64` reader; see `u8_bounded`.
    pub fn be64_bounded(&mut self, min: u64, max: u64)
        -> Option<u64>
    {
        let start = self.pos;
        match self.be64() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `bei64` reader; see `u8_bounded`.
    pub fn bei64_bounded(&mut self, min: i64, max: i64)
        -> Option<i64>
    {
        let start = self.pos;
        match self.bei64() {
            Some(v) if v >= min && v <= max => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set fixed-width readers (wave26,
    /// mirror of `Writer::try_u8_one_of`): a value
    /// outside the set -- the sparse-enum hole the
    /// wave19 bounded readers accept -- or
    /// truncation is refused atomically (`pos`
    /// restored), so the caller can still re-read
    /// the field plainly for logging instead of
    /// finding it already consumed. Empty set
    /// refuses everything. Plain fixed-width
    /// readers keep their exact previous tolerance.
    pub fn u8_one_of(&mut self, allowed: &[u8])
        -> Option<u8>
    {
        let start = self.pos;
        match self.u8() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `i8` reader; see `u8_one_of`.
    pub fn i8_one_of(&mut self, allowed: &[i8])
        -> Option<i8>
    {
        let start = self.pos;
        match self.i8() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `le16` reader; see `u8_one_of`.
    pub fn le16_one_of(&mut self, allowed: &[u16])
        -> Option<u16>
    {
        let start = self.pos;
        match self.le16() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `lei16` reader; see `u8_one_of`.
    pub fn lei16_one_of(&mut self, allowed: &[i16])
        -> Option<i16>
    {
        let start = self.pos;
        match self.lei16() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `le32` reader; see `u8_one_of`.
    pub fn le32_one_of(&mut self, allowed: &[u32])
        -> Option<u32>
    {
        let start = self.pos;
        match self.le32() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `lei32` reader; see `u8_one_of`.
    pub fn lei32_one_of(&mut self, allowed: &[i32])
        -> Option<i32>
    {
        let start = self.pos;
        match self.lei32() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `le64` reader; see `u8_one_of`.
    pub fn le64_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.le64() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `lei64` reader; see `u8_one_of`.
    pub fn lei64_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.lei64() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `be16` reader; see `u8_one_of`.
    pub fn be16_one_of(&mut self, allowed: &[u16])
        -> Option<u16>
    {
        let start = self.pos;
        match self.be16() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `bei16` reader; see `u8_one_of`.
    pub fn bei16_one_of(&mut self, allowed: &[i16])
        -> Option<i16>
    {
        let start = self.pos;
        match self.bei16() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `be32` reader; see `u8_one_of`.
    pub fn be32_one_of(&mut self, allowed: &[u32])
        -> Option<u32>
    {
        let start = self.pos;
        match self.be32() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `bei32` reader; see `u8_one_of`.
    pub fn bei32_one_of(&mut self, allowed: &[i32])
        -> Option<i32>
    {
        let start = self.pos;
        match self.bei32() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `be64` reader; see `u8_one_of`.
    pub fn be64_one_of(&mut self, allowed: &[u64])
        -> Option<u64>
    {
        let start = self.pos;
        match self.be64() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `bei64` reader; see `u8_one_of`.
    pub fn bei64_one_of(&mut self, allowed: &[i64])
        -> Option<i64>
    {
        let start = self.pos;
        match self.bei64() {
            Some(v) if allowed.contains(&v) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Inverse of `Writer::uuid`: each 8-byte half is byte-reversed
    /// on the wire (Bedrock writes the two i64s little-endian).
    pub fn uuid(&mut self) -> Option<[u8; 16]> {
        let wire = self.fixed::<16>()?;
        let mut u = [0u8; 16];
        u[0..8].copy_from_slice(&wire[0..8]);
        u[8..16].copy_from_slice(&wire[8..16]);
        u[0..8].reverse();
        u[8..16].reverse();
        Some(u)
    }
    /// Allowed-set `uuid` reader (wave31, mirror
    /// of `Writer::try_uuid_one_of`): an unlisted
    /// identity is rejected atomically (`pos`
    /// restored) before it can be acted on, so the
    /// caller can still re-read it plainly for
    /// logging/fallback. Membership is on the
    /// decoded UUID -- matching the raw wire bytes
    /// against the set would admit the
    /// half-reversed twin of a listed identity.
    /// Empty set rejects all, nil included unless
    /// listed.
    pub fn uuid_one_of(&mut self, allowed: &[[u8; 16]])
        -> Option<[u8; 16]>
    {
        let start = self.pos;
        match self.uuid() {
            Some(u) if allowed.contains(&u) => Some(u),
            _ => { self.pos = start; None }
        }
    }
    /// Wave42 speed: three Varuint32 components scanned
    /// from one borrowed tail, committing `pos` once,
    /// instead of three `varuint32` calls each re-slicing
    /// the tail and rewriting `pos` -- a position is read
    /// for nearly every block/entity packet (reader mirror
    /// of the writer's wave40 `varuint32_triple`). Each
    /// component keeps the exact `varuint32` contract:
    /// at most 5 bytes, 5th byte carries only bits
    /// 28..=31, overlong forms inside 5 bytes accepted.
    /// Failure is atomic by construction: `pos` is only
    /// written after all three components parse, so a
    /// truncated/overflowing y or z cannot half-consume
    /// the position (no restore path to forget).
    fn varuint32_triple(&mut self) -> Option<(u32, u32, u32)> {
        let tail = self.buf.get(self.pos..)?;
        let mut out = [0u32; 3];
        let mut off = 0usize;
        for slot in &mut out {
            let b0 = *tail.get(off)?;
            if b0 < 0x80 {
                *slot = b0 as u32;
                off += 1;
                continue;
            }
            // Wave53 speed: terminal second/third
            // byte returned directly (the common
            // position component widths), instead
            // of the generic loop's per-byte
            // last-byte check and shift/OR --
            // mirroring the scalar reader's
            // wave49/51 branches this scan missed.
            // A missing byte is truncation,
            // refused unmoved; overlong two-/three-
            // byte forms still pass plain, as
            // before. A continuation third byte
            // seeds the loop below with all three
            // bytes folded in, so four-/five-byte
            // components no longer re-read bytes
            // already judged.
            let b1 = *tail.get(off + 1)?;
            if b1 < 0x80 {
                *slot = (b0 & 0x7F) as u32
                    | (b1 as u32) << 7;
                off += 2;
                continue;
            }
            let b2 = *tail.get(off + 2)?;
            if b2 < 0x80 {
                *slot = (b0 & 0x7F) as u32
                    | ((b1 & 0x7F) as u32) << 7
                    | (b2 as u32) << 14;
                off += 3;
                continue;
            }
            let mut v = (b0 & 0x7F) as u32
                | ((b1 & 0x7F) as u32) << 7
                | ((b2 & 0x7F) as u32) << 14;
            let mut done = false;
            for i in 3..5usize {
                let b = *tail.get(off + i)?;
                let low = (b & 0x7F) as u32;
                if i == 4 && low > 0x0F {
                    return None; // past u32, as varuint32
                }
                v |= low << (i * 7);
                if b & 0x80 == 0 {
                    off += i + 1;
                    done = true;
                    break;
                }
            }
            if !done { return None; } // 6th byte would follow
            *slot = v;
        }
        self.pos += off;
        Some((out[0], out[1], out[2]))
    }
    /// Coordinates must fit i32 (y: u32, so a negative y written as
    /// its u32 bit pattern round-trips). Out-of-range values are
    /// rejected, not wrapped: `x = 2^32 + 5` used to alias block 5.
    /// Failure is atomic (`pos` unchanged; see `varuint32_triple`).
    pub fn block_pos(&mut self) -> Option<(i32, i32, i32)> {
        // Varint32/Varuint32, not the 64-bit forms: overlong
        // 6-to-10-byte components are malformed in 766.
        let (x, y, z) = self.varuint32_triple()?;
        Some((unzigzag32(x), y as i32, unzigzag32(z)))
    }
    pub fn signed_block_pos(&mut self) -> Option<(i32, i32, i32)> {
        let (x, y, z) = self.varuint32_triple()?;
        Some((unzigzag32(x), unzigzag32(y), unzigzag32(z)))
    }
    /// `block_pos` widened to the i64 coordinates callers hold
    /// (inverse of `Writer::block_pos_wide`, class F): same
    /// 5-byte component bound and atomic failure, so a migrated
    /// reader keeps its types without a cast hunt.
    pub fn block_pos_wide(&mut self) -> Option<(i64, i64, i64)> {
        self.block_pos().map(|(x, y, z)| (x as i64, y as i64, z as i64))
    }
    /// `signed_block_pos` widened to i64; see `block_pos_wide`.
    pub fn signed_block_pos_wide(&mut self) -> Option<(i64, i64, i64)> {
        self.signed_block_pos()
            .map(|(x, y, z)| (x as i64, y as i64, z as i64))
    }
    /// Canonical-only `block_pos` (wave14): every component
    /// must use its minimal encoding — an overlong x/y/z
    /// inside 5 bytes refuses the whole position
    /// atomically, where `block_pos` accepts it. Component
    /// widths are unrecoverable after a plain read, so
    /// this must live in the reader. Opt-in only.
    pub fn block_pos_canonical(&mut self) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        let parsed = (|| {
            let x = self.varint32_canonical()?;
            let y = self.varuint32_canonical()? as i32;
            let z = self.varint32_canonical()?;
            Some((x, y, z))
        })();
        if parsed.is_none() { self.pos = start; }
        parsed
    }
    /// Canonical-only `signed_block_pos`; see
    /// `block_pos_canonical`.
    pub fn signed_block_pos_canonical(&mut self)
        -> Option<(i32, i32, i32)>
    {
        let start = self.pos;
        let parsed = (|| {
            Some((self.varint32_canonical()?,
                  self.varint32_canonical()?,
                  self.varint32_canonical()?))
        })();
        if parsed.is_none() { self.pos = start; }
        parsed
    }
    /// `block_pos_canonical` widened to i64 coordinates.
    pub fn block_pos_wide_canonical(&mut self)
        -> Option<(i64, i64, i64)>
    {
        self.block_pos_canonical()
            .map(|(x, y, z)| (x as i64, y as i64, z as i64))
    }
    /// `signed_block_pos_canonical` widened to i64.
    pub fn signed_block_pos_wide_canonical(&mut self)
        -> Option<(i64, i64, i64)>
    {
        self.signed_block_pos_canonical()
            .map(|(x, y, z)| (x as i64, y as i64, z as i64))
    }
    /// Range-bounded `block_pos` reader (wave15, mirror
    /// of `Writer::try_block_pos_bounded`): a coordinate
    /// outside the per-component box is rejected
    /// atomically (`pos` restored), so the caller can
    /// still re-read it unbounded for logging instead of
    /// finding the position already consumed. Empty
    /// component range rejects all.
    pub fn block_pos_bounded(
        &mut self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.block_pos() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `signed_block_pos` reader; see
    /// `block_pos_bounded`.
    pub fn signed_block_pos_bounded(
        &mut self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.signed_block_pos() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `block_pos_wide` reader (i64 box;
    /// the wire components are still Varint32/Varuint32,
    /// so a box wider than i32 simply never binds there).
    pub fn block_pos_wide_bounded(
        &mut self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.block_pos_wide() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Range-bounded `signed_block_pos_wide` reader; see
    /// `block_pos_wide_bounded`.
    pub fn signed_block_pos_wide_bounded(
        &mut self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.signed_block_pos_wide() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `block_pos` (wave16):
    /// minimal component encodings (wave14) and the
    /// per-component box (wave15) in one atomic read,
    /// because neither axis can be checked after the
    /// other has consumed the position. Overlong
    /// component, out-of-box coordinate, or empty
    /// component range refuses whole (`pos` restored).
    /// Opt-in only; plain/canonical/bounded readers
    /// unchanged.
    pub fn block_pos_canonical_bounded(
        &mut self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.block_pos_canonical() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `signed_block_pos`;
    /// see `block_pos_canonical_bounded`.
    pub fn signed_block_pos_canonical_bounded(
        &mut self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.signed_block_pos_canonical() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded `block_pos_wide` (i64
    /// box; wire components still Varint32/Varuint32).
    pub fn block_pos_wide_canonical_bounded(
        &mut self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.block_pos_wide_canonical() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + range-bounded
    /// `signed_block_pos_wide`; see
    /// `block_pos_wide_canonical_bounded`.
    pub fn signed_block_pos_wide_canonical_bounded(
        &mut self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.signed_block_pos_wide_canonical() {
            Some(p) if pos_in_range(p, min, max) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `block_pos` reader (wave27,
    /// mirror of `Writer::try_block_pos_one_of`):
    /// an in-box hole triple is rejected atomically
    /// (`pos` restored), so the caller can still
    /// re-read it plainly for logging instead of
    /// finding the position already consumed at an
    /// unrecoverable offset. Exact triple
    /// membership only; empty set rejects all.
    /// Plain tolerance preserved: overlong
    /// components inside 5 bytes pass here and
    /// refuse only under the canonical form below.
    pub fn block_pos_one_of(
        &mut self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.block_pos() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `signed_block_pos` reader; see
    /// `block_pos_one_of`.
    pub fn signed_block_pos_one_of(
        &mut self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.signed_block_pos() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `block_pos_wide` reader (i64
    /// triples; the wire components are still
    /// Varint32/Varuint32, so a listed triple past
    /// the i32 width simply never matches).
    pub fn block_pos_wide_one_of(
        &mut self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.block_pos_wide() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `signed_block_pos_wide` reader;
    /// see `block_pos_wide_one_of`.
    pub fn signed_block_pos_wide_one_of(
        &mut self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.signed_block_pos_wide() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `block_pos`
    /// (wave27): minimal component encodings
    /// (wave14) and exact triple membership in one
    /// atomic read, because neither axis can be
    /// checked after the other has consumed the
    /// position. Overlong component or unlisted
    /// triple refuses whole (`pos` restored).
    /// Opt-in only; plain/canonical/bounded/one_of
    /// readers unchanged.
    pub fn block_pos_canonical_one_of(
        &mut self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.block_pos_canonical() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `signed_block_pos`;
    /// see `block_pos_canonical_one_of`.
    pub fn signed_block_pos_canonical_one_of(
        &mut self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        let start = self.pos;
        match self.signed_block_pos_canonical() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set `block_pos_wide`
    /// (i64 triples; wire components still
    /// Varint32/Varuint32).
    pub fn block_pos_wide_canonical_one_of(
        &mut self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.block_pos_wide_canonical() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical + allowed-set
    /// `signed_block_pos_wide`; see
    /// `block_pos_wide_canonical_one_of`.
    pub fn signed_block_pos_wide_canonical_one_of(
        &mut self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        let start = self.pos;
        match self.signed_block_pos_wide_canonical() {
            Some(p) if allowed.contains(&p) => Some(p),
            _ => { self.pos = start; None }
        }
    }
    /// Vec2: two little-endian f32. Failure is atomic.
    /// Wave39 speed: one bounds-checked 8/12-byte slice
    /// instead of a `bytes(4)` + array conversion per
    /// component. `bytes` failure leaves `pos` untouched,
    /// so the atomic contract needs no restore path; the
    /// array conversion of an exactly-sized slice cannot
    /// fail, and its (unreachable) error arm still restores
    /// `pos` rather than half-consuming the vector.
    pub fn vec2(&mut self) -> Option<(f32, f32)> {
        // Wave46: `fixed::<8>` (see there) -- the
        // wave39 single slice without the dynamic
        // `bytes(8)` + unreachable `try_into`
        // restore arm; failure leaves `pos`
        // untouched by construction.
        let b = self.fixed::<8>()?;
        Some((f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
              f32::from_le_bytes([b[4], b[5], b[6], b[7]])))
    }
    pub fn vec3(&mut self) -> Option<(f32, f32, f32)> {
        let b = self.fixed::<12>()?;
        Some((f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
              f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
              f32::from_le_bytes([b[8], b[9], b[10], b[11]])))
    }
    /// Finite-only `vec2` (wave11): a NaN/inf component
    /// rejects the whole vector atomically. Plain `vec2`
    /// is unchanged.
    pub fn vec2_finite(&mut self) -> Option<(f32, f32)> {
        let start = self.pos;
        match self.vec2() {
            Some((x, y)) if x.is_finite() && y.is_finite() => {
                Some((x, y))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Finite-only `vec3`; see `vec2_finite`.
    pub fn vec3_finite(&mut self) -> Option<(f32, f32, f32)> {
        let start = self.pos;
        match self.vec3() {
            Some((x, y, z))
                if x.is_finite() && y.is_finite() && z.is_finite() =>
            {
                Some((x, y, z))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Finite + per-component range-bounded `vec2`
    /// (wave18, mirror of
    /// `Writer::try_vec2_finite_bounded`): a
    /// non-finite/out-of-box component or bound
    /// rejects the whole vector atomically. Plain and
    /// finite-only readers unchanged.
    pub fn vec2_finite_bounded(
        &mut self, min: (f32, f32), max: (f32, f32),
    ) -> Option<(f32, f32)> {
        let start = self.pos;
        match self.vec2() {
            Some((x, y))
                if f32_in_range(x, min.0, max.0)
                    && f32_in_range(y, min.1, max.1) =>
            {
                Some((x, y))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Finite + per-component range-bounded `vec3`
    /// (float position box); see `vec2_finite_bounded`.
    pub fn vec3_finite_bounded(
        &mut self, min: (f32, f32, f32), max: (f32, f32, f32),
    ) -> Option<(f32, f32, f32)> {
        let start = self.pos;
        match self.vec3() {
            Some((x, y, z))
                if f32_in_range(x, min.0, max.0)
                    && f32_in_range(y, min.1, max.1)
                    && f32_in_range(z, min.2, max.2) =>
            {
                Some((x, y, z))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `vec2` reader (wave28, mirror
    /// of `Writer::try_vec2_one_of`): the whole
    /// tuple must be listed bit-exactly; a tuple
    /// whose components are each listed in some
    /// other tuple, an empty set, or truncation
    /// refuses the whole vector atomically (`pos`
    /// restored). Plain/finite/bounded readers
    /// unchanged.
    pub fn vec2_one_of(&mut self, allowed: &[(f32, f32)])
        -> Option<(f32, f32)>
    {
        let start = self.pos;
        match self.vec2() {
            Some(v) if vec2_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Allowed-set `vec3` reader; see
    /// `vec2_one_of`.
    pub fn vec3_one_of(
        &mut self, allowed: &[(f32, f32, f32)],
    ) -> Option<(f32, f32, f32)> {
        let start = self.pos;
        match self.vec3() {
            Some(v) if vec3_one_of(v, allowed) => Some(v),
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `vec2` reader: a listed
    /// tuple with a NaN/inf component still refuses
    /// the whole vector atomically.
    pub fn vec2_finite_one_of(
        &mut self, allowed: &[(f32, f32)],
    ) -> Option<(f32, f32)> {
        let start = self.pos;
        match self.vec2() {
            Some((x, y)) if x.is_finite() && y.is_finite()
                && vec2_one_of((x, y), allowed) =>
            {
                Some((x, y))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Finite + allowed-set `vec3` reader; see
    /// `vec2_finite_one_of`.
    pub fn vec3_finite_one_of(
        &mut self, allowed: &[(f32, f32, f32)],
    ) -> Option<(f32, f32, f32)> {
        let start = self.pos;
        match self.vec3() {
            Some((x, y, z)) if x.is_finite()
                && y.is_finite() && z.is_finite()
                && vec3_one_of((x, y, z), allowed) =>
            {
                Some((x, y, z))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Packet header (inverse of `Writer::packet`): one
    /// Varuint32, split into (packet id, sender sub-client,
    /// target sub-client). Bits above 13 are ignored, matching
    /// gophertunnel's Header.Read; a >5-byte header encoding is
    /// rejected (the old hand-rolled `varuint() & 0x3FF` dispatch
    /// accepted a 10-byte header aliasing a real packet id).
    /// Failure is atomic (`pos` restored).
    pub fn packet_header(&mut self) -> Option<(u32, u8, u8)> {
        let v = self.varuint32()?;
        Some((v & 0x3FF, ((v >> 10) & 0x3) as u8, ((v >> 12) & 0x3) as u8))
    }
    /// Strict `packet_header` (wave11): reserved bits
    /// above 13 must be zero, rejected atomically where
    /// `packet_header` ignores them (gophertunnel parity).
    /// Opt-in only; must not replace tolerant dispatch or
    /// the HeavyGate classifier without a spec check.
    pub fn packet_header_strict(&mut self) -> Option<(u32, u8, u8)> {
        let start = self.pos;
        match self.varuint32() {
            Some(v) if v >> 14 == 0 => Some((
                v & 0x3FF,
                ((v >> 10) & 0x3) as u8,
                ((v >> 12) & 0x3) as u8,
            )),
            _ => { self.pos = start; None }
        }
    }
    /// Canonical-only `packet_header` (wave14): minimal
    /// encoding required, reserved bits still ignored like
    /// `packet_header`. An overlong header inside 5 bytes
    /// refuses atomically. Opt-in only; must not replace
    /// tolerant dispatch or the HeavyGate classifier.
    pub fn packet_header_canonical(&mut self)
        -> Option<(u32, u8, u8)>
    {
        self.packet_header_inner(false, true, None)
    }
    /// Strict + canonical `packet_header`: reserved bits
    /// above 13 zero *and* minimal encoding, in one atomic
    /// read — the two axes could not be composed by
    /// chaining the wave11 readers (the first consumes).
    pub fn packet_header_strict_canonical(&mut self)
        -> Option<(u32, u8, u8)>
    {
        self.packet_header_inner(true, true, None)
    }
    /// Allowed-set `packet_header` (wave29): the
    /// packet id must be listed in `allowed` (exact
    /// id only, empty set refuses everything),
    /// refused atomically where `packet_header`
    /// would consume a hole id; reserved bits above
    /// 13 are still ignored and an overlong header
    /// inside 5 bytes still passes, as in
    /// `packet_header`. Opt-in only; must not
    /// replace tolerant dispatch or the HeavyGate
    /// classifier (wave7) without a per-phase spec
    /// check.
    pub fn packet_header_one_of(&mut self, allowed: &[u32])
        -> Option<(u32, u8, u8)>
    {
        self.packet_header_inner(false, false, Some(allowed))
    }
    /// Allowed-set + strict `packet_header`:
    /// listed id *and* reserved bits above 13 zero,
    /// in one atomic read.
    pub fn packet_header_strict_one_of(&mut self, allowed: &[u32])
        -> Option<(u32, u8, u8)>
    {
        self.packet_header_inner(true, false, Some(allowed))
    }
    /// Allowed-set + canonical `packet_header`:
    /// listed id *and* minimal encoding, in one
    /// atomic read; reserved bits still ignored.
    pub fn packet_header_canonical_one_of(
        &mut self, allowed: &[u32],
    ) -> Option<(u32, u8, u8)> {
        self.packet_header_inner(false, true, Some(allowed))
    }
    /// Allowed-set + strict + canonical
    /// `packet_header`: all three axes in one
    /// atomic read -- none of them can be chained
    /// after the fact, the first read consumes.
    pub fn packet_header_strict_canonical_one_of(
        &mut self, allowed: &[u32],
    ) -> Option<(u32, u8, u8)> {
        self.packet_header_inner(true, true, Some(allowed))
    }
    fn packet_header_inner(
        &mut self, strict: bool, canonical: bool,
        allowed: Option<&[u32]>,
    ) -> Option<(u32, u8, u8)> {
        let start = self.pos;
        match self.varuint32() {
            Some(v)
                if (!strict || v >> 14 == 0)
                    && (!canonical
                        || self.pos - start == varuint32_len(v))
                    && allowed.map_or(true, |a| {
                        a.contains(&(v & 0x3FF))
                    }) =>
            {
                Some((v & 0x3FF,
                      ((v >> 10) & 0x3) as u8,
                      ((v >> 12) & 0x3) as u8))
            }
            _ => { self.pos = start; None }
        }
    }
    /// Non-consuming `varuint32` lookahead for dispatch that
    /// must classify before committing to a parse: same
    /// 5-byte/u32 bound as the consuming read, `pos` never
    /// moves (success or failure), so the real read that
    /// follows sees identical bytes and cannot disagree.
    pub fn peek_varuint32(&self) -> Option<u32> {
        Reader { buf: self.buf, pos: self.pos }.varuint32()
    }
    /// Non-consuming `varint32` lookahead; see `peek_varuint32`.
    pub fn peek_varint32(&self) -> Option<i32> {
        Reader { buf: self.buf, pos: self.pos }.varint32()
    }
    /// Non-consuming `packet_header` lookahead; see
    /// `peek_varuint32`. Strict 32-bit like the consuming
    /// read: a 6-to-10-byte header peeks as `None`. It must
    /// NOT replace the HeavyGate classifier in packets.rs,
    /// which deliberately accepts wide-encoded headers
    /// fail-closed (delay only) — peeking `None` there and
    /// treating it as "not heavy" would let a wide-encoded
    /// heavy packet sail past the gate ungated.
    pub fn peek_packet_header(&self) -> Option<(u32, u8, u8)> {
        Reader { buf: self.buf, pos: self.pos }.packet_header()
    }
    /// Non-consuming genuine-64 lookahead (class A/E): same
    /// 10-byte bound as `varint64`, `pos` never moves, so
    /// dispatch on an actor/runtime id can classify before
    /// committing — and must not use `peek_varint32`, which
    /// refuses exactly the wide values class A keeps.
    pub fn peek_varint64(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }.varint64()
    }
    /// Non-consuming `varuint64` lookahead; see `peek_varint64`.
    pub fn peek_varuint64(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }.varuint64()
    }
    /// Non-consuming `count32` lookahead: size the
    /// allocation/loop from the peek, then consume with
    /// `count32_bounded` — peek and consume cannot disagree
    /// on the same bytes.
    pub fn peek_count32(&self) -> Option<usize> {
        Reader { buf: self.buf, pos: self.pos }.count32()
    }
    /// Non-consuming range-bounded lookaheads (wave10):
    /// classify an enum/range field before committing,
    /// with exactly the consuming reader's bound, so peek
    /// and consume cannot disagree on the same bytes.
    pub fn peek_varint32_bounded(&self, min: i32, max: i32)
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_bounded(min, max)
    }
    /// Non-consuming `varint32_wide_bounded` lookahead.
    pub fn peek_varint32_wide_bounded(&self, min: i64, max: i64)
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_wide_bounded(min, max)
    }
    /// Non-consuming `varuint32_bounded` lookahead.
    pub fn peek_varuint32_bounded(&self, min: u32, max: u32)
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_bounded(min, max)
    }
    /// Non-consuming `varuint32_wide_bounded` lookahead.
    pub fn peek_varuint32_wide_bounded(&self, min: u64, max: u64)
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_wide_bounded(min, max)
    }
    /// Non-consuming `count32_bounded` lookahead: peek
    /// with the same cap the consuming read will enforce.
    pub fn peek_count32_bounded(&self, max: usize) -> Option<usize> {
        Reader { buf: self.buf, pos: self.pos }.count32_bounded(max)
    }
    /// Non-consuming `count32_one_of` lookahead:
    /// classify a sparse count before committing to
    /// the allocation/loop it sizes, with exactly
    /// the consuming reader's set.
    pub fn peek_count32_one_of(&self, allowed: &[usize])
        -> Option<usize>
    {
        Reader { buf: self.buf, pos: self.pos }
            .count32_one_of(allowed)
    }
    /// Non-consuming strict lookaheads (wave11): exactly
    /// the consuming strict readers' bounds, `pos` never
    /// moves, so classify-before-commit cannot disagree
    /// with the parse that follows.
    pub fn peek_bool_strict(&self) -> Option<bool> {
        Reader { buf: self.buf, pos: self.pos }.bool_strict()
    }
    /// Non-consuming `bool_one_of` lookahead
    /// (wave33): classify a must-be-true/false
    /// flag before committing, with exactly the
    /// consuming reader's tolerance and set.
    pub fn peek_bool_one_of(&self, allowed: &[bool])
        -> Option<bool>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bool_one_of(allowed)
    }
    /// Non-consuming `bool_strict_one_of`
    /// lookahead; see `peek_bool_one_of`.
    pub fn peek_bool_strict_one_of(&self, allowed: &[bool])
        -> Option<bool>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bool_strict_one_of(allowed)
    }
    /// Non-consuming `packet_header_strict` lookahead.
    pub fn peek_packet_header_strict(&self)
        -> Option<(u32, u8, u8)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_strict()
    }
    /// Non-consuming `varuint32_canonical` lookahead.
    pub fn peek_varuint32_canonical(&self) -> Option<u32> {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_canonical()
    }
    /// Non-consuming `varint32_canonical` lookahead.
    pub fn peek_varint32_canonical(&self) -> Option<i32> {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_canonical()
    }
    /// Non-consuming `varuint64_canonical` lookahead.
    pub fn peek_varuint64_canonical(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }
            .varuint64_canonical()
    }
    /// Non-consuming `varint64_canonical` lookahead.
    pub fn peek_varint64_canonical(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }
            .varint64_canonical()
    }
    /// Non-consuming `lef32_finite` lookahead.
    pub fn peek_lef32_finite(&self) -> Option<f32> {
        Reader { buf: self.buf, pos: self.pos }.lef32_finite()
    }
    /// Non-consuming `vec2_finite` lookahead.
    pub fn peek_vec2_finite(&self) -> Option<(f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }.vec2_finite()
    }
    /// Non-consuming `vec3_finite` lookahead.
    pub fn peek_vec3_finite(&self) -> Option<(f32, f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }.vec3_finite()
    }
    /// Non-consuming capped framed-packet lookahead:
    /// classify/size from the peek, then consume with
    /// `framed_packet_bounded` under the same cap.
    pub fn peek_framed_packet_bounded(&self, max: usize)
        -> Option<&'a [u8]>
    {
        Reader { buf: self.buf, pos: self.pos }
            .framed_packet_bounded(max)
    }
    /// Non-consuming capped strict-string lookahead;
    /// see `peek_framed_packet_bounded`.
    pub fn peek_string_ref_bounded(&self, max: usize)
        -> Option<&'a str>
    {
        Reader { buf: self.buf, pos: self.pos }
            .string_ref_bounded(max)
    }
    /// Non-consuming canonical lookaheads (wave13): exactly
    /// the consuming canonical readers' bounds, `pos` never
    /// moves, so classify-before-commit cannot disagree
    /// with the parse that follows.
    pub fn peek_count32_canonical(&self) -> Option<usize> {
        Reader { buf: self.buf, pos: self.pos }
            .count32_canonical()
    }
    /// Non-consuming `count32_canonical_bounded` lookahead.
    pub fn peek_count32_canonical_bounded(&self, max: usize)
        -> Option<usize>
    {
        Reader { buf: self.buf, pos: self.pos }
            .count32_canonical_bounded(max)
    }
    /// Non-consuming `count32_canonical_one_of`
    /// lookahead.
    pub fn peek_count32_canonical_one_of(&self, allowed: &[usize])
        -> Option<usize>
    {
        Reader { buf: self.buf, pos: self.pos }
            .count32_canonical_one_of(allowed)
    }
    /// Non-consuming `framed_packet_canonical_bounded`
    /// lookahead; see `peek_framed_packet_bounded`.
    pub fn peek_framed_packet_canonical_bounded(&self, max: usize)
        -> Option<&'a [u8]>
    {
        Reader { buf: self.buf, pos: self.pos }
            .framed_packet_canonical_bounded(max)
    }
    /// Non-consuming `string_ref_canonical_bounded`
    /// lookahead; see `peek_string_ref_bounded`.
    pub fn peek_string_ref_canonical_bounded(&self, max: usize)
        -> Option<&'a str>
    {
        Reader { buf: self.buf, pos: self.pos }
            .string_ref_canonical_bounded(max)
    }
    /// Non-consuming lookaheads closing the wave14 gaps:
    /// exactly the consuming readers' bounds, `pos` never
    /// moves, so classify-before-commit cannot disagree
    /// with the parse that follows.
    pub fn peek_lef64_finite(&self) -> Option<f64> {
        Reader { buf: self.buf, pos: self.pos }.lef64_finite()
    }
    pub fn peek_varint32_wide_canonical(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_wide_canonical()
    }
    pub fn peek_varuint32_wide_canonical(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_wide_canonical()
    }
    pub fn peek_varint64_bounded(&self, min: i64, max: i64)
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint64_bounded(min, max)
    }
    pub fn peek_varuint64_bounded(&self, min: u64, max: u64)
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint64_bounded(min, max)
    }
    pub fn peek_varint32_canonical_bounded(&self, min: i32, max: i32)
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_canonical_bounded(min, max)
    }
    pub fn peek_varuint32_canonical_bounded(&self, min: u32, max: u32)
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_canonical_bounded(min, max)
    }
    pub fn peek_varint32_wide_canonical_bounded(
        &self, min: i64, max: i64,
    ) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_wide_canonical_bounded(min, max)
    }
    pub fn peek_varuint32_wide_canonical_bounded(
        &self, min: u64, max: u64,
    ) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_wide_canonical_bounded(min, max)
    }
    pub fn peek_varint64_canonical_bounded(&self, min: i64, max: i64)
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint64_canonical_bounded(min, max)
    }
    pub fn peek_varuint64_canonical_bounded(&self, min: u64, max: u64)
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint64_canonical_bounded(min, max)
    }
    pub fn peek_block_pos_canonical(&self)
        -> Option<(i32, i32, i32)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_canonical()
    }
    pub fn peek_signed_block_pos_canonical(&self)
        -> Option<(i32, i32, i32)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_canonical()
    }
    pub fn peek_block_pos_wide_canonical(&self)
        -> Option<(i64, i64, i64)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_wide_canonical()
    }
    pub fn peek_signed_block_pos_wide_canonical(&self)
        -> Option<(i64, i64, i64)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide_canonical()
    }
    pub fn peek_packet_header_canonical(&self)
        -> Option<(u32, u8, u8)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_canonical()
    }
    pub fn peek_packet_header_strict_canonical(&self)
        -> Option<(u32, u8, u8)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_strict_canonical()
    }
    pub fn peek_packet_header_one_of(&self, allowed: &[u32])
        -> Option<(u32, u8, u8)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_one_of(allowed)
    }
    pub fn peek_packet_header_strict_one_of(
        &self, allowed: &[u32],
    ) -> Option<(u32, u8, u8)> {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_strict_one_of(allowed)
    }
    pub fn peek_packet_header_canonical_one_of(
        &self, allowed: &[u32],
    ) -> Option<(u32, u8, u8)> {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_canonical_one_of(allowed)
    }
    pub fn peek_packet_header_strict_canonical_one_of(
        &self, allowed: &[u32],
    ) -> Option<(u32, u8, u8)> {
        Reader { buf: self.buf, pos: self.pos }
            .packet_header_strict_canonical_one_of(allowed)
    }
    pub fn peek_framed_packet(&self) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }.framed_packet()
    }
    pub fn peek_framed_packet_canonical(&self) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .framed_packet_canonical()
    }
    pub fn peek_bytes32_bounded(&self, max: usize)
        -> Option<&'a [u8]>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bytes32_bounded(max)
    }
    pub fn peek_bytes32_canonical_bounded(&self, max: usize)
        -> Option<&'a [u8]>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bytes32_canonical_bounded(max)
    }
    /// Non-consuming allowed-set lookahead
    /// (wave32); see `framed_packet_one_of`. `pos`
    /// never moves, so classify-before-commit
    /// cannot disagree with the consuming read
    /// that follows.
    pub fn peek_framed_packet_one_of(
        &self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .framed_packet_one_of(allowed)
    }
    /// Non-consuming `framed_packet_canonical_one_of`
    /// lookahead; see `peek_framed_packet_one_of`.
    pub fn peek_framed_packet_canonical_one_of(
        &self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .framed_packet_canonical_one_of(allowed)
    }
    /// Non-consuming `bytes32_one_of` lookahead;
    /// see `peek_framed_packet_one_of`.
    pub fn peek_bytes32_one_of(
        &self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .bytes32_one_of(allowed)
    }
    /// Non-consuming `bytes32_canonical_one_of`
    /// lookahead; see `peek_framed_packet_one_of`.
    pub fn peek_bytes32_canonical_one_of(
        &self, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .bytes32_canonical_one_of(allowed)
    }
    pub fn peek_string_ref(&self) -> Option<&'a str> {
        Reader { buf: self.buf, pos: self.pos }.string_ref()
    }
    pub fn peek_string_ref_canonical(&self) -> Option<&'a str> {
        Reader { buf: self.buf, pos: self.pos }
            .string_ref_canonical()
    }
    /// Non-consuming allowed-set lookahead (wave24);
    /// see `string_ref_one_of`. `pos` never moves,
    /// so classify-before-commit cannot disagree
    /// with the consuming read that follows.
    pub fn peek_string_ref_one_of(&self, allowed: &[&str])
        -> Option<&'a str>
    {
        Reader { buf: self.buf, pos: self.pos }
            .string_ref_one_of(allowed)
    }
    /// Non-consuming `string_ref_canonical_one_of`
    /// lookahead; see `peek_string_ref_one_of`.
    pub fn peek_string_ref_canonical_one_of(
        &self, allowed: &[&str],
    ) -> Option<&'a str> {
        Reader { buf: self.buf, pos: self.pos }
            .string_ref_canonical_one_of(allowed)
    }
    /// Non-consuming allowed-set lookahead (wave25);
    /// see `varint32_one_of`. `pos` never moves,
    /// so classify-before-commit cannot disagree
    /// with the consuming read that follows.
    pub fn peek_varint32_one_of(&self, allowed: &[i32])
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_one_of(allowed)
    }
    /// Non-consuming `varuint32_one_of` lookahead.
    pub fn peek_varuint32_one_of(&self, allowed: &[u32])
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_one_of(allowed)
    }
    /// Non-consuming `varint32_wide_one_of` lookahead.
    pub fn peek_varint32_wide_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_wide_one_of(allowed)
    }
    /// Non-consuming `varuint32_wide_one_of` lookahead.
    pub fn peek_varuint32_wide_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_wide_one_of(allowed)
    }
    /// Non-consuming `varint64_one_of` lookahead.
    pub fn peek_varint64_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint64_one_of(allowed)
    }
    /// Non-consuming `varuint64_one_of` lookahead.
    pub fn peek_varuint64_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint64_one_of(allowed)
    }
    /// Non-consuming `varint32_canonical_one_of`
    /// lookahead; see `peek_varint32_one_of`.
    pub fn peek_varint32_canonical_one_of(&self, allowed: &[i32])
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_canonical_one_of(allowed)
    }
    /// Non-consuming `varuint32_canonical_one_of`
    /// lookahead.
    pub fn peek_varuint32_canonical_one_of(&self, allowed: &[u32])
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_canonical_one_of(allowed)
    }
    /// Non-consuming `varint32_wide_canonical_one_of`
    /// lookahead.
    pub fn peek_varint32_wide_canonical_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint32_wide_canonical_one_of(allowed)
    }
    /// Non-consuming `varuint32_wide_canonical_one_of`
    /// lookahead.
    pub fn peek_varuint32_wide_canonical_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint32_wide_canonical_one_of(allowed)
    }
    /// Non-consuming `varint64_canonical_one_of`
    /// lookahead.
    pub fn peek_varint64_canonical_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varint64_canonical_one_of(allowed)
    }
    /// Non-consuming `varuint64_canonical_one_of`
    /// lookahead.
    pub fn peek_varuint64_canonical_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .varuint64_canonical_one_of(allowed)
    }
    /// Non-consuming plain-reader lookaheads (wave15):
    /// peeks existed for the strict/canonical/bounded/
    /// finite variants but not the plain tolerant readers,
    /// so classify-before-commit on a plain field meant
    /// hand-cloning `Reader` at the call site. Exactly
    /// the consuming readers' tolerance (overlong varints
    /// and nonzero bools still peek as values), `pos`
    /// never moves, so peek and consume cannot disagree.
    pub fn peek_bool(&self) -> Option<bool> {
        Reader { buf: self.buf, pos: self.pos }.bool()
    }
    pub fn peek_i8(&self) -> Option<i8> {
        Reader { buf: self.buf, pos: self.pos }.i8()
    }
    pub fn peek_varint32_wide(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }.varint32_wide()
    }
    pub fn peek_varuint32_wide(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }.varuint32_wide()
    }
    pub fn peek_bytes(&self, n: usize) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }.bytes(n)
    }
    /// Non-consuming `bytes_one_of` lookahead
    /// (wave34): classify a fixed magic/sentinel
    /// before committing, with exactly the
    /// consuming reader's width and set. `pos`
    /// never moves.
    pub fn peek_bytes_one_of(
        &self, n: usize, allowed: &[&[u8]],
    ) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .bytes_one_of(n, allowed)
    }
    pub fn peek_bytes32(&self) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }.bytes32()
    }
    pub fn peek_bytes32_canonical(&self) -> Option<&'a [u8]> {
        Reader { buf: self.buf, pos: self.pos }
            .bytes32_canonical()
    }
    pub fn peek_block_pos(&self) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }.block_pos()
    }
    pub fn peek_signed_block_pos(&self)
        -> Option<(i32, i32, i32)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos()
    }
    pub fn peek_block_pos_wide(&self) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }.block_pos_wide()
    }
    pub fn peek_signed_block_pos_wide(&self)
        -> Option<(i64, i64, i64)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide()
    }
    pub fn peek_vec2(&self) -> Option<(f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }.vec2()
    }
    pub fn peek_vec3(&self) -> Option<(f32, f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }.vec3()
    }
    pub fn peek_uuid(&self) -> Option<[u8; 16]> {
        Reader { buf: self.buf, pos: self.pos }.uuid()
    }
    /// Non-consuming `uuid_one_of` lookahead
    /// (wave31): classify an identity against the
    /// known set before committing, with exactly
    /// the consuming reader's set.
    pub fn peek_uuid_one_of(&self, allowed: &[[u8; 16]])
        -> Option<[u8; 16]>
    {
        Reader { buf: self.buf, pos: self.pos }
            .uuid_one_of(allowed)
    }
    /// Non-consuming range-bounded position lookaheads
    /// (wave15): classify a coordinate triple against
    /// the world box before committing, with exactly the
    /// consuming bounded readers' bounds.
    pub fn peek_block_pos_bounded(
        &self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_bounded(min, max)
    }
    pub fn peek_signed_block_pos_bounded(
        &self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_bounded(min, max)
    }
    pub fn peek_block_pos_wide_bounded(
        &self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_wide_bounded(min, max)
    }
    pub fn peek_signed_block_pos_wide_bounded(
        &self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide_bounded(min, max)
    }
    /// Non-consuming canonical + range-bounded position
    /// lookaheads (wave16): classify a coordinate triple
    /// against both strictness axes before committing,
    /// with exactly the consuming readers' bounds, so
    /// peek and consume cannot disagree on the same bytes.
    pub fn peek_block_pos_canonical_bounded(
        &self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_canonical_bounded(min, max)
    }
    pub fn peek_signed_block_pos_canonical_bounded(
        &self, min: (i32, i32, i32), max: (i32, i32, i32),
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_canonical_bounded(min, max)
    }
    pub fn peek_block_pos_wide_canonical_bounded(
        &self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_wide_canonical_bounded(min, max)
    }
    pub fn peek_signed_block_pos_wide_canonical_bounded(
        &self, min: (i64, i64, i64), max: (i64, i64, i64),
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide_canonical_bounded(min, max)
    }
    /// Non-consuming allowed-set position
    /// lookaheads (wave27): classify a coordinate
    /// triple against the anchor set (and, for the
    /// canonical forms, minimal component widths)
    /// before committing, with exactly the
    /// consuming one_of readers' membership, so
    /// peek and consume cannot disagree.
    pub fn peek_block_pos_one_of(
        &self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_one_of(allowed)
    }
    pub fn peek_signed_block_pos_one_of(
        &self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_one_of(allowed)
    }
    pub fn peek_block_pos_wide_one_of(
        &self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_wide_one_of(allowed)
    }
    pub fn peek_signed_block_pos_wide_one_of(
        &self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide_one_of(allowed)
    }
    pub fn peek_block_pos_canonical_one_of(
        &self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_canonical_one_of(allowed)
    }
    pub fn peek_signed_block_pos_canonical_one_of(
        &self, allowed: &[(i32, i32, i32)],
    ) -> Option<(i32, i32, i32)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_canonical_one_of(allowed)
    }
    pub fn peek_block_pos_wide_canonical_one_of(
        &self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .block_pos_wide_canonical_one_of(allowed)
    }
    pub fn peek_signed_block_pos_wide_canonical_one_of(
        &self, allowed: &[(i64, i64, i64)],
    ) -> Option<(i64, i64, i64)> {
        Reader { buf: self.buf, pos: self.pos }
            .signed_block_pos_wide_canonical_one_of(allowed)
    }
    /// Non-consuming fixed-width lookaheads (wave17):
    /// wave15 added plain peeks for the varint/position/
    /// vec families but skipped every fixed-width
    /// reader, so classify-before-commit on a plain
    /// le/be field still meant hand-cloning `Reader`.
    /// Exactly the consuming readers' tolerance
    /// (bit-exact floats, NaN payloads included), `pos`
    /// never moves, so peek and consume cannot disagree.
    pub fn peek_le16(&self) -> Option<u16> {
        Reader { buf: self.buf, pos: self.pos }.le16()
    }
    pub fn peek_lei16(&self) -> Option<i16> {
        Reader { buf: self.buf, pos: self.pos }.lei16()
    }
    pub fn peek_le32(&self) -> Option<u32> {
        Reader { buf: self.buf, pos: self.pos }.le32()
    }
    pub fn peek_lei32(&self) -> Option<i32> {
        Reader { buf: self.buf, pos: self.pos }.lei32()
    }
    pub fn peek_le64(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }.le64()
    }
    pub fn peek_lei64(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }.lei64()
    }
    pub fn peek_lef32(&self) -> Option<f32> {
        Reader { buf: self.buf, pos: self.pos }.lef32()
    }
    pub fn peek_lef64(&self) -> Option<f64> {
        Reader { buf: self.buf, pos: self.pos }.lef64()
    }
    pub fn peek_be16(&self) -> Option<u16> {
        Reader { buf: self.buf, pos: self.pos }.be16()
    }
    pub fn peek_bei16(&self) -> Option<i16> {
        Reader { buf: self.buf, pos: self.pos }.bei16()
    }
    pub fn peek_be32(&self) -> Option<u32> {
        Reader { buf: self.buf, pos: self.pos }.be32()
    }
    pub fn peek_bei32(&self) -> Option<i32> {
        Reader { buf: self.buf, pos: self.pos }.bei32()
    }
    pub fn peek_be64(&self) -> Option<u64> {
        Reader { buf: self.buf, pos: self.pos }.be64()
    }
    pub fn peek_bei64(&self) -> Option<i64> {
        Reader { buf: self.buf, pos: self.pos }.bei64()
    }
    pub fn peek_bef32(&self) -> Option<f32> {
        Reader { buf: self.buf, pos: self.pos }.bef32()
    }
    pub fn peek_bef64(&self) -> Option<f64> {
        Reader { buf: self.buf, pos: self.pos }.bef64()
    }
    /// Non-consuming `bef32_finite` lookahead: same
    /// finite bound as the consuming reader.
    pub fn peek_bef32_finite(&self) -> Option<f32> {
        Reader { buf: self.buf, pos: self.pos }.bef32_finite()
    }
    /// Non-consuming `bef64_finite` lookahead.
    pub fn peek_bef64_finite(&self) -> Option<f64> {
        Reader { buf: self.buf, pos: self.pos }.bef64_finite()
    }
    /// Non-consuming finite + range-bounded float
    /// lookaheads (wave18): classify a float field or
    /// position vector against its box before
    /// committing, with exactly the consuming bounded
    /// readers' bounds, so peek and consume cannot
    /// disagree on the same bytes. `pos` never moves.
    pub fn peek_lef32_finite_bounded(&self, min: f32, max: f32)
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef32_finite_bounded(min, max)
    }
    pub fn peek_lef64_finite_bounded(&self, min: f64, max: f64)
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef64_finite_bounded(min, max)
    }
    pub fn peek_bef32_finite_bounded(&self, min: f32, max: f32)
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef32_finite_bounded(min, max)
    }
    pub fn peek_bef64_finite_bounded(&self, min: f64, max: f64)
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef64_finite_bounded(min, max)
    }
    pub fn peek_vec2_finite_bounded(
        &self, min: (f32, f32), max: (f32, f32),
    ) -> Option<(f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }
            .vec2_finite_bounded(min, max)
    }
    pub fn peek_vec3_finite_bounded(
        &self, min: (f32, f32, f32), max: (f32, f32, f32),
    ) -> Option<(f32, f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }
            .vec3_finite_bounded(min, max)
    }
    /// Non-consuming allowed-set float/vec
    /// lookaheads (wave28): classify a float field
    /// or anchor vector against its set before
    /// committing, with exactly the consuming
    /// one_of readers' bit-exact membership, so
    /// peek and consume cannot disagree on the same
    /// bytes. `pos` never moves.
    pub fn peek_lef32_one_of(&self, allowed: &[f32])
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef32_one_of(allowed)
    }
    pub fn peek_lef64_one_of(&self, allowed: &[f64])
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef64_one_of(allowed)
    }
    pub fn peek_bef32_one_of(&self, allowed: &[f32])
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef32_one_of(allowed)
    }
    pub fn peek_bef64_one_of(&self, allowed: &[f64])
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef64_one_of(allowed)
    }
    pub fn peek_lef32_finite_one_of(&self, allowed: &[f32])
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef32_finite_one_of(allowed)
    }
    pub fn peek_lef64_finite_one_of(&self, allowed: &[f64])
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lef64_finite_one_of(allowed)
    }
    pub fn peek_bef32_finite_one_of(&self, allowed: &[f32])
        -> Option<f32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef32_finite_one_of(allowed)
    }
    pub fn peek_bef64_finite_one_of(&self, allowed: &[f64])
        -> Option<f64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bef64_finite_one_of(allowed)
    }
    pub fn peek_vec2_one_of(&self, allowed: &[(f32, f32)])
        -> Option<(f32, f32)>
    {
        Reader { buf: self.buf, pos: self.pos }
            .vec2_one_of(allowed)
    }
    pub fn peek_vec3_one_of(
        &self, allowed: &[(f32, f32, f32)],
    ) -> Option<(f32, f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }
            .vec3_one_of(allowed)
    }
    pub fn peek_vec2_finite_one_of(
        &self, allowed: &[(f32, f32)],
    ) -> Option<(f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }
            .vec2_finite_one_of(allowed)
    }
    pub fn peek_vec3_finite_one_of(
        &self, allowed: &[(f32, f32, f32)],
    ) -> Option<(f32, f32, f32)> {
        Reader { buf: self.buf, pos: self.pos }
            .vec3_finite_one_of(allowed)
    }
    /// Non-consuming range-bounded fixed-width
    /// lookaheads (wave19): classify a fixed-width
    /// field against its range before committing,
    /// with exactly the consuming bounded readers'
    /// bounds, so peek and consume cannot disagree
    /// on the same bytes. `pos` never moves.
    pub fn peek_u8_bounded(&self, min: u8, max: u8)
        -> Option<u8>
    {
        Reader { buf: self.buf, pos: self.pos }
            .u8_bounded(min, max)
    }
    /// Non-consuming `i8_bounded` lookahead.
    pub fn peek_i8_bounded(&self, min: i8, max: i8)
        -> Option<i8>
    {
        Reader { buf: self.buf, pos: self.pos }
            .i8_bounded(min, max)
    }
    /// Non-consuming `le16_bounded` lookahead.
    pub fn peek_le16_bounded(&self, min: u16, max: u16)
        -> Option<u16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le16_bounded(min, max)
    }
    /// Non-consuming `lei16_bounded` lookahead.
    pub fn peek_lei16_bounded(&self, min: i16, max: i16)
        -> Option<i16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei16_bounded(min, max)
    }
    /// Non-consuming `le32_bounded` lookahead.
    pub fn peek_le32_bounded(&self, min: u32, max: u32)
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le32_bounded(min, max)
    }
    /// Non-consuming `lei32_bounded` lookahead.
    pub fn peek_lei32_bounded(&self, min: i32, max: i32)
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei32_bounded(min, max)
    }
    /// Non-consuming `le64_bounded` lookahead.
    pub fn peek_le64_bounded(&self, min: u64, max: u64)
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le64_bounded(min, max)
    }
    /// Non-consuming `lei64_bounded` lookahead.
    pub fn peek_lei64_bounded(&self, min: i64, max: i64)
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei64_bounded(min, max)
    }
    /// Non-consuming `be16_bounded` lookahead.
    pub fn peek_be16_bounded(&self, min: u16, max: u16)
        -> Option<u16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be16_bounded(min, max)
    }
    /// Non-consuming `bei16_bounded` lookahead.
    pub fn peek_bei16_bounded(&self, min: i16, max: i16)
        -> Option<i16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei16_bounded(min, max)
    }
    /// Non-consuming `be32_bounded` lookahead.
    pub fn peek_be32_bounded(&self, min: u32, max: u32)
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be32_bounded(min, max)
    }
    /// Non-consuming `bei32_bounded` lookahead.
    pub fn peek_bei32_bounded(&self, min: i32, max: i32)
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei32_bounded(min, max)
    }
    /// Non-consuming `be64_bounded` lookahead.
    pub fn peek_be64_bounded(&self, min: u64, max: u64)
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be64_bounded(min, max)
    }
    /// Non-consuming `bei64_bounded` lookahead.
    pub fn peek_bei64_bounded(&self, min: i64, max: i64)
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei64_bounded(min, max)
    }
    /// Non-consuming allowed-set fixed-width
    /// lookaheads (wave26): classify a fixed-width
    /// field against its allowed set before
    /// committing, with exactly the consuming
    /// one_of readers' membership, so peek and
    /// consume cannot disagree on the same bytes.
    /// `pos` never moves.
    pub fn peek_u8_one_of(&self, allowed: &[u8])
        -> Option<u8>
    {
        Reader { buf: self.buf, pos: self.pos }
            .u8_one_of(allowed)
    }
    /// Non-consuming `i8_one_of` lookahead.
    pub fn peek_i8_one_of(&self, allowed: &[i8])
        -> Option<i8>
    {
        Reader { buf: self.buf, pos: self.pos }
            .i8_one_of(allowed)
    }
    /// Non-consuming `le16_one_of` lookahead.
    pub fn peek_le16_one_of(&self, allowed: &[u16])
        -> Option<u16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le16_one_of(allowed)
    }
    /// Non-consuming `lei16_one_of` lookahead.
    pub fn peek_lei16_one_of(&self, allowed: &[i16])
        -> Option<i16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei16_one_of(allowed)
    }
    /// Non-consuming `le32_one_of` lookahead.
    pub fn peek_le32_one_of(&self, allowed: &[u32])
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le32_one_of(allowed)
    }
    /// Non-consuming `lei32_one_of` lookahead.
    pub fn peek_lei32_one_of(&self, allowed: &[i32])
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei32_one_of(allowed)
    }
    /// Non-consuming `le64_one_of` lookahead.
    pub fn peek_le64_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .le64_one_of(allowed)
    }
    /// Non-consuming `lei64_one_of` lookahead.
    pub fn peek_lei64_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .lei64_one_of(allowed)
    }
    /// Non-consuming `be16_one_of` lookahead.
    pub fn peek_be16_one_of(&self, allowed: &[u16])
        -> Option<u16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be16_one_of(allowed)
    }
    /// Non-consuming `bei16_one_of` lookahead.
    pub fn peek_bei16_one_of(&self, allowed: &[i16])
        -> Option<i16>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei16_one_of(allowed)
    }
    /// Non-consuming `be32_one_of` lookahead.
    pub fn peek_be32_one_of(&self, allowed: &[u32])
        -> Option<u32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be32_one_of(allowed)
    }
    /// Non-consuming `bei32_one_of` lookahead.
    pub fn peek_bei32_one_of(&self, allowed: &[i32])
        -> Option<i32>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei32_one_of(allowed)
    }
    /// Non-consuming `be64_one_of` lookahead.
    pub fn peek_be64_one_of(&self, allowed: &[u64])
        -> Option<u64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .be64_one_of(allowed)
    }
    /// Non-consuming `bei64_one_of` lookahead.
    pub fn peek_bei64_one_of(&self, allowed: &[i64])
        -> Option<i64>
    {
        Reader { buf: self.buf, pos: self.pos }
            .bei64_one_of(allowed)
    }
}

/// Empty compound, valid in both NBT flavours used here by
/// coincidence of layout: network NBT (StartGame property data)
/// parses it as tag 0x0A + varuint empty root name + end 0x00;
/// little-endian disk NBT (block-state hash) as 0x0A + u16-LE
/// empty root name, with entries/end following. Do not extend
/// this constant into a non-empty compound for either flavour
/// without checking which length encoding that flavour uses.
pub const EMPTY_NBT: &[u8] = &[0x0A, 0x00, 0x00];

/// BH-laneQ: streaming FNV-1a sink. `block_hash` used to build the
/// whole NBT byte string in a fresh Vec (plus a sorted-refs Vec)
/// only to hash it; registry construction hashes every block state.
struct Fnv1a(u32);

impl Fnv1a {
    fn byte(&mut self, b: u8) {
        self.0 ^= b as u32;
        self.0 = self.0.wrapping_mul(0x0100_0193);
    }
    fn bytes(&mut self, bs: &[u8]) {
        for &b in bs {
            self.byte(b);
        }
    }
    fn nbt_string(&mut self, s: &str) {
        let b = nbt_truncate(s);
        self.bytes(&(b.len() as u16).to_le_bytes());
        self.bytes(b);
    }
}

/// NBT string body capped at the u16 length limit. Truncation
/// instead of the old release-build wrap, where the prefix said
/// len % 65536 but every byte was written/hashed — bytes of no
/// valid NBT at all. The cut backs up to a UTF-8 char boundary:
/// a byte-wise cut at 65535 could split a multi-byte char and
/// leave an invalid UTF-8 NBT string whose prefix still agreed
/// with its body. Valid (<= 65535-byte) inputs are untouched, so
/// existing runtime ids do not move.
fn nbt_truncate(s: &str) -> &[u8] {
    truncate_utf8(s, u16::MAX as usize)
}

/// FNV-1a 32 hash of the block state's little-endian NBT = runtime ID.
/// states: (name, tag, encoded value bytes), sorted by name like Python.
/// Precondition: each (tag, value) pair is a well-formed NBT payload
/// as produced by `state_str`/`state_byte`/`state_int`; raw malformed
/// pairs (e.g. tag 0, a value length disagreeing with its tag) hash
/// as-is and are not sanitized.
pub fn block_hash(name: &str, states: &[(String, u8, Vec<u8>)]) -> i32 {
    let mut h = Fnv1a(0x811C_9DC5);
    h.bytes(&[0x0A, 0x00, 0x00]);
    h.byte(0x08); h.nbt_string("name"); h.nbt_string(name);
    h.byte(0x0A); h.nbt_string("states");
    // BH-laneQ: states are almost always already name-sorted (the
    // registry builds them that way); only allocate+sort when not.
    // Sort key is (name, tag, value), not name alone: duplicate
    // names (invalid NBT, but constructible) used to hash in input
    // order, so the same state set got different runtime ids
    // depending on construction order. Unique names: unchanged.
    fn key<'a>(s: &'a (String, u8, Vec<u8>)) -> (&'a String, u8, &'a Vec<u8>) {
        (&s.0, s.1, &s.2)
    }
    if states.windows(2).all(|w| key(&w[0]) <= key(&w[1])) {
        for (k, tag, val) in states {
            h.byte(*tag); h.nbt_string(k); h.bytes(val);
        }
    } else if states.len() <= 16 {
        // Wave38: a block has a handful of states;
        // insertion-sort indices on the stack
        // instead of heap-allocating sorted refs
        // for every unsorted list. Same key and
        // order as the Vec path below.
        let mut idx = [0usize; 16];
        for (i, slot) in idx.iter_mut().enumerate()
            .take(states.len())
        {
            *slot = i;
        }
        for i in 1..states.len() {
            let mut j = i;
            while j > 0
                && key(&states[idx[j - 1]])
                    > key(&states[idx[j]])
            {
                idx.swap(j - 1, j);
                j -= 1;
            }
        }
        for &i in &idx[..states.len()] {
            let (k, tag, val) = &states[i];
            h.byte(*tag); h.nbt_string(k); h.bytes(val);
        }
    } else {
        let mut sorted: Vec<_> = states.iter().collect();
        sorted.sort_by(|a, b| key(a).cmp(&key(b)));
        for (k, tag, val) in sorted {
            h.byte(*tag); h.nbt_string(k); h.bytes(val);
        }
    }
    h.bytes(&[0x00, 0x00]);
    h.0 as i32
}

/// NBT string state (tag 8). Values over the u16 NBT length limit
/// are truncated at a UTF-8 char boundary (see `nbt_truncate`) so
/// prefix, body, and UTF-8 validity always agree (the old code
/// wrapped the prefix in release builds).
pub fn state_str(v: &str) -> (u8, Vec<u8>) {
    let body = nbt_truncate(v);
    let mut b = Vec::with_capacity(2 + body.len());
    b.extend_from_slice(&(body.len() as u16).to_le_bytes());
    b.extend_from_slice(body);
    (8, b)
}
/// NBT byte state (tag 1): low 8 bits of `v` (wrapping, by design).
pub fn state_byte(v: i64) -> (u8, Vec<u8>) { (1, vec![(v & 0xFF) as u8]) }
/// NBT int state (tag 3): low 32 bits of `v` (wrapping, by design).
pub fn state_int(v: i64) -> (u8, Vec<u8>) { (3, (v as i32).to_le_bytes().to_vec()) }

/// Checked `state_str` (wave20) for unvalidated values:
/// `None` past the u16 NBT length limit instead of
/// truncating into a shorter valid-looking string state
/// that hashes to another block state's runtime id.
/// In-range bytes identical to `state_str`.
pub fn try_state_str(v: &str) -> Option<(u8, Vec<u8>)> {
    if v.len() > u16::MAX as usize { return None; }
    Some(state_str(v))
}
/// Checked `state_byte`: `None` outside the signed-byte
/// tag's i8 range instead of wrapping (`256` -> byte `0`,
/// aliasing the real `0` state in `block_hash`).
/// `128..=255` also refuse: they would encode as the
/// negative bytes `-128..=-1`, so accepting them would
/// keep two distinct inputs aliasing one encoding — a
/// caller holding an unsigned byte converts explicitly.
/// In-range bytes identical to `state_byte`.
pub fn try_state_byte(v: i64) -> Option<(u8, Vec<u8>)> {
    i8::try_from(v).ok().map(|_| state_byte(v))
}
/// Checked `state_int`: `None` outside i32 range instead
/// of wrapping (`2^32` -> int `0`); see `try_state_byte`.
/// In-range bytes identical to `state_int`.
pub fn try_state_int(v: i64) -> Option<(u8, Vec<u8>)> {
    i32::try_from(v).ok().map(|_| state_int(v))
}

/// Range-bounded `try_state_byte` (wave22): `None`
/// outside the inclusive caller range — the state's
/// own range (e.g. age `0..=7`), not just the tag's —
/// so a representable-but-impossible value cannot
/// hash to a runtime id no registry contains. Empty
/// range (`min > max`) refuses everything. Bounds
/// wider than i8 never widen the tag: `128` refuses
/// even under `max == 255`, exactly as
/// `try_state_byte` refuses it, so the aliasing
/// wave20 closed cannot reopen through the bounds.
/// In-range bytes identical to `try_state_byte`.
pub fn try_state_byte_bounded(
    v: i64, min: i64, max: i64,
) -> Option<(u8, Vec<u8>)> {
    if v < min || v > max { return None; }
    try_state_byte(v)
}
/// Range-bounded `try_state_int`; see
/// `try_state_byte_bounded` (bounds past i32 likewise
/// never widen the tag).
pub fn try_state_int_bounded(
    v: i64, min: i64, max: i64,
) -> Option<(u8, Vec<u8>)> {
    if v < min || v > max { return None; }
    try_state_int(v)
}
/// Length-capped `try_state_str`: `None` past the
/// caller cap (a facing string has no business at
/// 400 bytes), and still `None` past the u16 NBT
/// limit even under a larger cap — the cap narrows
/// `try_state_str`, never widens it. `max == 0`
/// admits only the empty string. In-cap bytes
/// identical to `try_state_str`.
pub fn try_state_str_bounded(
    v: &str, max: usize,
) -> Option<(u8, Vec<u8>)> {
    if v.len() > max { return None; }
    try_state_str(v)
}
/// Allowed-set `try_state_byte` for enum states whose
/// values are not a contiguous range: `None` unless
/// `v` is listed. Empty set refuses everything;
/// duplicate entries are harmless. A listed value
/// outside i8 still refuses (the set narrows
/// `try_state_byte`, never widens it). Listed
/// in-range bytes identical to `try_state_byte`.
pub fn try_state_byte_one_of(
    v: i64, allowed: &[i64],
) -> Option<(u8, Vec<u8>)> {
    if !allowed.contains(&v) { return None; }
    try_state_byte(v)
}
/// Allowed-set `try_state_int`; see
/// `try_state_byte_one_of`.
pub fn try_state_int_one_of(
    v: i64, allowed: &[i64],
) -> Option<(u8, Vec<u8>)> {
    if !allowed.contains(&v) { return None; }
    try_state_int(v)
}
/// Allowed-set `try_state_str` for enum states
/// (facing `north|south|east|west`): `None` unless
/// `v` is listed exactly — no case folding, no
/// prefix match, so `"North"` / `"northh"` refuse
/// instead of hashing an impossible state. Empty set
/// refuses everything; a listed value past the u16
/// limit still refuses. Listed in-range bytes
/// identical to `try_state_str`.
pub fn try_state_str_one_of(
    v: &str, allowed: &[&str],
) -> Option<(u8, Vec<u8>)> {
    if !allowed.contains(&v) { return None; }
    try_state_str(v)
}

/// Checked `block_hash` (wave21) for unvalidated names /
/// states: `None` instead of hashing NBT that cannot
/// exist. Refuses a block name or state key past the
/// u16 NBT length limit (plain form truncates, aliasing
/// the truncated state's runtime id), duplicate state
/// names (invalid compound; plain form hashes them
/// order-independently), and any (tag, value) pair
/// `try_state_*` could not have produced: tag other
/// than 1/3/8, tag 1 payload != 1 byte, tag 3 payload
/// != 4 bytes, tag 8 payload without an exact u16-LE
/// length prefix over a valid-UTF-8 body. Every
/// well-formed input hashes identically to
/// `block_hash`, including unsorted state order.
pub fn try_block_hash(
    name: &str, states: &[(String, u8, Vec<u8>)],
) -> Option<i32> {
    try_block_hash_bounded(name, states, usize::MAX)
}

/// `try_block_hash` with a caller-chosen cap on the
/// state count, for unvalidated input where hashing an
/// unbounded state list is itself the cost to refuse.
/// The cap is checked before any name/payload work, so
/// an over-cap list is refused without scanning it;
/// `max_states == 0` admits only the stateless hash.
pub fn try_block_hash_bounded(
    name: &str, states: &[(String, u8, Vec<u8>)],
    max_states: usize,
) -> Option<i32> {
    if states.len() > max_states { return None; }
    if name.len() > u16::MAX as usize { return None; }
    // Wave38: duplicate keys are adjacent when
    // the input is already name-sorted (the
    // registry order); only genuinely unsorted
    // input pays the allocate+sort.
    let duplicate =
        if states.windows(2).all(|w| w[0].0 <= w[1].0) {
            states.windows(2).any(|w| w[0].0 == w[1].0)
        } else {
            let mut keys: Vec<&str> = states.iter()
                .map(|(k, _, _)| k.as_str()).collect();
            keys.sort_unstable();
            keys.windows(2).any(|w| w[0] == w[1])
        };
    if duplicate { return None; }
    for (k, tag, val) in states {
        if k.len() > u16::MAX as usize { return None; }
        let well_formed = match tag {
            1 => val.len() == 1,
            3 => val.len() == 4,
            8 => val.len() >= 2
                && u16::from_le_bytes([val[0], val[1]]) as usize
                    == val.len() - 2
                && std::str::from_utf8(&val[2..]).is_ok(),
            _ => false,
        };
        if !well_formed { return None; }
    }
    Some(block_hash(name, states))
}

/// One state of a block-state schema (wave23): the
/// state name plus the wave22 semantic constraint
/// its value must satisfy — inclusive range or
/// allowed set for byte/int states, length cap or
/// allowed set for string states. The variant also
/// pins the NBT tag (1/3/8), so the right name
/// under the wrong tag refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateSpec<'a> {
    ByteRange(&'a str, i64, i64),
    ByteOneOf(&'a str, &'a [i64]),
    IntRange(&'a str, i64, i64),
    IntOneOf(&'a str, &'a [i64]),
    StrBounded(&'a str, usize),
    StrOneOf(&'a str, &'a [&'a str]),
}

impl StateSpec<'_> {
    fn name(&self) -> &str {
        match self {
            StateSpec::ByteRange(n, ..)
            | StateSpec::ByteOneOf(n, _)
            | StateSpec::IntRange(n, ..)
            | StateSpec::IntOneOf(n, _)
            | StateSpec::StrBounded(n, _)
            | StateSpec::StrOneOf(n, _) => n,
        }
    }

    /// Decoded-value check against this spec. Payload
    /// shape is re-checked here (exact length/prefix,
    /// valid UTF-8) so the spec is sound on its own,
    /// not only behind `try_block_hash_bounded`.
    /// Empty range/set refuses everything, exactly as
    /// the wave22 encoders do.
    fn admits(&self, tag: u8, val: &[u8]) -> bool {
        match self {
            StateSpec::ByteRange(_, min, max) => {
                tag == 1 && val.len() == 1
                    && (val[0] as i8 as i64) >= *min
                    && (val[0] as i8 as i64) <= *max
            }
            StateSpec::ByteOneOf(_, allowed) => {
                tag == 1 && val.len() == 1
                    && allowed.contains(&(val[0] as i8 as i64))
            }
            StateSpec::IntRange(_, min, max) => {
                tag == 3 && val.len() == 4 && {
                    let v = i32::from_le_bytes(
                        [val[0], val[1], val[2], val[3]],
                    ) as i64;
                    v >= *min && v <= *max
                }
            }
            StateSpec::IntOneOf(_, allowed) => {
                tag == 3 && val.len() == 4
                    && allowed.contains(
                        &(i32::from_le_bytes(
                            [val[0], val[1], val[2], val[3]],
                        ) as i64),
                    )
            }
            StateSpec::StrBounded(_, max) => {
                tag == 8 && val.len() >= 2
                    && u16::from_le_bytes([val[0], val[1]])
                        as usize
                        == val.len() - 2
                    && val.len() - 2 <= *max
                    && std::str::from_utf8(&val[2..]).is_ok()
            }
            StateSpec::StrOneOf(_, allowed) => {
                tag == 8 && val.len() >= 2
                    && u16::from_le_bytes([val[0], val[1]])
                        as usize
                        == val.len() - 2
                    && std::str::from_utf8(&val[2..])
                        .map(|s| allowed.contains(&s))
                        .unwrap_or(false)
            }
        }
    }
}

/// Schema-checked `block_hash` (wave23), composing
/// wave21 well-formedness with wave22 semantics at
/// the hash itself: `None` unless `states` matches
/// `schema` exactly — every spec present once, no
/// extra/unknown state, no duplicate name on either
/// side, tag pinned by the spec variant, and every
/// decoded value inside its range/set/cap. This
/// refuses raw payloads that never went through the
/// `try_state_*` encoders (age `100`, facing
/// `"northh"`) and state sets no registry contains
/// (missing/extra/wrong-tag), all of which
/// `try_block_hash` alone hashes. A schema name
/// past the u16 NBT limit refuses (it could never
/// match a well-formed state); an empty schema
/// admits only the stateless hash. Conforming
/// input, in any state order, hashes identically
/// to `block_hash`.
pub fn try_block_hash_schema(
    name: &str, states: &[(String, u8, Vec<u8>)],
    schema: &[StateSpec<'_>],
) -> Option<i32> {
    if schema.iter()
        .any(|s| s.name().len() > u16::MAX as usize)
    {
        return None;
    }
    // Wave38: as in `try_block_hash_bounded`,
    // duplicate spec names are adjacent when
    // the schema is already name-sorted; only
    // unsorted schemas allocate + sort.
    let duplicate = if schema.windows(2)
        .all(|w| w[0].name() <= w[1].name())
    {
        schema.windows(2)
            .any(|w| w[0].name() == w[1].name())
    } else {
        let mut names: Vec<&str> =
            schema.iter().map(|s| s.name()).collect();
        names.sort_unstable();
        names.windows(2).any(|w| w[0] == w[1])
    };
    if duplicate { return None; }
    // Exact-set match: equal counts + wave21's
    // duplicate-state refusal + every spec found
    // below leaves no room for an extra state.
    if states.len() != schema.len() { return None; }
    // Wave38: validate before hashing -- a
    // refused input must not pay the hash (and
    // the bounded form's duplicate scan) first.
    // Refusal outcome is unchanged: every path
    // that returned `None` still does.
    for spec in schema {
        let (_, tag, val) =
            states.iter().find(|(k, _, _)| k == spec.name())?;
        if !spec.admits(*tag, val) { return None; }
    }
    try_block_hash_bounded(name, states, schema.len())
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    #[test]
    fn known_hashes() {
        assert_eq!(block_hash("minecraft:stone", &[]), -2144268767);
    }
    #[test]
    fn varuint_rejects_overflow_sequences() {
        // 11 continuation bytes: old code shifted by 70 (panic/wrap).
        let mut r = Reader::new(&[0xFF; 11]);
        assert_eq!(r.varuint(), None);
        // 10th byte carrying more than bit 63.
        let mut r = Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]);
        assert_eq!(r.varuint(), None);
        // u64::MAX itself still round-trips.
        let mut w = Writer::new(); w.varuint(u64::MAX);
        let b = w.finish();
        assert_eq!(b.len(), 10);
        assert_eq!(Reader::new(&b).varuint(), Some(u64::MAX));
        // Hostile length prefix must not overflow pos + n.
        let mut r = Reader::new(&[1, 2, 3]);
        assert_eq!(r.bytes(usize::MAX), None);
        // Length prefix = u64::MAX, then no body.
        let mut w = Writer::new(); w.varuint(u64::MAX);
        let b = w.finish();
        assert_eq!(Reader::new(&b).string(), None);
    }
    #[test]
    fn varint_roundtrip() {
        for v in [0i64, 1, -1, 63, -64, 123456, -123456, i64::MAX / 2, i64::MIN, i64::MAX] {
            let mut w = Writer::new(); w.varint(v);
            let b = w.finish();
            let mut r = Reader::new(&b);
            assert_eq!(r.varint(), Some(v));
        }
    }

    // -- BH-laneQ -----------------------------------------------------

    #[test]
    fn bh_q_string_length_checked_before_cast() {
        // Length prefix 2^32+3 with a 3-byte body: on 32-bit this
        // truncated to 3 and parsed; must be rejected everywhere.
        let mut w = Writer::new();
        w.varuint((1u64 << 32) + 3);
        w.bytes(b"abc");
        let b = w.finish();
        assert_eq!(Reader::new(&b).string(), None);
        // Exact-fit and empty strings still parse.
        let mut w = Writer::new();
        w.string("velors");
        w.string("");
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.string().as_deref(), Some("velors"));
        assert_eq!(r.string().as_deref(), Some(""));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn bh_q_block_hash_streaming_matches_sorted_and_unsorted() {
        // Known hash unchanged by the streaming rewrite.
        assert_eq!(block_hash("minecraft:stone", &[]), -2144268767);
        let (t1, v1) = state_str("north");
        let (t2, v2) = state_byte(1);
        let (t3, v3) = state_int(3);
        let sorted = vec![
            ("a_state".to_string(), t2, v2.clone()),
            ("facing".to_string(), t1, v1.clone()),
            ("z_state".to_string(), t3, v3.clone()),
        ];
        let unsorted = vec![
            ("z_state".to_string(), t3, v3),
            ("a_state".to_string(), t2, v2),
            ("facing".to_string(), t1, v1),
        ];
        assert_eq!(
            block_hash("minecraft:oak_stairs", &sorted),
            block_hash("minecraft:oak_stairs", &unsorted)
        );
        // Different state value -> different runtime id.
        let (t, v) = state_str("south");
        let other = vec![("facing".to_string(), t, v)];
        let (t, v) = state_str("north");
        let north = vec![("facing".to_string(), t, v)];
        assert_ne!(
            block_hash("minecraft:oak_stairs", &other),
            block_hash("minecraft:oak_stairs", &north)
        );
    }

    // -- BH-lane13 ----------------------------------------------------

    #[test]
    fn bh_13_varuint_len_and_framed_roundtrip() {
        for (n, len) in [(0u64, 1usize), (127, 1), (128, 2), (16_383, 2),
                         (16_384, 3), (u32::MAX as u64, 5), (u64::MAX, 10)] {
            assert_eq!(varuint_len(n), len, "n={n}");
            let mut w = Writer::new();
            w.varuint(n);
            assert_eq!(w.finish().len(), len);
        }
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]);
        w.framed(&[]);
        w.framed(&vec![0xAB; 300]);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_u8(), Some(3));
        assert_eq!(r.framed_packet(), Some(&[0x09, 1, 2][..]));
        assert_eq!(r.framed_packet(), Some(&[][..]));
        assert_eq!(r.framed_packet().map(|p| p.len()), Some(300));
        assert_eq!(r.remaining(), 0);
        assert_eq!(r.peek_u8(), None);
        // Hostile length prefix: rejected, never truncated/wrapped.
        let mut w = Writer::new();
        w.varuint(u64::MAX);
        w.bytes(b"abc");
        let b = w.finish();
        assert_eq!(Reader::new(&b).framed_packet(), None);
        // skip: exact fit ok, overrun leaves pos unchanged.
        let mut r = Reader::new(&[1, 2, 3]);
        assert!(!r.skip(4));
        assert_eq!(r.pos, 0);
        assert!(r.skip(3));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn bh_net_golden_bytes_framed_and_string() {
        // Golden-byte compat: lane13 reserve/framed helpers must
        // emit exactly the old hand-rolled varuint-len + body.
        let mut w = Writer::new();
        w.framed(&[0x4C, 1, 2]); // AvailableCommands-shaped
        w.framed(&[0x91, 0x01, 9]); // CreativeContent id varuint
        assert_eq!(w.finish(), vec![3, 0x4C, 1, 2, 3, 0x91, 0x01, 9]);
        // 300-byte packet: length prefix is 0xAC 0x02 (LEB128).
        let mut w = Writer::new();
        w.framed(&vec![0xAB; 300]);
        let b = w.finish();
        assert_eq!(&b[..2], &[0xAC, 0x02]);
        assert_eq!(b.len(), 302);
        assert!(b[2..].iter().all(|x| *x == 0xAB));
        // String: varuint byte-length + raw UTF-8, unchanged.
        let mut w = Writer::new();
        w.string("velors");
        w.string("");
        assert_eq!(w.finish(), vec![6, b'v', b'e', b'l', b'o', b'r', b's', 0]);
        // varuint_len agrees with the writer at every boundary.
        for n in [0u64, 1, 127, 128, 16_383, 16_384, 2_097_151,
                  2_097_152, u32::MAX as u64, 1 << 63, u64::MAX] {
            let mut w = Writer::new();
            w.varuint(n);
            assert_eq!(w.finish().len(), varuint_len(n), "n={n}");
        }
    }

    #[test]
    fn bh_q_primitives_roundtrip() {
        let mut w = Writer::new();
        w.u8(0xAB);
        w.bool(true);
        w.le16(0x1234);
        w.lei16(-2);
        w.le32(0xDEAD_BEEF);
        w.lei32(-3);
        w.le64(0x0123_4567_89AB_CDEF);
        w.lei64(-4);
        w.lef32(1.5);
        w.be16(0x1234);
        w.be32(0xDEAD_BEEF);
        w.be64(0x0123_4567_89AB_CDEF);
        w.block_pos(-10, 64, 20);
        w.signed_block_pos(-10, -64, 20);
        w.vec3(1.0, -2.5, 3.25);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.u8(), Some(0xAB));
        assert_eq!(r.bool(), Some(true));
        assert_eq!(r.le16(), Some(0x1234));
        assert_eq!(r.lei16(), Some(-2));
        assert_eq!(r.le32(), Some(0xDEAD_BEEF));
        assert_eq!(r.lei32(), Some(-3));
        assert_eq!(r.le64(), Some(0x0123_4567_89AB_CDEF));
        assert_eq!(r.lei64(), Some(-4));
        assert_eq!(r.lef32(), Some(1.5));
        assert_eq!(r.be16(), Some(0x1234));
        assert_eq!(r.be32(), Some(0xDEAD_BEEF));
        assert_eq!(r.be64(), Some(0x0123_4567_89AB_CDEF));
        assert_eq!(r.block_pos(), Some((-10, 64, 20)));
        assert_eq!(r.signed_block_pos(), Some((-10, -64, 20)));
        assert_eq!(r.vec3(), Some((1.0, -2.5, 3.25)));
        assert_eq!(r.remaining(), 0);
        // Truncation at every prefix length: None, never panic.
        for n in 0..b.len() {
            let mut r = Reader::new(&b[..n]);
            let _ = r.le64();
            let _ = r.string();
            let _ = r.varuint();
        }
    }

    // -- golden bytes (independently computed, protocol 766) ------

    #[test]
    fn golden_varint_zigzag_table() {
        // ZigZag LEB128: sign in bit 0, magnitude shifted left.
        let cases: &[(i64, &[u8])] = &[
            (0, &[0x00]), (1, &[0x02]), (-1, &[0x01]),
            (63, &[0x7E]), (-64, &[0x7F]),
            (64, &[0x80, 0x01]), (-65, &[0x81, 0x01]),
            (300, &[0xD8, 0x04]), (-300, &[0xD7, 0x04]),
            (123_456, &[0x80, 0x89, 0x0F]),
            (-123_456, &[0xFF, 0x88, 0x0F]),
        ];
        for (v, want) in cases {
            let mut w = Writer::new();
            w.varint(*v);
            assert_eq!(w.finish(), *want, "varint {v}");
            assert_eq!(Reader::new(want).varint(), Some(*v));
        }
        // Overlong encoding of 0 stays accepted (compat, see doc).
        assert_eq!(Reader::new(&[0x80, 0x00]).varuint(), Some(0));
        // Packet id header: ids >= 128 take a second LEB128 byte.
        let mut w = Writer::new();
        w.packet(0x91);
        assert_eq!(w.finish(), vec![0x91, 0x01]);
    }

    #[test]
    fn golden_positions_vec3_uuid() {
        // BlockPosition: varint x, varuint y, varint z.
        let mut w = Writer::new();
        w.block_pos(-10, 64, 20);
        assert_eq!(w.finish(), vec![19, 64, 40]);
        // Signed variant ZigZags y too (-64 -> 0x7F).
        let mut w = Writer::new();
        w.signed_block_pos(-10, -64, 20);
        assert_eq!(w.finish(), vec![19, 0x7F, 40]);
        // Vec3: three little-endian f32.
        let mut w = Writer::new();
        w.vec3(1.0, -2.5, 3.25);
        assert_eq!(w.finish(),
            vec![0, 0, 128, 63, 0, 0, 32, 192, 0, 0, 80, 64]);
        // UUID: each 8-byte half reversed on the wire; Reader inverts.
        let u: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7,
                           8, 9, 10, 11, 12, 13, 14, 15];
        let mut w = Writer::new();
        w.uuid(&u);
        let b = w.finish();
        assert_eq!(b, vec![7, 6, 5, 4, 3, 2, 1, 0,
                           15, 14, 13, 12, 11, 10, 9, 8]);
        assert_eq!(Reader::new(&b).uuid(), Some(u));
        assert_eq!(Reader::new(&b[..15]).uuid(), None);
    }

    #[test]
    fn golden_fixed_width_and_state_encodings() {
        let mut w = Writer::new();
        w.lef64(1.5);
        w.bei16(-2);
        w.bei32(-3);
        w.bei64(-4);
        let b = w.finish();
        assert_eq!(&b[..8], &[0, 0, 0, 0, 0, 0, 0xF8, 0x3F]);
        assert_eq!(&b[8..10], &[0xFF, 0xFE]);
        assert_eq!(&b[10..14], &[0xFF, 0xFF, 0xFF, 0xFD]);
        assert_eq!(&b[14..22],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFC]);
        let mut r = Reader::new(&b);
        assert_eq!(r.lef64(), Some(1.5));
        assert_eq!(r.bei16(), Some(-2));
        assert_eq!(r.bei32(), Some(-3));
        assert_eq!(r.bei64(), Some(-4));
        assert_eq!(r.remaining(), 0);
        // NBT state value encodings feeding block_hash.
        assert_eq!(state_str("north"),
            (8, vec![5, 0, b'n', b'o', b'r', b't', b'h']));
        assert_eq!(state_byte(-1), (1, vec![0xFF]));
        assert_eq!(state_int(-2), (3, vec![0xFE, 0xFF, 0xFF, 0xFF]));
        assert_eq!(EMPTY_NBT, &[0x0A, 0x00, 0x00]);
        // Runtime-id hash with states (FNV-1a over LE NBT, golden).
        let (t1, v1) = state_str("north");
        let (t2, v2) = state_byte(1);
        let (t3, v3) = state_int(3);
        let states = vec![
            ("a_state".to_string(), t2, v2),
            ("facing".to_string(), t1, v1),
            ("z_state".to_string(), t3, v3),
        ];
        assert_eq!(block_hash("minecraft:oak_stairs", &states), 838_572_160);
    }

    // -- managed-lane audit: failure atomicity / ranges / NBT -----

    #[test]
    fn audit_failed_reads_are_atomic() {
        // Truncated and overflowing varuints: pos restored, and the
        // same bytes remain readable as something else.
        for bad in [&[0x80][..], &[0xFF; 11][..],
                    &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F][..],
                    // 10th byte ok (=1) but continuation set: 11-byte form.
                    &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x81, 0x00][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.varuint(), None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
            assert_eq!(r.u8(), Some(bad[0]));
        }
        // Overlong u64::MAX-adjacent forms still decode.
        assert_eq!(Reader::new(&[0x80; 9]).varuint(), None); // truncated
        let mut w = Writer::new();
        w.varuint(1 << 63);
        assert_eq!(Reader::new(&w.finish()).varuint(), Some(1 << 63));
        // String / framed: hostile or truncated body keeps prefix.
        for bad in [&[5, b'a', b'b'][..], &[0xFF, 0xFF, 0x03, b'a'][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.string(), None);
            assert_eq!(r.pos, 0);
            let mut r = Reader::new(bad);
            assert_eq!(r.framed_packet(), None);
            assert_eq!(r.pos, 0);
        }
        // Composite reads: truncation mid-value restores pos.
        let mut r = Reader::new(&[19, 64]); // block_pos missing z
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[0, 0, 128, 63, 0]); // vec3 truncated
        assert_eq!(r.vec3(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[]);
        assert_eq!(r.varuint(), None);
        assert_eq!(r.string(), None);
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn audit_block_pos_range_checked_not_wrapped() {
        // Negative y round-trips via its u32 pattern (golden bytes).
        let mut w = Writer::new();
        w.block_pos(0, -64, 0);
        let b = w.finish();
        assert_eq!(b, vec![0, 192, 255, 255, 255, 15, 0]);
        assert_eq!(Reader::new(&b).block_pos(), Some((0, -64, 0)));
        // i32 extremes round-trip, both variants.
        for p in [(i32::MIN, i32::MAX, i32::MIN), (i32::MAX, -1, i32::MAX)] {
            let mut w = Writer::new();
            w.block_pos(p.0, p.1, p.2);
            assert_eq!(Reader::new(&w.finish()).block_pos(), Some(p));
            let mut w = Writer::new();
            w.signed_block_pos(p.0, p.1, p.2);
            assert_eq!(Reader::new(&w.finish()).signed_block_pos(), Some(p));
        }
        // x = 2^31 (zigzag varuint 2^32) must not alias i32::MIN.
        let mut w = Writer::new();
        w.varint(1i64 << 31);
        w.varuint(64);
        w.varint(0);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 0);
        // x = -2^31 - 1 likewise; signed y out of range likewise.
        let mut w = Writer::new();
        w.signed_block_pos(0, 0, 0);
        let mut w2 = Writer::new();
        w2.varint(0);
        w2.varint(-(1i64 << 31) - 1);
        w2.varint(0);
        assert_eq!(Reader::new(&w2.finish()).signed_block_pos(), None);
        assert_eq!(Reader::new(&w.finish()).signed_block_pos(), Some((0, 0, 0)));
        // y = 2^32 rejected; y = u32::MAX is y = -1, accepted.
        let mut w = Writer::new();
        w.varint(0);
        w.varuint(1u64 << 32);
        w.varint(0);
        assert_eq!(Reader::new(&w.finish()).block_pos(), None);
        let mut w = Writer::new();
        w.varint(0);
        w.varuint(u32::MAX as u64);
        w.varint(0);
        assert_eq!(Reader::new(&w.finish()).block_pos(), Some((0, -1, 0)));
    }

    #[test]
    fn audit_nbt_length_truncation_and_duplicate_states() {
        // > u16::MAX: prefix saturates at 0xFFFF and body matches it
        // (no release-build prefix wrap).
        let long = "a".repeat(u16::MAX as usize + 100);
        let (tag, body) = state_str(&long);
        assert_eq!(tag, 8);
        assert_eq!(&body[..2], &[0xFF, 0xFF]);
        assert_eq!(body.len(), 2 + u16::MAX as usize);
        // Exactly at the limit: untouched.
        let exact = "b".repeat(u16::MAX as usize);
        assert_eq!(state_str(&exact).1.len(), 2 + u16::MAX as usize);
        // block_hash of an over-long name = hash of its truncated
        // form (the NBT that can actually exist), not a wrapped one.
        assert_eq!(
            block_hash(&long, &[]),
            block_hash(&long[..u16::MAX as usize], &[])
        );
        assert_ne!(block_hash(&long, &[]), block_hash("a", &[]));
        // Duplicate state names: order-independent runtime id.
        let dup_a = vec![
            ("facing".to_string(), 8u8, state_str("north").1),
            ("facing".to_string(), 8u8, state_str("south").1),
        ];
        let dup_b = vec![dup_a[1].clone(), dup_a[0].clone()];
        assert_eq!(
            block_hash("minecraft:oak_stairs", &dup_a),
            block_hash("minecraft:oak_stairs", &dup_b)
        );
        // Wrapping state encodings, pinned.
        assert_eq!(state_byte(256), (1, vec![0]));
        assert_eq!(state_byte(-256), (1, vec![0]));
        assert_eq!(state_int(1i64 << 32), (3, vec![0, 0, 0, 0]));
        assert_eq!(state_int(i64::MIN), (3, vec![0, 0, 0, 0]));
    }

    #[test]
    fn audit_bool_and_float_bit_patterns() {
        // Any nonzero byte is true (vanilla/PocketMine tolerance).
        assert_eq!(Reader::new(&[2]).bool(), Some(true));
        assert_eq!(Reader::new(&[0xFF]).bool(), Some(true));
        assert_eq!(Reader::new(&[0]).bool(), Some(false));
        // NaN payloads / infinities / -0.0 survive bit-exactly.
        for bits in [0x7FC0_0001u32, 0xFF80_0000, 0x8000_0000, 0x0000_0001] {
            let mut w = Writer::new();
            w.lef32(f32::from_bits(bits));
            assert_eq!(Reader::new(&w.finish()).lef32().map(f32::to_bits), Some(bits));
        }
        for bits in [0x7FF8_0000_0000_0001u64, 0xFFF0_0000_0000_0000] {
            let mut w = Writer::new();
            w.lef64(f64::from_bits(bits));
            assert_eq!(Reader::new(&w.finish()).lef64().map(f64::to_bits), Some(bits));
        }
        // Invalid UTF-8 in a string is rejected atomically
        // (wave12 strict; length prefix is bytes, not chars).
        let mut r = Reader::new(&[3, b'a', 0xFF, b'b']);
        assert_eq!(r.string(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn audit_varint32_bounds() {
        // Golden ZigZag-32 bytes, incl. both i32 extremes (5 bytes).
        let cases: &[(i32, &[u8])] = &[
            (0, &[0x00]), (-1, &[0x01]), (1, &[0x02]),
            (i32::MAX, &[0xFE, 0xFF, 0xFF, 0xFF, 0x0F]),
            (i32::MIN, &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
        ];
        for (v, want) in cases {
            let mut w = Writer::new();
            w.varint32(*v);
            assert_eq!(w.finish(), *want, "varint32 {v}");
            assert_eq!(Reader::new(want).varint32(), Some(*v));
        }
        for v in [0u32, 127, 128, 1 << 28, u32::MAX] {
            let mut w = Writer::new();
            w.varuint32(v);
            let b = w.finish();
            assert!(b.len() <= 5);
            assert_eq!(Reader::new(&b).varuint32(), Some(v));
        }
        assert_eq!(Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).varuint32(),
                   Some(u32::MAX));
        // 5th byte carrying past bit 31: rejected, pos restored.
        for bad in [&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F][..],
                    &[0xFF, 0xFF, 0xFF, 0xFF, 0x7F][..],
                    // Continuation past 5 bytes, even for value 0:
                    // the 64-bit reader accepts this, the 32-bit must not.
                    &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00][..],
                    &[0x80][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.varuint32(), None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
            let mut r = Reader::new(bad);
            assert_eq!(r.varint32(), None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
        }
        assert_eq!(Reader::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x00]).varuint(),
                   Some(0));
        // Overlong within 5 bytes stays accepted (compat tolerance).
        assert_eq!(Reader::new(&[0x80, 0x80, 0x00]).varuint32(), Some(0));
        // A value past u32::MAX written as varuint is not a varuint32.
        let mut w = Writer::new();
        w.varuint(1u64 << 32);
        assert_eq!(Reader::new(&w.finish()).varuint32(), None);
    }

    #[test]
    fn audit_nbt_truncation_keeps_utf8_valid() {
        // 65534 ASCII + 2-byte 'é' = 65536 bytes: a byte-wise cut at
        // 65535 would keep half of 'é'. Body must back up to 65534.
        let s = format!("{}é", "a".repeat(u16::MAX as usize - 1));
        assert_eq!(s.len(), u16::MAX as usize + 1);
        let (tag, body) = state_str(&s);
        assert_eq!(tag, 8);
        assert_eq!(body.len(), 2 + u16::MAX as usize - 1);
        assert_eq!(&body[..2], &((u16::MAX - 1).to_le_bytes()));
        assert!(std::str::from_utf8(&body[2..]).is_ok());
        // block_hash agrees: over-long name hashes as its
        // char-boundary-truncated form, in name and state value.
        let truncated = &s[..u16::MAX as usize - 1];
        assert_eq!(block_hash(&s, &[]), block_hash(truncated, &[]));
        let states = vec![("facing".to_string(), tag, body)];
        let states_t = vec![("facing".to_string(), 8u8, state_str(truncated).1)];
        assert_eq!(block_hash("minecraft:x", &states),
                   block_hash("minecraft:x", &states_t));
        // 4-byte char straddling the limit backs up past all of it.
        let s = format!("{}🧱", "a".repeat(u16::MAX as usize - 2));
        let (_, body) = state_str(&s);
        assert_eq!(body.len(), 2 + u16::MAX as usize - 2);
        assert!(std::str::from_utf8(&body[2..]).is_ok());
        // Exactly at the limit with a multi-byte tail: untouched.
        let s = format!("{}é", "a".repeat(u16::MAX as usize - 2));
        assert_eq!(s.len(), u16::MAX as usize);
        assert_eq!(state_str(&s).1.len(), 2 + u16::MAX as usize);
    }

    #[test]
    fn audit_766_32bit_prefixes_and_header() {
        // Overlong 6-byte length prefix for a 3-byte string/frame:
        // the 64-bit reader accepts value 3, 766 fields must not.
        let overlong = [0x83, 0x80, 0x80, 0x80, 0x80, 0x00, b'a', b'b', b'c'];
        assert_eq!(Reader::new(&overlong).varuint(), Some(3));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&overlong);
        assert_eq!(r.framed_packet(), None);
        assert_eq!(r.pos, 0);
        // Overlong position components likewise (x = 0 in 6 bytes).
        let pos = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 64, 40];
        let mut r = Reader::new(&pos);
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&pos);
        assert_eq!(r.signed_block_pos(), None);
        assert_eq!(r.pos, 0);
        // Header: 10-bit id on write, sub-clients 0.
        let mut w = Writer::new();
        w.packet(0x12E);
        assert_eq!(w.finish(), vec![0xAE, 0x02]);
        // An id that would set sender sub-client 1 (0x400 | 0x09)
        // is refused by the checked writer, buffer unchanged —
        // it must never silently alias packet 0x09.
        let mut w = Writer::new();
        assert!(w.try_packet(0x400 | 0x09).is_none());
        assert!(w.0.is_empty());
        // Header read: split fields, high bits ignored, >5-byte
        // encoding rejected atomically.
        let mut w = Writer::new();
        w.varuint32(0x91 | (1 << 10) | (2 << 12) | (1 << 20));
        let b = w.finish();
        assert_eq!(Reader::new(&b).packet_header(), Some((0x91, 1, 2)));
        let mut r = Reader::new(&[0x89, 0x80, 0x80, 0x80, 0x80, 0x00]);
        assert_eq!(r.packet_header(), None);
        assert_eq!(r.pos, 0);
        // Writer bytes for positions/strings unchanged by the
        // 32-bit switch (golden, incl. negative-y UBlockPos).
        let mut w = Writer::new();
        w.block_pos(-10, -64, 20);
        w.string("velors");
        assert_eq!(w.finish(),
            vec![19, 192, 255, 255, 255, 15, 40,
                 6, b'v', b'e', b'l', b'o', b'r', b's']);
    }

    // -- wave2: caller-migration adapters --------------------------

    #[test]
    fn wave2_wide_adapters_byte_identical_in_range() {
        // The migration invariant: renaming varint->varint32_wide
        // (resp. varuint->varuint32_wide) at a call site whose
        // values fit 32 bits changes no emitted byte.
        for v in [0i64, 1, -1, 63, -64, 300, -300, 123_456, -123_456,
                  i32::MAX as i64, i32::MIN as i64] {
            let mut a = Writer::new(); a.varint(v);
            let a = a.finish();
            let mut b = Writer::new(); b.varint32_wide(v);
            let mut c = Writer::new(); c.varint32(v as i32);
            assert_eq!(a, b.finish(), "varint {v}");
            assert_eq!(a, c.finish(), "varint32 {v}");
            assert_eq!(Reader::new(&a).varint32_wide(), Some(v));
        }
        for v in [0u64, 1, 127, 128, 16_384, 1 << 28, u32::MAX as u64] {
            let mut a = Writer::new(); a.varuint(v);
            let a = a.finish();
            let mut b = Writer::new(); b.varuint32_wide(v);
            assert_eq!(a, b.finish(), "varuint {v}");
            assert_eq!(Reader::new(&a).varuint32_wide(), Some(v));
        }
        // Reader side still rejects the 6-byte form the 64-bit
        // reader accepted: that rejection is the migration's gain.
        let overlong = [0x80, 0x80, 0x80, 0x80, 0x80, 0x00];
        assert_eq!(Reader::new(&overlong).varint(), Some(0));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.varint32_wide(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&overlong);
        assert_eq!(r.varuint32_wide(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave2_count32_and_len_helpers() {
        for n in [0usize, 1, 127, 128, 300, 65_535] {
            let mut w = Writer::new(); w.count32(n);
            let b = w.finish();
            assert_eq!(b.len(), varuint32_len(n as u32), "count {n}");
            assert_eq!(Reader::new(&b).count32(), Some(n));
            assert_eq!(Reader::new(&b).count32_bounded(n), Some(n));
        }
        // Over-cap count: rejected atomically, bytes re-readable.
        let mut w = Writer::new(); w.count32(1_000_000);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.count32_bounded(1024), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.count32(), Some(1_000_000));
        // Truncated count under the bounded reader: also atomic.
        let mut r = Reader::new(&[0x80]);
        assert_eq!(r.count32_bounded(1024), None);
        assert_eq!(r.pos, 0);
        // Len helpers agree with the writer at every boundary.
        for v in [0i32, -1, 63, -64, 8191, -8192, i32::MAX, i32::MIN] {
            let mut w = Writer::new(); w.varint32(v);
            assert_eq!(w.finish().len(), varint32_len(v), "varint32 {v}");
            assert_eq!(unzigzag32(zigzag32(v)), v);
        }
        for v in [0u32, 127, 128, 16_383, 16_384, 1 << 28, u32::MAX] {
            let mut w = Writer::new(); w.varuint32(v);
            assert_eq!(w.finish().len(), varuint32_len(v), "varuint32 {v}");
        }
        assert_eq!(zigzag32(i32::MIN), u32::MAX);
        assert_eq!(zigzag32(i32::MAX), u32::MAX - 1);
    }

    #[test]
    fn wave3_explicit64_and_checked_wide() {
        // Class A aliases: byte-identical even past 32 bits, so
        // the 98 genuine sites rename with zero wire change.
        for v in [0i64, -1, 1i64 << 40, i64::MIN, i64::MAX] {
            let mut a = Writer::new(); a.varint(v);
            let mut b = Writer::new(); b.varint64(v);
            assert_eq!(a.finish(), b.finish(), "varint64 {v}");
            let mut w = Writer::new(); w.varint64(v);
            let b = w.finish();
            assert_eq!(varint64_len(v), b.len());
            assert_eq!(Reader::new(&b).varint64(), Some(v));
            assert_eq!(unzigzag64(zigzag64(v)), v);
        }
        for v in [0u64, 1u64 << 40, u64::MAX] {
            let mut a = Writer::new(); a.varuint(v);
            let mut b = Writer::new(); b.varuint64(v);
            assert_eq!(a.finish(), b.clone().finish(), "varuint64 {v}");
            let b = b.finish();
            assert_eq!(varuint64_len(v), b.len());
            assert_eq!(Reader::new(&b).varuint64(), Some(v));
        }
        // Checked wide writers: in-range identical to wide, out of
        // range writes nothing at all (no partial prefix).
        let mut w = Writer::new();
        assert!(w.try_varint32_wide(i32::MAX as i64).is_some());
        assert!(w.try_varuint32_wide(u32::MAX as u64).is_some());
        let before = w.0.clone();
        assert!(w.try_varint32_wide(1i64 << 31).is_none());
        assert!(w.try_varint32_wide(-(1i64 << 31) - 1).is_none());
        assert!(w.try_varuint32_wide(1u64 << 32).is_none());
        assert_eq!(w.0, before);
        // Checked count: in-range identical to count32; the
        // >u32::MAX arm only exists where usize is 64-bit.
        let mut a = Writer::new(); a.count32(300);
        let mut b = Writer::new();
        assert!(b.try_count32(300).is_some());
        assert_eq!(a.finish(), b.finish());
        #[cfg(target_pointer_width = "64")]
        {
            let mut w = Writer::new();
            assert!(w.try_count32(u32::MAX as usize + 1).is_none());
            assert!(w.0.is_empty());
        }
        assert_eq!(varint32_wide_len(i32::MAX as i64), Some(5));
        assert_eq!(varint32_wide_len(1i64 << 31), None);
        assert_eq!(varuint32_wide_len(u32::MAX as u64), Some(5));
        assert_eq!(varuint32_wide_len(1u64 << 32), None);
    }

    #[test]
    fn wave3_bytes32_and_block_pos_wide() {
        let mut w = Writer::new();
        w.bytes32(b"abc");
        w.bytes32(&[]);
        let b = w.finish();
        assert_eq!(b, vec![3, b'a', b'b', b'c', 0]);
        let mut r = Reader::new(&b);
        assert_eq!(r.bytes32_bounded(3), Some(&b"abc"[..]));
        assert_eq!(r.bytes32(), Some(&[][..]));
        assert_eq!(r.remaining(), 0);
        // Over-cap and truncated: atomic, prefix re-readable.
        let mut r = Reader::new(&b);
        assert_eq!(r.bytes32_bounded(2), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[5, b'a']);
        assert_eq!(r.bytes32(), None);
        assert_eq!(r.pos, 0);
        // Wide positions: in-range identical to the i32 forms,
        // incl. negative-y UBlockPos pattern.
        for p in [(-10i64, 64i64, 20i64), (0, -64, 0),
                  (i32::MIN as i64, i32::MAX as i64, i32::MIN as i64)] {
            let mut a = Writer::new();
            a.block_pos(p.0 as i32, p.1 as i32, p.2 as i32);
            let mut b = Writer::new();
            b.block_pos_wide(p.0, p.1, p.2);
            assert_eq!(a.finish(), b.finish(), "block_pos_wide {p:?}");
            let mut a = Writer::new();
            a.signed_block_pos(p.0 as i32, p.1 as i32, p.2 as i32);
            let mut b = Writer::new();
            b.signed_block_pos_wide(p.0, p.1, p.2);
            assert_eq!(a.finish(), b.finish(), "signed wide {p:?}");
            // Wide readers return the same coordinates as i64.
            let mut w = Writer::new(); w.block_pos_wide(p.0, p.1, p.2);
            assert_eq!(Reader::new(&w.finish()).block_pos_wide(), Some(p));
            let mut w = Writer::new();
            w.signed_block_pos_wide(p.0, p.1, p.2);
            assert_eq!(
                Reader::new(&w.finish()).signed_block_pos_wide(),
                Some(p)
            );
        }
        // Wide reader failure is atomic, like the i32 forms.
        let mut r = Reader::new(&[19, 64]); // missing z
        assert_eq!(r.block_pos_wide(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[19, 64]);
        assert_eq!(r.signed_block_pos_wide(), None);
        assert_eq!(r.pos, 0);
    }

    // -- wave5: Phase-0 golden-byte equivalence for every alias --
    // Literal bytes below were computed independently of this
    // file (zigzag + LEB128 by hand/script), not captured from
    // the writer: if an alias ever drifts from the bare helper
    // it replaces, these fail even if both drift together in a
    // dynamic alias-vs-bare comparison. No call site outside
    // this file uses any alias yet (0 helper sites); these pin
    // the rename-only contract Phase 0 executors rely on.

    #[test]
    fn wave5_golden_alias_equivalence() {
        // Class A writer aliases, incl. past-i32 values: the
        // LevelSettings-time shape (the +13 delta's one (b)).
        let signed: &[(i64, &[u8])] = &[
            (0, &[0]), (-1, &[1]), (300, &[216, 4]),
            (-300, &[215, 4]),
            (1i64 << 31, &[128, 128, 128, 128, 16]),
            ((1i64 << 33) + 12_345, &[242, 192, 129, 128, 64]),
            (-(1i64 << 40), &[255, 255, 255, 255, 255, 63]),
            (i64::MAX, &[254, 255, 255, 255, 255, 255, 255, 255, 255, 1]),
            (i64::MIN, &[255, 255, 255, 255, 255, 255, 255, 255, 255, 1]),
        ];
        for (v, want) in signed {
            let mut a = Writer::new(); a.varint(*v);
            assert_eq!(a.finish(), *want, "bare varint {v}");
            let mut b = Writer::new(); b.varint64(*v);
            assert_eq!(b.finish(), *want, "varint64 {v}");
            assert_eq!(Reader::new(want).varint64(), Some(*v));
            assert_eq!(varint64_len(*v), want.len(), "len {v}");
            // The 32-bit reader must refuse what class A keeps:
            // narrowing the time field would lose/corrupt it.
            if i32::try_from(*v).is_err() {
                let mut r = Reader::new(want);
                assert_eq!(r.varint32_wide(), None, "narrow {v}");
                assert_eq!(r.pos, 0);
            }
        }
        let unsigned: &[(u64, &[u8])] = &[
            (0, &[0]), (127, &[127]), (128, &[128, 1]),
            (300, &[172, 2]),
            (u32::MAX as u64, &[255, 255, 255, 255, 15]),
            (1u64 << 32, &[128, 128, 128, 128, 16]),
            (1u64 << 63, &[128, 128, 128, 128, 128, 128, 128, 128, 128, 1]),
            (u64::MAX, &[255, 255, 255, 255, 255, 255, 255, 255, 255, 1]),
        ];
        for (v, want) in unsigned {
            let mut a = Writer::new(); a.varuint(*v);
            assert_eq!(a.finish(), *want, "bare varuint {v}");
            let mut b = Writer::new(); b.varuint64(*v);
            assert_eq!(b.finish(), *want, "varuint64 {v}");
            assert_eq!(Reader::new(want).varuint64(), Some(*v));
            assert_eq!(varuint64_len(*v), want.len(), "len {v}");
            if u32::try_from(*v).is_err() {
                let mut r = Reader::new(want);
                assert_eq!(r.varuint32_wide(), None, "narrow {v}");
                assert_eq!(r.pos, 0);
            }
        }
        // Classes B-D aliases against the same literal goldens:
        // in-range wide/checked/count forms emit the bare bytes.
        for (v, want) in [(0i64, &[0u8][..]), (-1, &[1][..]),
                          (300, &[216, 4][..]), (-300, &[215, 4][..])] {
            let mut w = Writer::new(); w.varint32_wide(v);
            assert_eq!(w.finish(), want, "varint32_wide {v}");
            let mut w = Writer::new();
            assert!(w.try_varint32_wide(v).is_some());
            assert_eq!(w.finish(), want, "try_varint32_wide {v}");
            assert_eq!(Reader::new(want).varint32_wide(), Some(v));
        }
        for (v, want) in [(0u64, &[0u8][..]), (128, &[128, 1][..]),
                          (300, &[172, 2][..])] {
            let mut w = Writer::new(); w.varuint32_wide(v);
            assert_eq!(w.finish(), want, "varuint32_wide {v}");
            let mut w = Writer::new();
            assert!(w.try_varuint32_wide(v).is_some());
            assert_eq!(w.finish(), want, "try_varuint32_wide {v}");
            assert_eq!(Reader::new(want).varuint32_wide(), Some(v));
        }
        for (n, want) in [(0usize, &[0u8][..]), (300, &[172, 2][..]),
                          (65_535, &[255, 255, 3][..])] {
            let mut a = Writer::new(); a.varuint(n as u64);
            assert_eq!(a.finish(), want, "bare count {n}");
            let mut b = Writer::new(); b.count32(n);
            assert_eq!(b.finish(), want, "count32 {n}");
            let mut c = Writer::new();
            assert!(c.try_count32(n).is_some());
            assert_eq!(c.finish(), want, "try_count32 {n}");
            assert_eq!(Reader::new(want).count32(), Some(n));
            assert_eq!(Reader::new(want).count32_bounded(n), Some(n));
        }
        // Class B blob forms: bytes32 == framed == string bytes
        // for the same body, readers invert each other.
        let mut a = Writer::new(); a.bytes32(b"abc");
        let mut b = Writer::new(); b.framed(b"abc");
        let mut c = Writer::new(); c.string("abc");
        assert_eq!(a.finish(), vec![3, b'a', b'b', b'c']);
        assert_eq!(b.finish(), vec![3, b'a', b'b', b'c']);
        assert_eq!(c.finish(), vec![3, b'a', b'b', b'c']);
        assert_eq!(Reader::new(&[3, b'a', b'b', b'c']).bytes32(),
                   Some(&b"abc"[..]));
        assert_eq!(Reader::new(&[3, b'a', b'b', b'c'])
                       .bytes32_bounded(3),
                   Some(&b"abc"[..]));
        // Class F wide positions, literal goldens (negative y
        // keeps the UBlockPos u32 pattern; signed zigzags it).
        let mut w = Writer::new(); w.block_pos_wide(-300, -64, 123_456);
        let b = w.finish();
        assert_eq!(b, vec![215, 4, 192, 255, 255, 255, 15, 128, 137, 15]);
        assert_eq!(Reader::new(&b).block_pos_wide(),
                   Some((-300, -64, 123_456)));
        let mut w = Writer::new();
        w.signed_block_pos_wide(-300, -64, 123_456);
        let b = w.finish();
        assert_eq!(b, vec![215, 4, 127, 128, 137, 15]);
        assert_eq!(Reader::new(&b).signed_block_pos_wide(),
                   Some((-300, -64, 123_456)));
    }

    #[test]
    fn wave5_alias_equivalence_sweep() {
        // Deterministic LCG sweep (no rand dep): thousands of
        // values across widths, alias bytes == bare bytes and
        // readers agree — catches a width-dependent drift the
        // fixed goldens might miss. Bare-vs-alias only; the
        // literal goldens above anchor both to the wire spec.
        let mut s: u64 = 0x7660_2026_1216_0001;
        let mut next = move || {
            s = s.wrapping_mul(6364136223846793005)
                 .wrapping_add(1442695040888963407);
            s >> 11
        };
        for i in 0..4096 {
            // Mix full-width, 32-bit, and small-magnitude values.
            let raw = next();
            let v64 = match i % 3 {
                0 => raw as i64,
                1 => (raw as u32) as i32 as i64,
                _ => (raw % 200_001) as i64 - 100_000,
            };
            let mut a = Writer::new(); a.varint(v64);
            let mut b = Writer::new(); b.varint64(v64);
            let (a, b) = (a.finish(), b.finish());
            assert_eq!(a, b, "varint64 sweep {v64}");
            assert_eq!(Reader::new(&a).varint64(), Some(v64));
            assert_eq!(varint64_len(v64), a.len());
            if let Ok(v32) = i32::try_from(v64) {
                let mut c = Writer::new(); c.varint32_wide(v64);
                assert_eq!(c.finish(), a, "wide sweep {v64}");
                assert_eq!(Reader::new(&a).varint32_wide(), Some(v64));
                assert_eq!(varint32_wide_len(v64), Some(a.len()));
                assert_eq!(unzigzag32(zigzag32(v32)), v32);
            } else {
                assert_eq!(varint32_wide_len(v64), None);
                let mut w = Writer::new();
                assert!(w.try_varint32_wide(v64).is_none());
                assert!(w.0.is_empty());
            }
            let u = match i % 3 {
                0 => raw,
                1 => raw as u32 as u64,
                _ => raw % 200_000,
            };
            let mut a = Writer::new(); a.varuint(u);
            let mut b = Writer::new(); b.varuint64(u);
            let (a, b) = (a.finish(), b.finish());
            assert_eq!(a, b, "varuint64 sweep {u}");
            assert_eq!(Reader::new(&a).varuint64(), Some(u));
            assert_eq!(varuint64_len(u), a.len());
            if u32::try_from(u).is_ok() {
                let mut c = Writer::new(); c.varuint32_wide(u);
                assert_eq!(c.finish(), a, "uwide sweep {u}");
                assert_eq!(Reader::new(&a).varuint32_wide(), Some(u));
                assert_eq!(varuint32_wide_len(u), Some(a.len()));
                let mut d = Writer::new(); d.count32(u as usize);
                assert_eq!(d.finish(), a, "count32 sweep {u}");
                assert_eq!(Reader::new(&a).count32(), Some(u as usize));
            } else {
                assert_eq!(varuint32_wide_len(u), None);
                let mut w = Writer::new();
                assert!(w.try_varuint32_wide(u).is_none());
                assert!(w.0.is_empty());
            }
        }
    }

    #[test]
    fn audit_len32_prefix_never_wraps() {
        // The >u32::MAX body itself is not allocated here; pin the
        // clamp the three Varuint32-prefixed writers share, plus
        // the char-boundary cut `string` applies at that limit.
        assert_eq!(len32(0), 0);
        assert_eq!(len32(u32::MAX as usize), u32::MAX as usize);
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(len32(u32::MAX as usize + 1), u32::MAX as usize);
            assert_eq!(len32(usize::MAX), u32::MAX as usize);
        }
        // Within-limit input untouched; a cut inside 'é' (2 bytes)
        // or '🧱' (4 bytes) backs up past the whole char.
        assert_eq!(truncate_utf8("velors", 6), b"velors");
        assert_eq!(truncate_utf8("aé", 2), b"a");
        assert_eq!(truncate_utf8("aé", 3), "aé".as_bytes());
        assert_eq!(truncate_utf8("a🧱", 4), b"a");
        assert_eq!(truncate_utf8("", 0), b"");
        // Valid bodies still emit prefix == body length, golden.
        let mut w = Writer::new();
        w.bytes32(b"abc");
        w.framed(b"de");
        w.string("f");
        assert_eq!(w.finish(), vec![3, b'a', b'b', b'c', 2, b'd', b'e', 1, b'f']);
    }

    // -- audit wave6: header writer / string caps / i8 / vec2 --

    #[test]
    fn audit_packet_header_writer_and_checked_ids() {
        // Golden: id 0x91 | sender 1<<10 | target 2<<12 = 0x2491,
        // LEB128 [0x91, 0x49]; reader splits it back exactly.
        let mut w = Writer::new();
        w.packet_header(0x91, 1, 2);
        let b = w.finish();
        assert_eq!(b, vec![0x91, 0x49]);
        assert_eq!(Reader::new(&b).packet_header(), Some((0x91, 1, 2)));
        // Sub-clients 0 == plain packet(), byte for byte.
        let mut a = Writer::new(); a.packet(0x12E);
        let mut b = Writer::new(); b.packet_header(0x12E, 0, 0);
        assert_eq!(a.finish(), b.finish());
        // Checked forms: boundary ids/sub-clients pass, one past
        // any field refuses and writes nothing.
        let mut w = Writer::new();
        assert!(w.try_packet(0x3FF).is_some());
        assert_eq!(w.finish(), vec![0xFF, 0x07]);
        let mut w = Writer::new();
        assert!(w.try_packet_header(0x3FF, 3, 3).is_some());
        assert_eq!(Reader::new(&w.finish()).packet_header(),
                   Some((0x3FF, 3, 3)));
        for (pid, s, t) in [(0x400u64, 0u8, 0u8), (0x91, 4, 0), (0x91, 0, 4)] {
            let mut w = Writer::new();
            w.u8(0xAA);
            assert!(w.try_packet_header(pid, s, t).is_none());
            assert_eq!(w.finish(), vec![0xAA]);
        }
    }

    #[test]
    fn audit_string_bounded_and_strict() {
        let mut w = Writer::new();
        w.string("velors");
        let b = w.finish();
        assert_eq!(Reader::new(&b).string_bounded(6).as_deref(),
                   Some("velors"));
        assert_eq!(Reader::new(&b).string_strict_bounded(6).as_deref(),
                   Some("velors"));
        // Over-cap: rejected atomically even though bytes exist.
        let mut r = Reader::new(&b);
        assert_eq!(r.string_bounded(5), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string().as_deref(), Some("velors"));
        // Invalid UTF-8: plain and strict readers both refuse
        // atomically instead of rewriting the value (wave12).
        let bad = [3, b'a', 0xFF, b'b'];
        assert_eq!(Reader::new(&bad).string(), None);
        assert_eq!(Reader::new(&bad).string_bounded(3), None);
        let mut r = Reader::new(&bad);
        assert_eq!(r.string_strict(), None);
        assert_eq!(r.pos, 0);
        // Strict still accepts real multi-byte text; truncated
        // and overlong-prefix forms stay rejected under both.
        let mut w = Writer::new();
        w.string("🧱velors");
        assert_eq!(Reader::new(&w.finish()).string_strict().as_deref(),
                   Some("🧱velors"));
        for bad in [&[5, b'a'][..],
                    &[0x83, 0x80, 0x80, 0x80, 0x80, 0x00, b'a', b'b', b'c'][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.string_strict_bounded(1024), None);
            assert_eq!(r.pos, 0);
        }
    }

    #[test]
    fn audit_i8_and_vec2_golden() {
        let mut w = Writer::new();
        w.i8(-1); w.i8(-128); w.i8(127); w.i8(0);
        let b = w.finish();
        assert_eq!(b, vec![0xFF, 0x80, 0x7F, 0x00]);
        let mut r = Reader::new(&b);
        assert_eq!(r.i8(), Some(-1));
        assert_eq!(r.i8(), Some(-128));
        assert_eq!(r.i8(), Some(127));
        assert_eq!(r.i8(), Some(0));
        assert_eq!(r.i8(), None);
        // Vec2 golden: two LE f32, same layout as vec3's head.
        let mut w = Writer::new();
        w.vec2(1.0, -2.5);
        let b = w.finish();
        assert_eq!(b, vec![0, 0, 128, 63, 0, 0, 32, 192]);
        assert_eq!(Reader::new(&b).vec2(), Some((1.0, -2.5)));
        // Truncated vec2: atomic, prefix re-readable.
        let mut r = Reader::new(&b[..5]);
        assert_eq!(r.vec2(), None);
        assert_eq!(r.pos, 0);
    }

    // -- wave7: checked composites + checked sizing --------------
    // The scalar try_* writers already existed; composites were
    // the gap. A chained try_* per component would half-write
    // on failure, so these pin validate-all-then-write, plus
    // sizing that refuses exactly where the checked writers do.

    #[test]
    fn wave7_try_block_pos_wide_atomic_and_golden() {
        // In-range: literal goldens from wave5, both variants.
        let mut w = Writer::new();
        assert!(w.try_block_pos_wide(-300, -64, 123_456).is_some());
        let b = w.finish();
        assert_eq!(b, vec![215, 4, 192, 255, 255, 255, 15, 128, 137, 15]);
        assert_eq!(block_pos_wide_len(-300, -64, 123_456), Some(b.len()));
        assert_eq!(Reader::new(&b).block_pos_wide(),
                   Some((-300, -64, 123_456)));
        let mut w = Writer::new();
        assert!(w.try_signed_block_pos_wide(-300, -64, 123_456).is_some());
        let b = w.finish();
        assert_eq!(b, vec![215, 4, 127, 128, 137, 15]);
        assert_eq!(signed_block_pos_wide_len(-300, -64, 123_456),
                   Some(b.len()));
        // i32 extremes pass; one past any single component
        // refuses and writes nothing (sentinel prefix intact) —
        // incl. z, where a chained try_* would already have
        // emitted x and y.
        for p in [(i32::MIN as i64, i32::MAX as i64, i32::MIN as i64),
                  (i32::MAX as i64, -1, i32::MAX as i64)] {
            let mut w = Writer::new();
            assert!(w.try_block_pos_wide(p.0, p.1, p.2).is_some());
            assert_eq!(block_pos_wide_len(p.0, p.1, p.2),
                       Some(w.finish().len()));
            let mut w = Writer::new();
            assert!(w.try_signed_block_pos_wide(p.0, p.1, p.2).is_some());
            assert_eq!(signed_block_pos_wide_len(p.0, p.1, p.2),
                       Some(w.finish().len()));
        }
        for p in [(1i64 << 31, 0, 0), (0, 1i64 << 31, 0),
                  (0, 0, 1i64 << 31), (0, 0, -(1i64 << 31) - 1),
                  (i64::MAX, i64::MIN, 0)] {
            let mut w = Writer::new();
            w.u8(0xAA);
            assert!(w.try_block_pos_wide(p.0, p.1, p.2).is_none(), "{p:?}");
            assert_eq!(w.finish(), vec![0xAA], "{p:?}");
            let mut w = Writer::new();
            w.u8(0xAA);
            assert!(w.try_signed_block_pos_wide(p.0, p.1, p.2).is_none(),
                    "{p:?}");
            assert_eq!(w.finish(), vec![0xAA], "{p:?}");
            assert_eq!(block_pos_wide_len(p.0, p.1, p.2), None, "{p:?}");
            assert_eq!(signed_block_pos_wide_len(p.0, p.1, p.2), None,
                       "{p:?}");
        }
        // Negative-y sizing: UBlockPos y=-64 is 5 bytes (u32
        // pattern), signed y=-64 is 1 (zigzag) — sizing must
        // not conflate the two forms.
        assert_eq!(block_pos_wide_len(0, -64, 0), Some(1 + 5 + 1));
        assert_eq!(signed_block_pos_wide_len(0, -64, 0), Some(1 + 1 + 1));
    }

    #[test]
    fn wave7_try_prefixed_and_framed32_sizing() {
        // In-range checked forms emit the saturating forms'
        // bytes exactly (literal goldens).
        let mut w = Writer::new();
        assert!(w.try_bytes32(b"abc").is_some());
        assert!(w.try_framed(b"de").is_some());
        assert!(w.try_string("f").is_some());
        assert!(w.try_bytes32(&[]).is_some());
        assert_eq!(w.finish(),
                   vec![3, b'a', b'b', b'c', 2, b'd', b'e', 1, b'f', 0]);
        // Prefix+body sizing at every LEB128 boundary.
        for (n, total) in [(0usize, 1usize), (1, 2), (127, 128),
                           (128, 130), (300, 302), (16_383, 16_385),
                           (16_384, 16_387)] {
            assert_eq!(framed32_len(n), Some(total), "n={n}");
            assert_eq!(count32_len(n), Some(total - n), "n={n}");
            let body = vec![0xAB; n];
            let mut w = Writer::new();
            assert!(w.try_framed(&body).is_some());
            assert_eq!(w.finish().len(), total, "n={n}");
        }
        // Past u32::MAX the checked writers/sizing refuse; the
        // body itself is not allocated here, sizing is the pin
        // (64-bit usize only — on 32-bit the length cannot
        // exist as a usize at all).
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(count32_len(u32::MAX as usize), Some(5));
            assert_eq!(count32_len(u32::MAX as usize + 1), None);
            assert_eq!(count32_len(usize::MAX), None);
            assert_eq!(framed32_len(u32::MAX as usize),
                       Some(5 + u32::MAX as usize));
            assert_eq!(framed32_len(u32::MAX as usize + 1), None);
            assert_eq!(framed32_len(usize::MAX), None);
        }
    }

    // -- wave8: bounded writers, bounded framed read, peeks --
    // Mirrors of the reader-side bounded forms the first
    // migrated lanes (rd_varuint32/server packet_header) sit
    // next to; pin cap-refusal atomicity and peek/consume
    // agreement so dispatch lookahead can never desync parse.

    #[test]
    fn wave8_try_bounded_writers_atomic_and_golden() {
        // At/under cap: literal goldens, identical to try_*.
        let mut w = Writer::new();
        assert!(w.try_bytes32_bounded(b"abc", 3).is_some());
        assert!(w.try_framed_bounded(b"de", 2).is_some());
        assert!(w.try_string_bounded("f", 1).is_some());
        assert!(w.try_bytes32_bounded(&[], 0).is_some());
        assert_eq!(w.finish(),
                   vec![3, b'a', b'b', b'c', 2, b'd', b'e', 1, b'f', 0]);
        // One past cap (and zero cap on non-empty): refused
        // whole, sentinel prefix intact — never clamped.
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_bytes32_bounded(b"abc", 2).is_none());
        assert!(w.try_framed_bounded(b"de", 0).is_none());
        assert!(w.try_string_bounded("velors", 5).is_none());
        assert_eq!(w.finish(), vec![0xAA]);
        // Bounded reads accept exactly what bounded writes emit.
        let mut w = Writer::new();
        assert!(w.try_framed_bounded(&[0x09, 1], 2).is_some());
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.framed_packet_bounded(2), Some(&[0x09, 1][..]));
        assert_eq!(r.remaining(), 0);
        // Over-cap framed read: atomic, prefix not consumed,
        // and the unbounded read still sees the same packet.
        let mut r = Reader::new(&b);
        assert_eq!(r.framed_packet_bounded(1), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.framed_packet(), Some(&[0x09, 1][..]));
        // Truncated framed packet under a generous cap: None,
        // pos restored (cap must not mask truncation).
        let mut r = Reader::new(&[5, 1, 2]);
        assert_eq!(r.framed_packet_bounded(usize::MAX), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave8_peek_agrees_with_consume_and_never_moves() {
        // Header with sub-clients + payload: peek == consume,
        // pos untouched by peek, payload follows the header.
        let mut w = Writer::new();
        w.packet_header(0x09, 1, 2);
        w.varint32(-300);
        w.varuint32(300);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header(), Some((0x09, 1, 2)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header(), Some((0x09, 1, 2)));
        assert_eq!(r.peek_varint32(), Some(-300));
        let at = r.pos;
        assert_eq!(r.varint32(), Some(-300));
        assert!(r.pos > at);
        assert_eq!(r.peek_varuint32(), Some(300));
        assert_eq!(r.varuint32(), Some(300));
        assert_eq!(r.remaining(), 0);
        assert_eq!(r.peek_varuint32(), None);
        assert_eq!(r.peek_packet_header(), None);
        // Wide (6-byte) header encoding: strict peek refuses,
        // exactly like the consuming read — the HeavyGate
        // classifier must keep its own fail-closed parse.
        let wide = [0x89, 0x80, 0x80, 0x80, 0x80, 0x00];
        let mut r = Reader::new(&wide);
        assert_eq!(r.peek_packet_header(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header(), None);
        assert_eq!(r.pos, 0);
        // Truncated varint32 peek: None, pos unmoved.
        let r = Reader::new(&[0x80]);
        assert_eq!(r.peek_varint32(), None);
        assert_eq!(r.pos, 0);
        // Header sizing agrees with the writer and refuses
        // exactly where try_packet/try_packet_header do.
        for (pid, s, t) in [(0u64, 0u8, 0u8), (0x09, 1, 2),
                            (0x3FF, 3, 3), (0x80, 0, 0)] {
            let mut w = Writer::new();
            assert!(w.try_packet_header(pid, s, t).is_some());
            assert_eq!(packet_header_len(pid, s, t),
                       Some(w.finish().len()), "{pid:#x}/{s}/{t}");
            let mut w = Writer::new();
            assert!(w.try_packet(pid).is_some());
            assert_eq!(packet_len(pid), Some(w.finish().len()));
        }
        assert_eq!(packet_len(0x400), None);
        assert_eq!(packet_header_len(0x400, 0, 0), None);
        assert_eq!(packet_header_len(0x09, 4, 0), None);
        assert_eq!(packet_header_len(0x09, 0, 4), None);
    }

    // -- wave9: bounded count writer / peek64 / string_ref --
    // Mirror gaps left after wave8; pin cap agreement between
    // writer and reader, peek/consume agreement at 64-bit
    // width, and zero-copy strictness (no lossy rewrite).

    #[test]
    fn wave9_try_count32_bounded_agrees_with_reader() {
        // At/under cap: literal goldens, identical to count32.
        let mut w = Writer::new();
        assert!(w.try_count32_bounded(0, 0).is_some());
        assert!(w.try_count32_bounded(300, 300).is_some());
        assert_eq!(w.finish(), vec![0, 172, 2]);
        // One past cap: refused whole, sentinel intact.
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_count32_bounded(301, 300).is_none());
        assert!(w.try_count32_bounded(1, 0).is_none());
        assert_eq!(w.finish(), vec![0xAA]);
        // Writer cap == reader cap round-trips; a tighter
        // reader cap still rejects atomically.
        let mut w = Writer::new();
        assert!(w.try_count32_bounded(1_000_000, 1_000_000).is_some());
        let b = w.finish();
        assert_eq!(Reader::new(&b).count32_bounded(1_000_000),
                   Some(1_000_000));
        let mut r = Reader::new(&b);
        assert_eq!(r.count32_bounded(999_999), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_count32(), Some(1_000_000));
        assert_eq!(r.pos, 0);
        assert_eq!(r.count32(), Some(1_000_000));
        assert!(r.at_end());
    }

    #[test]
    fn wave9_peek64_and_string_ref() {
        // Genuine-64 peek keeps wide values peek_varint32
        // refuses; peek == consume, pos unmoved by peek.
        let mut w = Writer::new();
        w.varint64(-(1i64 << 40));
        w.varuint64(1u64 << 63);
        w.string("velors");
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert!(!r.at_end());
        assert_eq!(r.peek_varint64(), Some(-(1i64 << 40)));
        assert_eq!(r.peek_varint32(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.varint64(), Some(-(1i64 << 40)));
        assert_eq!(r.peek_varuint64(), Some(1u64 << 63));
        assert_eq!(r.varuint64(), Some(1u64 << 63));
        // Zero-copy strict: same value as string_strict,
        // bounded form caps atomically.
        let at = r.pos;
        assert_eq!(r.string_ref_bounded(5), None);
        assert_eq!(r.pos, at);
        assert_eq!(r.string_ref(), Some("velors"));
        assert!(r.at_end());
        // Invalid UTF-8: string_ref and string() both refuse
        // atomically (wave12); truncated/overlong-prefix
        // forms refuse under both.
        let bad = [3, b'a', 0xFF, b'b'];
        let mut r = Reader::new(&bad);
        assert_eq!(r.string_ref(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string(), None);
        assert_eq!(r.pos, 0);
        for bad in [&[5, b'a'][..],
                    &[0x83, 0x80, 0x80, 0x80, 0x80, 0x00, b'a', b'b', b'c'][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.string_ref_bounded(1024), None);
            assert_eq!(r.pos, 0);
        }
        // Empty reader: peeks None, at_end true.
        let r = Reader::new(&[]);
        assert!(r.at_end());
        assert_eq!(r.peek_varint64(), None);
        assert_eq!(r.peek_varuint64(), None);
        assert_eq!(r.peek_count32(), None);
    }

    #[test]
    fn wave10_range_bounded_scalars_atomic_and_golden() {
        // Inclusive bounds, literal goldens: varint32(-1)=[1],
        // varint32(300)=zigzag 600=[0xD8,0x04],
        // varuint32(300)=[172,2]; identical to unbounded.
        let mut w = Writer::new();
        assert!(w.try_varint32_bounded(-1, -1, 300).is_some());
        assert!(w.try_varint32_wide_bounded(300, -1, 300).is_some());
        assert!(w.try_varuint32_bounded(300, 0, 300).is_some());
        assert!(w.try_varuint32_wide_bounded(0, 0, 300).is_some());
        assert_eq!(w.finish(), vec![1, 0xD8, 0x04, 172, 2, 0]);
        // One past either bound, empty range, and a wide
        // value inside a wide range but past i32/u32 width:
        // all refused whole, sentinel intact (no clamped alias).
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_varint32_bounded(-2, -1, 300).is_none());
        assert!(w.try_varint32_wide_bounded(301, -1, 300).is_none());
        assert!(w.try_varint32_bounded(0, 1, 0).is_none());
        assert!(w.try_varint32_wide_bounded(1i64 << 40, 0, i64::MAX)
            .is_none());
        assert!(w.try_varuint32_bounded(301, 0, 300).is_none());
        assert!(w.try_varuint32_wide_bounded(1u64 << 40, 0, u64::MAX)
            .is_none());
        assert_eq!(w.finish(), vec![0xAA]);
        // Reader: out-of-range rejects atomically, then the
        // same bytes still read unbounded; peek agrees and
        // never moves pos. Bounds past i32 never bind.
        let mut w = Writer::new();
        w.varint32(300);
        w.varuint32(300);
        w.count32(300);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint32_bounded(-1, 299), None);
        assert_eq!(r.peek_varint32_wide_bounded(-1, 300), Some(300));
        assert_eq!(r.varint32_bounded(-1, 299), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.varint32_wide_bounded(i64::MIN, i64::MAX),
                   Some(300));
        assert_eq!(r.peek_varuint32_bounded(301, 400), None);
        assert_eq!(r.peek_varuint32_wide_bounded(0, 300), Some(300));
        assert_eq!(r.varuint32_bounded(0, 299), None);
        assert_eq!(r.varuint32_wide_bounded(0, u64::MAX), Some(300));
        assert_eq!(r.peek_count32_bounded(299), None);
        assert_eq!(r.peek_count32_bounded(300), Some(300));
        assert_eq!(r.count32_bounded(299), None);
        assert_eq!(r.count32_bounded(300), Some(300));
        assert!(r.at_end());
        // Malformed 6-byte form rejects under bounded too,
        // atomically (bound never widens the 5-byte limit).
        let bad = [0x83, 0x80, 0x80, 0x80, 0x80, 0x00];
        let mut r = Reader::new(&bad);
        assert_eq!(r.varint32_bounded(i32::MIN, i32::MAX), None);
        assert_eq!(r.varuint32_bounded(0, u32::MAX), None);
        assert_eq!(r.pos, 0);
        // Sizing agrees with the bounded writers, refuses
        // exactly where they refuse (range, empty, width).
        assert_eq!(varint32_wide_bounded_len(300, -1, 300), Some(2));
        assert_eq!(varint32_wide_bounded_len(301, -1, 300), None);
        assert_eq!(varint32_wide_bounded_len(0, 1, 0), None);
        assert_eq!(varint32_wide_bounded_len(1i64 << 40, 0, i64::MAX),
                   None);
        assert_eq!(varuint32_wide_bounded_len(300, 0, 300), Some(2));
        assert_eq!(varuint32_wide_bounded_len(300, 301, 400), None);
        assert_eq!(varuint32_wide_bounded_len(1u64 << 40, 0, u64::MAX),
                   None);
    }


    // -- wave11: strict bool/header/canonical/finite/peeks --
    // Opt-in strictness only: every lenient default above
    // keeps its meaning, pinned here beside the strict form
    // so neither can drift into the other unnoticed.

    #[test]
    fn wave11_strict_bool_header_and_canonical() {
        // bool: strict accepts only 0/1 atomically; lenient
        // bool still reads the same hostile byte as true.
        let mut r = Reader::new(&[0, 1, 2]);
        assert_eq!(r.peek_bool_strict(), Some(false));
        assert_eq!(r.pos, 0);
        assert_eq!(r.bool_strict(), Some(false));
        assert_eq!(r.bool_strict(), Some(true));
        assert_eq!(r.peek_bool_strict(), None);
        assert_eq!(r.bool_strict(), None);
        assert_eq!(r.pos, 2);
        assert_eq!(r.bool(), Some(true));
        assert_eq!(Reader::new(&[]).bool_strict(), None);
        // Header: reserved bit 14 set (0x91 | 1<<14, LEB128
        // [0x91,0x81,0x01]) is ignored by packet_header and
        // refused atomically by the strict form + peek.
        let reserved = [0x91, 0x81, 0x01];
        assert_eq!(Reader::new(&reserved).packet_header(),
                   Some((0x91, 0, 0)));
        let mut r = Reader::new(&reserved);
        assert_eq!(r.peek_packet_header_strict(), None);
        assert_eq!(r.packet_header_strict(), None);
        assert_eq!(r.pos, 0);
        let mut w = Writer::new();
        w.packet_header(0x91, 1, 2);
        let b = w.finish();
        assert_eq!(b, vec![0x91, 0x49]);
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header_strict(), Some((0x91, 1, 2)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header_strict(), Some((0x91, 1, 2)));
        // Canonical: minimal forms pass at both widths;
        // overlong forms the plain readers accept are
        // refused atomically by canonical + peek.
        assert_eq!(Reader::new(&[172, 2]).varuint32_canonical(),
                   Some(300));
        assert_eq!(Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F])
                       .varuint32_canonical(),
                   Some(u32::MAX));
        assert_eq!(Reader::new(&[1]).varint32_canonical(), Some(-1));
        assert_eq!(Reader::new(&[1]).varint64_canonical(), Some(-1));
        let mut w = Writer::new();
        w.varuint64(u64::MAX);
        assert_eq!(Reader::new(&w.finish()).varuint64_canonical(),
                   Some(u64::MAX));
        for bad in [&[0x80, 0x00][..], &[172, 0x82, 0x00][..]] {
            // 0 and 300 in overlong form.
            assert!(Reader::new(bad).varuint32().is_some());
            let mut r = Reader::new(bad);
            assert_eq!(r.peek_varuint32_canonical(), None);
            assert_eq!(r.varuint32_canonical(), None);
            assert_eq!(r.pos, 0);
        }
        let mut r = Reader::new(&[0x81, 0x00]); // -1 overlong
        assert_eq!(r.varint32(), Some(-1));
        let mut r = Reader::new(&[0x81, 0x00]);
        assert_eq!(r.peek_varint32_canonical(), None);
        assert_eq!(r.varint32_canonical(), None);
        assert_eq!(r.pos, 0);
        let overlong64 = [0x80, 0x80, 0x80, 0x80, 0x80,
                          0x80, 0x80, 0x80, 0x80, 0x00];
        assert_eq!(Reader::new(&overlong64).varuint64(), Some(0));
        let mut r = Reader::new(&overlong64);
        assert_eq!(r.peek_varuint64_canonical(), None);
        assert_eq!(r.varuint64_canonical(), None);
        assert_eq!(r.peek_varint64_canonical(), None);
        assert_eq!(r.varint64_canonical(), None);
        assert_eq!(r.pos, 0);
        // Truncated canonical: None, pos restored.
        let mut r = Reader::new(&[0x80]);
        assert_eq!(r.varuint32_canonical(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave11_finite_float_vec_atomic_and_golden() {
        // Finite writers emit the plain forms' golden bytes.
        let mut w = Writer::new();
        assert!(w.try_vec3_finite(1.0, -2.5, 3.25).is_some());
        assert!(w.try_vec2_finite(1.0, -2.5).is_some());
        assert!(w.try_lef32_finite(-0.0).is_some());
        assert!(w.try_lef64_finite(1.5).is_some());
        let b = w.finish();
        assert_eq!(&b[..12],
            &[0, 0, 128, 63, 0, 0, 32, 192, 0, 0, 80, 64]);
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_vec3_finite(), Some((1.0, -2.5, 3.25)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.vec3_finite(), Some((1.0, -2.5, 3.25)));
        assert_eq!(r.peek_vec2_finite(), Some((1.0, -2.5)));
        assert_eq!(r.vec2_finite(), Some((1.0, -2.5)));
        assert_eq!(r.peek_lef32_finite().map(f32::to_bits),
                   Some(0x8000_0000)); // -0.0 is finite
        assert_eq!(r.lef32_finite().map(f32::to_bits),
                   Some(0x8000_0000));
        assert_eq!(r.lef64_finite(), Some(1.5));
        assert!(r.at_end());
        // Non-finite in any component: writer refuses whole
        // (sentinel intact, no half-written vec).
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_lef32_finite(f32::NAN).is_none());
        assert!(w.try_lef64_finite(f64::INFINITY).is_none());
        assert!(w.try_vec2_finite(1.0, f32::NEG_INFINITY).is_none());
        assert!(w.try_vec3_finite(1.0, 2.0, f32::NAN).is_none());
        assert_eq!(w.finish(), vec![0xAA]);
        // Reader: non-finite rejects atomically; the plain
        // reader still round-trips the same bits exactly.
        let mut w = Writer::new();
        w.vec3(1.0, 2.0, f32::INFINITY);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_vec3_finite(), None);
        assert_eq!(r.vec3_finite(), None);
        assert_eq!(r.pos, 0);
        let (_, _, z) = r.vec3().unwrap();
        assert!(z.is_infinite());
        let mut w = Writer::new();
        w.lef32(f32::from_bits(0x7FC0_0001)); // NaN payload
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.lef32_finite(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32().map(f32::to_bits), Some(0x7FC0_0001));
        // Truncated finite vec: atomic.
        let mut r = Reader::new(&b[..3]);
        assert_eq!(r.vec2_finite(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave11_peek_framed_string_and_bounded_sizing() {
        // Peek == consume under the same cap, pos unmoved;
        // a tighter cap peeks None and consumes nothing.
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]);
        w.string("velors");
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_framed_packet_bounded(3),
                   Some(&[0x09, 1, 2][..]));
        assert_eq!(r.peek_framed_packet_bounded(2), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.framed_packet_bounded(3),
                   Some(&[0x09, 1, 2][..]));
        assert_eq!(r.peek_string_ref_bounded(6), Some("velors"));
        assert_eq!(r.peek_string_ref_bounded(5), None);
        assert_eq!(r.string_ref_bounded(6), Some("velors"));
        assert!(r.at_end());
        // Bounded sizing refuses exactly where the bounded
        // writers/readers refuse (cap, range, empty range).
        assert_eq!(varint32_bounded_len(300, -1, 300), Some(2));
        assert_eq!(varint32_bounded_len(301, -1, 300), None);
        assert_eq!(varint32_bounded_len(0, 1, 0), None);
        assert_eq!(varuint32_bounded_len(300, 0, 300), Some(2));
        assert_eq!(varuint32_bounded_len(300, 301, 400), None);
        assert_eq!(count32_bounded_len(300, 300), Some(2));
        assert_eq!(count32_bounded_len(301, 300), None);
        assert_eq!(framed32_bounded_len(300, 300), Some(302));
        assert_eq!(framed32_bounded_len(301, 300), None);
        assert_eq!(framed32_bounded_len(0, 0), Some(1));
    }

    // Saturation is release-only behavior (debug asserts); pin it
    // where it applies so a refactor cannot turn it into wrapping.
    #[cfg(not(debug_assertions))]
    #[test]
    fn wave2_wide_adapters_saturate_not_wrap() {
        let mut w = Writer::new(); w.varint32_wide(1i64 << 40);
        assert_eq!(Reader::new(&w.finish()).varint32(), Some(i32::MAX));
        let mut w = Writer::new(); w.varint32_wide(-(1i64 << 40));
        assert_eq!(Reader::new(&w.finish()).varint32(), Some(i32::MIN));
        let mut w = Writer::new(); w.varuint32_wide(1u64 << 40);
        assert_eq!(Reader::new(&w.finish()).varuint32(), Some(u32::MAX));
        // Release packet(): id masked to 10 bits, never leaking
        // into the sub-client bits (debug builds assert instead).
        let mut w = Writer::new();
        w.packet(0x400 | 0x09);
        assert_eq!(w.finish(), vec![0x09]);
        let mut w = Writer::new();
        w.packet_header(0x400 | 0x09, 0xFF, 0xFF);
        assert_eq!(Reader::new(&w.finish()).packet_header(),
                   Some((0x09, 3, 3)));
    }

    // -- wave12: strict string reader (live caller effect) --
    // server.rs parses loom pattern / ItemStackRequest filter
    // strings / ingredient names / modal-form JSON through
    // Reader::string; packets.rs rd_string already rejected
    // invalid UTF-8 for the same field class. The lossy
    // default rewrote hostile bytes to U+FFFD instead.

    #[test]
    fn wave12_string_strict_roundtrip_and_rejects() {
        // Valid input: golden bytes and values unchanged,
        // incl. multi-byte text and the empty string; every
        // reader form agrees and consumes exactly.
        let mut w = Writer::new();
        w.string("velors");
        w.string("");
        w.string("🧱é");
        let b = w.finish();
        assert_eq!(&b[..8], &[6, b'v', b'e', b'l', b'o', b'r', b's', 0]);
        let mut r = Reader::new(&b);
        assert_eq!(r.string().as_deref(), Some("velors"));
        assert_eq!(r.string_bounded(0).as_deref(), Some(""));
        assert_eq!(r.string_strict().as_deref(), Some("🧱é"));
        assert!(r.at_end());
        // A literal U+FFFD is valid UTF-8 and round-trips;
        // only invalid encodings refuse.
        let mut w = Writer::new();
        w.string("a\u{FFFD}b");
        assert_eq!(Reader::new(&w.finish()).string().as_deref(),
                   Some("a\u{FFFD}b"));
        // Invalid forms refuse atomically under every reader:
        // lone 0xFF, overlong UTF-8 (C0 AF), UTF-16 surrogate
        // half (ED A0 80), truncated multi-byte sequence.
        // Distinct hostile inputs no longer collapse onto one
        // lossy value, and the bytes stay re-readable.
        for bad in [&[3, b'a', 0xFF, b'b'][..],
                    &[2, 0xC0, 0xAF][..],
                    &[3, 0xED, 0xA0, 0x80][..],
                    &[2, b'a', 0xC3][..],
                    &[1, 0x80][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.string(), None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
            assert_eq!(r.string_bounded(1024), None, "{bad:?}");
            assert_eq!(r.string_strict_bounded(1024), None, "{bad:?}");
            assert_eq!(r.string_ref(), None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
            assert_eq!(r.u8(), Some(bad[0]), "{bad:?}");
        }
    }

    // -- wave13: canonical length prefixes (opt-in) -----------
    // Wave11 canonical covered scalar varints only; a length
    // prefix's width is unrecoverable after a plain read, so
    // framed/string/count canonicality must live in the
    // reader. Plain readers keep accepting overlong prefixes.

    #[test]
    fn wave13_canonical_length_prefixes_atomic_and_golden() {
        // Minimal prefixes: golden bytes, every form agrees.
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]);
        w.string("velors");
        w.framed(&[]);
        let b = w.finish();
        assert_eq!(b, vec![3, 0x09, 1, 2,
                           6, b'v', b'e', b'l', b'o', b'r', b's', 0]);
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_framed_packet_canonical_bounded(3),
                   Some(&[0x09, 1, 2][..]));
        assert_eq!(r.pos, 0);
        assert_eq!(r.framed_packet_canonical(),
                   Some(&[0x09, 1, 2][..]));
        assert_eq!(r.peek_string_ref_canonical_bounded(6),
                   Some("velors"));
        assert_eq!(r.string_canonical().as_deref(), Some("velors"));
        assert_eq!(r.bytes32_canonical(), Some(&[][..]));
        assert!(r.at_end());
        // 300-byte body: minimal prefix [172, 2] passes
        // canonical; the same body under overlong
        // [172, 0x82, 0x00] passes plain, refuses canonical.
        let mut minimal = vec![172, 2];
        minimal.extend_from_slice(&[0xAB; 300]);
        assert_eq!(Reader::new(&minimal)
                       .framed_packet_canonical_bounded(300)
                       .map(|p| p.len()),
                   Some(300));
        let mut overlong = vec![172, 0x82, 0x00];
        overlong.extend_from_slice(&[0xAB; 300]);
        assert_eq!(Reader::new(&overlong)
                       .framed_packet().map(|p| p.len()),
                   Some(300));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_framed_packet_canonical_bounded(300),
                   None);
        assert_eq!(r.framed_packet_canonical(), None);
        assert_eq!(r.pos, 0);
        // Overlong prefix for len 3 / len 0: plain accepts,
        // every canonical form refuses atomically and the
        // bytes stay re-readable by the plain reader.
        for bad in [&[0x83, 0x80, 0x00, b'a', b'b', b'c'][..],
                    &[0x80, 0x00][..]] {
            assert!(Reader::new(bad).framed_packet().is_some());
            assert!(Reader::new(bad).string().is_some());
            let mut r = Reader::new(bad);
            assert_eq!(r.framed_packet_canonical(), None, "{bad:?}");
            assert_eq!(r.bytes32_canonical_bounded(1024), None,
                       "{bad:?}");
            assert_eq!(r.string_canonical(), None, "{bad:?}");
            assert_eq!(r.string_ref_canonical(), None, "{bad:?}");
            assert_eq!(r.string_canonical_bounded(1024), None,
                       "{bad:?}");
            assert_eq!(r.peek_string_ref_canonical_bounded(1024),
                       None, "{bad:?}");
            assert_eq!(r.pos, 0, "{bad:?}");
            assert!(r.framed_packet().is_some(), "{bad:?}");
        }
        // Cap and canonicality compose: minimal but over-cap
        // refuses; invalid UTF-8 still refuses (wave12) even
        // under a minimal prefix; truncated body is atomic.
        let mut r = Reader::new(&[6, b'v', b'e', b'l', b'o', b'r', b's']);
        assert_eq!(r.string_canonical_bounded(5), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_ref_canonical_bounded(6), Some("velors"));
        let mut r = Reader::new(&[3, b'a', 0xFF, b'b']);
        assert_eq!(r.string_canonical(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[5, b'a', b'b']);
        assert_eq!(r.framed_packet_canonical(), None);
        assert_eq!(r.pos, 0);
        // Scalar mirrors: count/wide canonical goldens,
        // overlong and over-cap refusals, peek agreement.
        assert_eq!(Reader::new(&[172, 2]).count32_canonical(),
                   Some(300));
        assert_eq!(Reader::new(&[172, 2])
                       .count32_canonical_bounded(300),
                   Some(300));
        let mut r = Reader::new(&[172, 2]);
        assert_eq!(r.peek_count32_canonical(), Some(300));
        assert_eq!(r.peek_count32_canonical_bounded(299), None);
        assert_eq!(r.count32_canonical_bounded(299), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.count32(), Some(300));
        let mut r = Reader::new(&[172, 0x82, 0x00]);
        assert_eq!(r.count32(), Some(300));
        let mut r = Reader::new(&[172, 0x82, 0x00]);
        assert_eq!(r.peek_count32_canonical(), None);
        assert_eq!(r.count32_canonical(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(Reader::new(&[1]).varint32_wide_canonical(),
                   Some(-1));
        assert_eq!(Reader::new(&[172, 2])
                       .varuint32_wide_canonical(),
                   Some(300));
        let mut r = Reader::new(&[0x81, 0x00]); // -1 overlong
        assert_eq!(r.varint32_wide(), Some(-1));
        let mut r = Reader::new(&[0x81, 0x00]);
        assert_eq!(r.varint32_wide_canonical(), None);
        assert_eq!(r.varuint32_wide_canonical(), None);
        assert_eq!(r.pos, 0);
    }

    // -- wave14: strictness axes compose (opt-in) -----------
    // Canonical x range-bounded scalars, canonical composite
    // fields (block_pos / packet_header), range-bounded
    // genuine-64, missing peeks, framed atomicity past end.

    #[test]
    fn wave14_canonical_bounded_scalars_atomic_and_golden() {
        // Minimal + in-range: golden bytes, peek == consume.
        let mut w = Writer::new();
        w.varint32(-1); w.varuint32(300); w.varint64(1i64 << 40);
        let b = w.finish();
        assert_eq!(b, vec![1, 172, 2, 0x80, 0x80, 0x80, 0x80, 0x80, 0x40]);
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint32_canonical_bounded(-1, 0), Some(-1));
        assert_eq!(r.varint32_canonical_bounded(-1, 0), Some(-1));
        assert_eq!(r.peek_varuint32_canonical_bounded(0, 300), Some(300));
        assert_eq!(r.varuint32_wide_canonical_bounded(0, 300), Some(300));
        // Genuine-64 width kept: value past i32 passes the
        // 64-bit bounded/canonical readers, never narrows.
        assert_eq!(r.peek_varint64_canonical_bounded(0, 1i64 << 41),
                   Some(1i64 << 40));
        assert_eq!(r.varint64_bounded(0, 1i64 << 41), Some(1i64 << 40));
        assert!(r.at_end());
        // Overlong: plain/bounded accept, canonical-bounded
        // refuses atomically even though value is in range.
        let mut r = Reader::new(&[0x81, 0x00]); // -1 overlong
        assert_eq!(r.varint32_bounded(-1, 0), Some(-1));
        let mut r = Reader::new(&[0x81, 0x00]);
        assert_eq!(r.peek_varint32_canonical_bounded(-1, 0), None);
        assert_eq!(r.varint32_canonical_bounded(-1, 0), None);
        assert_eq!(r.varint32_wide_canonical_bounded(-1, 0), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.varint32(), Some(-1)); // still re-readable
        // Minimal but out of range / empty range: canonical
        // alone accepts, canonical-bounded refuses atomically.
        let mut r = Reader::new(&[172, 2]); // 300
        assert_eq!(r.varuint32_canonical(), Some(300));
        let mut r = Reader::new(&[172, 2]);
        assert_eq!(r.varuint32_canonical_bounded(0, 299), None);
        assert_eq!(r.varuint32_wide_canonical_bounded(301, 300), None);
        assert_eq!(r.varuint64_canonical_bounded(0, 299), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.count32(), Some(300));
        // 64-bit overlong + out-of-range, wide peeks.
        let mut r = Reader::new(&[0x80, 0x00]); // 0 overlong
        assert_eq!(r.varint64_bounded(0, 0), Some(0));
        let r = Reader::new(&[0x80, 0x00]);
        assert_eq!(r.peek_varint64_canonical_bounded(0, 0), None);
        assert_eq!(r.peek_varuint64_canonical_bounded(0, 0), None);
        assert_eq!(r.peek_varint32_wide_canonical(), None);
        assert_eq!(r.peek_varuint32_wide_canonical(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(Reader::new(&[1]).peek_varint32_wide_canonical(),
                   Some(-1));
        assert_eq!(Reader::new(&[172, 2])
                       .peek_varuint32_wide_canonical(), Some(300));
    }

    #[test]
    fn wave14_bounded64_writer_and_sizing() {
        // In-range bytes identical to plain 64-bit writers,
        // incl. values a 32-bit bounded writer would refuse.
        let mut w = Writer::new();
        assert!(w.try_varint64_bounded(1i64 << 40, 0, 1i64 << 41)
                  .is_some());
        assert!(w.try_varuint64_bounded(u64::MAX, 0, u64::MAX).is_some());
        let b = w.finish();
        let mut plain = Writer::new();
        plain.varint64(1i64 << 40); plain.varuint64(u64::MAX);
        assert_eq!(b, plain.finish());
        assert_eq!(varint64_bounded_len(1i64 << 40, 0, 1i64 << 41),
                   Some(6));
        assert_eq!(varuint64_bounded_len(u64::MAX, 0, u64::MAX),
                   Some(10));
        // Out of range / empty range: nothing written.
        let mut w = Writer::new(); w.u8(0xEE);
        assert!(w.try_varint64_bounded(-1, 0, 10).is_none());
        assert!(w.try_varint64_bounded(5, 10, 0).is_none());
        assert!(w.try_varuint64_bounded(11, 0, 10).is_none());
        assert_eq!(w.finish(), vec![0xEE]);
        assert_eq!(varint64_bounded_len(-1, 0, 10), None);
        assert_eq!(varuint64_bounded_len(11, 0, 10), None);
        // Reader mirror: peek == consume, atomic refusal.
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint64_bounded(0, 1i64 << 41),
                   Some(1i64 << 40));
        assert_eq!(r.varint64_bounded(1, 1i64 << 41), Some(1i64 << 40));
        assert_eq!(r.peek_varuint64_bounded(0, u64::MAX - 1), None);
        assert_eq!(r.varuint64_bounded(0, u64::MAX - 1), None);
        assert_eq!(r.varuint64(), Some(u64::MAX));
        assert!(r.at_end());
    }

    #[test]
    fn wave14_canonical_block_pos_and_header() {
        // Minimal components: golden bytes, sizing agrees,
        // every canonical form + peek agrees, exact consume.
        let mut w = Writer::new();
        w.block_pos(-1, -64, 300);
        let b = w.finish();
        assert_eq!(b.len(), block_pos_len(-1, -64, 300));
        assert_eq!(b.len(), block_pos_wide_len(-1, -64, 300).unwrap());
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_block_pos_canonical(), Some((-1, -64, 300)));
        assert_eq!(r.peek_block_pos_wide_canonical(),
                   Some((-1, -64, 300)));
        assert_eq!(r.block_pos_canonical(), Some((-1, -64, 300)));
        assert!(r.at_end());
        let mut w = Writer::new();
        w.signed_block_pos(-1, -64, 300);
        let b = w.finish();
        assert_eq!(b.len(), signed_block_pos_len(-1, -64, 300));
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_signed_block_pos_canonical(),
                   Some((-1, -64, 300)));
        assert_eq!(r.signed_block_pos_wide_canonical(),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        // One overlong component (y = 0 as [0x80, 0x00]):
        // plain accepts, canonical refuses whole position
        // atomically, bytes stay re-readable plainly.
        let bad = [1u8, 0x80, 0x00, 1]; // x=-1, y=0 overlong, z=-1
        assert_eq!(Reader::new(&bad).block_pos(), Some((-1, 0, -1)));
        let mut r = Reader::new(&bad);
        assert_eq!(r.peek_block_pos_canonical(), None);
        assert_eq!(r.block_pos_canonical(), None);
        assert_eq!(r.block_pos_wide_canonical(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos(), Some((-1, 0, -1)));
        let bad = [1u8, 0x80, 0x00, 1]; // signed y=0 overlong
        assert_eq!(Reader::new(&bad).signed_block_pos(),
                   Some((-1, 0, -1)));
        let mut r = Reader::new(&bad);
        assert_eq!(r.peek_signed_block_pos_canonical(), None);
        assert_eq!(r.signed_block_pos_canonical(), None);
        assert_eq!(r.signed_block_pos_wide_canonical(), None);
        assert_eq!(r.pos, 0);
        // Truncated canonical position is atomic too.
        let mut r = Reader::new(&[1, 2]);
        assert_eq!(r.block_pos_canonical(), None);
        assert_eq!(r.pos, 0);
        // Header: minimal + no reserved bits passes all;
        // overlong passes plain/strict, refuses canonical;
        // reserved bits pass plain/canonical, refuse strict.
        let mut w = Writer::new();
        w.packet_header(0x09, 1, 2);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header_canonical(), Some((9, 1, 2)));
        assert_eq!(r.peek_packet_header_strict_canonical(),
                   Some((9, 1, 2)));
        assert_eq!(r.packet_header_strict_canonical(), Some((9, 1, 2)));
        assert!(r.at_end());
        let overlong = [0x89u8, 0x80, 0x00]; // id 9 overlong
        assert_eq!(Reader::new(&overlong).packet_header(),
                   Some((9, 0, 0)));
        assert_eq!(Reader::new(&overlong).packet_header_strict(),
                   Some((9, 0, 0)));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_packet_header_canonical(), None);
        assert_eq!(r.packet_header_canonical(), None);
        assert_eq!(r.packet_header_strict_canonical(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header(), Some((9, 0, 0)));
        let reserved = [0x89u8, 0x80, 0x01]; // id 9 | bit 14, minimal
        assert_eq!(Reader::new(&reserved).packet_header(),
                   Some((9, 0, 0)));
        assert_eq!(Reader::new(&reserved).packet_header_canonical(),
                   Some((9, 0, 0)));
        let mut r = Reader::new(&reserved);
        assert_eq!(r.peek_packet_header_strict_canonical(), None);
        assert_eq!(r.packet_header_strict_canonical(), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave14_peek_gaps_and_framed_atomic_past_end() {
        // peek_lef64_finite mirrors lef64_finite exactly.
        let mut w = Writer::new(); w.lef64(1.5); w.lef64(f64::NAN);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_lef64_finite(), Some(1.5));
        assert_eq!(r.lef64_finite(), Some(1.5));
        assert_eq!(r.peek_lef64_finite(), None);
        assert_eq!(r.lef64_finite(), None);
        assert_eq!(r.pos, 8);
        assert!(r.lef64().unwrap().is_nan()); // plain unchanged
        // Unbounded framed/string_ref peeks + bytes32 peeks.
        let mut w = Writer::new();
        w.framed(&[0x09, 1]); w.string("velors");
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_framed_packet(), Some(&[0x09, 1][..]));
        assert_eq!(r.peek_framed_packet_canonical(),
                   Some(&[0x09, 1][..]));
        assert_eq!(r.peek_bytes32_bounded(2), Some(&[0x09, 1][..]));
        assert_eq!(r.peek_bytes32_bounded(1), None);
        assert_eq!(r.peek_bytes32_canonical_bounded(2),
                   Some(&[0x09, 1][..]));
        assert_eq!(r.pos, 0);
        assert_eq!(r.framed_packet(), Some(&[0x09, 1][..]));
        assert_eq!(r.peek_string_ref(), Some("velors"));
        assert_eq!(r.peek_string_ref_canonical(), Some("velors"));
        assert_eq!(r.string_ref(), Some("velors"));
        assert!(r.at_end());
        // Overlong prefix: plain peeks accept, canonical refuse.
        let overlong = [0x83u8, 0x80, 0x00, b'a', b'b', b'c'];
        let r = Reader::new(&overlong);
        assert_eq!(r.peek_framed_packet(), Some(&b"abc"[..]));
        assert_eq!(r.peek_framed_packet_canonical(), None);
        assert_eq!(r.peek_bytes32_canonical_bounded(3), None);
        assert_eq!(r.peek_string_ref(), Some("abc"));
        assert_eq!(r.peek_string_ref_canonical(), None);
        assert_eq!(r.pos, 0);
        // Framed failure atomic even with pos past the end
        // (public field): prefix must not stay consumed.
        let mut r = Reader { buf: &[0], pos: 5 };
        assert_eq!(r.framed_packet(), None);
        assert_eq!(r.pos, 5);
        let mut r = Reader { buf: &[0], pos: 5 };
        assert_eq!(r.framed_packet_canonical(), None);
        assert_eq!(r.pos, 5);
        // Normal empty frame at exact end still succeeds.
        let mut r = Reader::new(&[0]);
        assert_eq!(r.framed_packet(), Some(&[][..]));
        assert!(r.at_end());
    }

    #[test]
    fn wave15_bounded_block_pos_atomic_and_golden() {
        let (min, max) = ((-30_000_000, -64, -30_000_000),
                          (30_000_000, 320, 30_000_000));
        // In-box: byte-identical to the plain writers,
        // sizing agrees with the emitted length.
        let mut a = Writer::new(); a.block_pos(-5, -64, 70000);
        let mut b = Writer::new();
        assert!(b.try_block_pos_bounded(-5, -64, 70000, min, max)
            .is_some());
        assert_eq!(a.finish(), b.0);
        assert_eq!(block_pos_bounded_len(-5, -64, 70000, min, max),
                   Some(b.0.len()));
        let mut a = Writer::new(); a.signed_block_pos(-5, -64, 70000);
        let mut b = Writer::new();
        assert!(b.try_signed_block_pos_bounded(
            -5, -64, 70000, min, max).is_some());
        assert_eq!(a.finish(), b.0);
        assert_eq!(signed_block_pos_bounded_len(
            -5, -64, 70000, min, max), Some(b.0.len()));
        // Out-of-box on any component: refused whole,
        // buffer unchanged (no half-written position).
        for p in [(30_000_001, 0, 0), (0, 321, 0), (0, -65, 0),
                  (0, 0, -30_000_001)] {
            let mut w = Writer::new(); w.u8(0xAA);
            assert!(w.try_block_pos_bounded(p.0, p.1, p.2, min, max)
                .is_none());
            assert!(w.try_signed_block_pos_bounded(
                p.0, p.1, p.2, min, max).is_none());
            assert_eq!(w.0, vec![0xAA]);
            assert_eq!(block_pos_bounded_len(p.0, p.1, p.2, min, max),
                       None);
            assert_eq!(signed_block_pos_bounded_len(
                p.0, p.1, p.2, min, max), None);
        }
        // Empty component range refuses everything.
        let mut w = Writer::new();
        assert!(w.try_block_pos_bounded(
            0, 0, 0, (1, -64, -1), (-1, 320, 1)).is_none());
        assert!(w.0.is_empty());
        assert_eq!(block_pos_bounded_len(
            0, 0, 0, (1, -64, -1), (-1, 320, 1)), None);
        // Wide: in-box bytes identical; a >i32 coordinate
        // inside a wider i64 box is still refused (the
        // box never widens the wire), buffer unchanged.
        let (wmin, wmax) = ((-30_000_000i64, -64, -30_000_000),
                            (30_000_000i64, 320, 30_000_000));
        let mut a = Writer::new(); a.block_pos_wide(-5, -64, 70000);
        let mut b = Writer::new();
        assert!(b.try_block_pos_wide_bounded(
            -5, -64, 70000, wmin, wmax).is_some());
        assert_eq!(a.finish(), b.0);
        assert_eq!(block_pos_wide_bounded_len(
            -5, -64, 70000, wmin, wmax), Some(b.0.len()));
        let mut w = Writer::new(); w.u8(0xAA);
        let huge = (i64::MIN, i64::MIN, i64::MIN);
        let huge_max = (i64::MAX, i64::MAX, i64::MAX);
        assert!(w.try_block_pos_wide_bounded(
            i32::MAX as i64 + 1, 0, 0, huge, huge_max).is_none());
        assert!(w.try_signed_block_pos_wide_bounded(
            0, i32::MIN as i64 - 1, 0, huge, huge_max).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert_eq!(block_pos_wide_bounded_len(
            i32::MAX as i64 + 1, 0, 0, huge, huge_max), None);
        assert_eq!(signed_block_pos_wide_bounded_len(
            0, i32::MIN as i64 - 1, 0, huge, huge_max), None);
        // Reader: in-box round-trips (incl. negative y via
        // the u32 bit pattern), out-of-box refuses
        // atomically and the plain reader still sees it.
        let mut w = Writer::new();
        w.block_pos(-5, -64, 70000); w.block_pos(0, 321, 0);
        w.signed_block_pos(1, -2, 3);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_block_pos_bounded(min, max),
                   Some((-5, -64, 70000)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_bounded(min, max),
                   Some((-5, -64, 70000)));
        let at = r.pos;
        assert_eq!(r.peek_block_pos_bounded(min, max), None);
        assert_eq!(r.block_pos_bounded(min, max), None);
        assert_eq!(r.pos, at);
        assert_eq!(r.block_pos(), Some((0, 321, 0)));
        assert_eq!(r.signed_block_pos_bounded(min, max),
                   Some((1, -2, 3)));
        assert!(r.at_end());
        // Wide reader + empty range.
        let mut w = Writer::new(); w.block_pos_wide(-5, -64, 70000);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_block_pos_wide_bounded(wmin, wmax),
                   Some((-5, -64, 70000)));
        assert_eq!(r.block_pos_wide_bounded(
            (1, -64, -1), (-1, 320, 1)), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_wide_bounded(wmin, wmax),
                   Some((-5, -64, 70000)));
        assert!(r.at_end());
    }

    #[test]
    fn wave15_plain_peeks_agree_and_at_end_exact() {
        // Plain peeks mirror the plain tolerant readers:
        // nonzero bool and overlong varint peek as values
        // (strict/canonical peeks refuse the same bytes),
        // pos never moves.
        let buf = [2u8, 0xFF, 0x83, 0x80, 0x00];
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bool(), Some(true));
        assert_eq!(r.peek_bool_strict(), None);
        assert_eq!(r.bool(), Some(true));
        assert_eq!(r.peek_i8(), Some(-1));
        assert_eq!(r.i8(), Some(-1));
        assert_eq!(r.peek_varint32_wide(), Some(-2));
        assert_eq!(r.peek_varuint32_wide(), Some(3));
        assert_eq!(r.peek_varint32_canonical(), None);
        assert_eq!(r.pos, 2);
        assert_eq!(r.varint32_wide(), Some(-2));
        assert!(r.at_end());
        // Composite plain peeks agree with consuming reads.
        let mut w = Writer::new();
        w.bytes32(&[9, 8]); w.block_pos(-1, -64, 2);
        w.signed_block_pos(3, -4, 5); w.vec2(1.5, -2.5);
        w.vec3(1.0, 2.0, 3.0); w.uuid(&[7u8; 16]);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bytes32(), Some(&[9, 8][..]));
        assert_eq!(r.peek_bytes32_canonical(), Some(&[9, 8][..]));
        assert_eq!(r.peek_bytes(3), Some(&[2, 9, 8][..]));
        assert_eq!(r.pos, 0);
        assert_eq!(r.bytes32(), Some(&[9, 8][..]));
        assert_eq!(r.peek_block_pos(), Some((-1, -64, 2)));
        assert_eq!(r.peek_block_pos_wide(), Some((-1, -64, 2)));
        assert_eq!(r.block_pos(), Some((-1, -64, 2)));
        assert_eq!(r.peek_signed_block_pos(), Some((3, -4, 5)));
        assert_eq!(r.peek_signed_block_pos_wide(), Some((3, -4, 5)));
        assert_eq!(r.signed_block_pos(), Some((3, -4, 5)));
        assert_eq!(r.peek_vec2(), Some((1.5, -2.5)));
        assert_eq!(r.vec2(), Some((1.5, -2.5)));
        assert_eq!(r.peek_vec3(), Some((1.0, 2.0, 3.0)));
        assert_eq!(r.vec3(), Some((1.0, 2.0, 3.0)));
        assert_eq!(r.peek_uuid(), Some([7u8; 16]));
        assert_eq!(r.uuid(), Some([7u8; 16]));
        assert!(r.at_end());
        // Truncated composite peeks refuse, pos unmoved.
        let r = Reader::new(&[0x80]);
        assert_eq!(r.peek_block_pos(), None);
        assert_eq!(r.peek_vec3(), None);
        assert_eq!(r.peek_uuid(), None);
        assert_eq!(r.peek_bytes(2), None);
        assert_eq!(r.pos, 0);
        // at_end is exact: trailing bytes and a cursor
        // past the end (public field) both fail it.
        assert!(!Reader::new(&[1]).at_end());
        assert!(Reader::new(&[]).at_end());
        assert!(!Reader { buf: &[0], pos: 5 }.at_end());
        assert_eq!(Reader { buf: &[0], pos: 5 }.remaining(), 0);
    }

    #[test]
    fn wave16_canonical_bounded_block_pos_atomic_and_golden() {
        let (min, max) = ((-30_000_000, -64, -30_000_000),
                          (30_000_000, 320, 30_000_000));
        // Canonical + in-box: round-trips, peek agrees
        // and never moves, sizing (bounded) matches.
        let mut w = Writer::new();
        w.block_pos(-5, -64, 70000);
        w.signed_block_pos(1, -2, 3);
        w.block_pos(0, 321, 0); // canonical, out of box
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_block_pos_canonical_bounded(min, max),
                   Some((-5, -64, 70000)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_canonical_bounded(min, max),
                   Some((-5, -64, 70000)));
        assert_eq!(block_pos_bounded_len(-5, -64, 70000, min, max),
                   Some(r.pos));
        assert_eq!(r.peek_signed_block_pos_canonical_bounded(
                       min, max),
                   Some((1, -2, 3)));
        assert_eq!(r.signed_block_pos_canonical_bounded(min, max),
                   Some((1, -2, 3)));
        // Canonical but out of box: refused atomically;
        // the canonical-only reader still sees it.
        let at = r.pos;
        assert_eq!(r.peek_block_pos_canonical_bounded(min, max),
                   None);
        assert_eq!(r.block_pos_canonical_bounded(min, max), None);
        assert_eq!(r.pos, at);
        assert_eq!(r.block_pos_canonical(), Some((0, 321, 0)));
        assert!(r.at_end());
        // Overlong component, in box: refused atomically
        // on each component position; the bounded-only
        // reader still accepts the same bytes (tolerance
        // unchanged), proving both axes bind.
        // x=-1 overlong [81 00], y=64 [40], z=2 zigzag [04].
        let over_x = [0x81, 0x00, 0x40, 0x04];
        // x=-1 [01], y=64 overlong [C0 00], z=2 [04].
        let over_y = [0x01, 0xC0, 0x00, 0x04];
        // x=-1 [01], y=64 [40], z=2 overlong [84 00].
        let over_z = [0x01, 0x40, 0x84, 0x00];
        for buf in [over_x, over_y, over_z] {
            let mut r = Reader::new(&buf);
            assert_eq!(r.peek_block_pos_canonical_bounded(
                           min, max), None);
            assert_eq!(r.block_pos_canonical_bounded(min, max),
                       None);
            assert_eq!(r.pos, 0);
            assert_eq!(r.block_pos_bounded(min, max),
                       Some((-1, 64, 2)));
            assert!(r.at_end());
        }
        // Signed form: overlong y (zigzag -2 = 3, [83 00])
        // in box refused; bounded-only accepts.
        let buf = [0x02, 0x83, 0x00, 0x06];
        let mut r = Reader::new(&buf);
        assert_eq!(r.signed_block_pos_canonical_bounded(min, max),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.signed_block_pos_bounded(min, max),
                   Some((1, -2, 3)));
        // Empty component range refuses even canonical
        // in-range bytes, atomically.
        let mut w = Writer::new(); w.block_pos(0, 0, 0);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.block_pos_canonical_bounded(
            (1, -64, -1), (-1, 320, 1)), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_canonical(), Some((0, 0, 0)));
        // Wide mirrors: canonical + in-box round-trips;
        // overlong and out-of-box refuse atomically.
        let (wmin, wmax) = ((-30_000_000i64, -64, -30_000_000),
                            (30_000_000i64, 320, 30_000_000));
        let mut w = Writer::new();
        w.block_pos_wide(-5, -64, 70000);
        w.signed_block_pos_wide(1, -2, 3);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_block_pos_wide_canonical_bounded(
                       wmin, wmax),
                   Some((-5, -64, 70000)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_wide_canonical_bounded(wmin, wmax),
                   Some((-5, -64, 70000)));
        assert_eq!(r.peek_signed_block_pos_wide_canonical_bounded(
                       wmin, wmax),
                   Some((1, -2, 3)));
        assert_eq!(r.signed_block_pos_wide_canonical_bounded(
                       wmin, wmax),
                   Some((1, -2, 3)));
        assert!(r.at_end());
        let mut r = Reader::new(&over_y);
        assert_eq!(r.block_pos_wide_canonical_bounded(wmin, wmax),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_wide_bounded(wmin, wmax),
                   Some((-1, 64, 2)));
    }
    #[test]
    fn wave17_be_floats_and_fixed_width_peeks() {
        // Golden big-endian float bytes (1.5f32 =
        // 0x3FC00000, -2.25f64 = 0xC002000000000000),
        // peek agrees and never moves, consume matches.
        let mut w = Writer::new();
        w.bef32(1.5); w.bef64(-2.25);
        w.le16(0x1234); w.lei16(-2); w.le32(0xDEAD_BEEF);
        w.lei32(-3); w.le64(0x0102_0304_0506_0708);
        w.lei64(-4); w.lef32(0.5); w.lef64(-0.25);
        w.be16(0x1234); w.bei16(-2); w.be32(0xDEAD_BEEF);
        w.bei32(-3); w.be64(0x0102_0304_0506_0708);
        w.bei64(-4);
        let buf = w.finish();
        assert_eq!(&buf[0..4], &[0x3F, 0xC0, 0x00, 0x00]);
        assert_eq!(&buf[4..12],
                   &[0xC0, 0x02, 0, 0, 0, 0, 0, 0]);
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bef32(), Some(1.5));
        assert_eq!(r.peek_bef32_finite(), Some(1.5));
        assert_eq!(r.pos, 0);
        assert_eq!(r.bef32(), Some(1.5));
        assert_eq!(r.peek_bef64(), Some(-2.25));
        assert_eq!(r.peek_bef64_finite(), Some(-2.25));
        assert_eq!(r.bef64_finite(), Some(-2.25));
        macro_rules! peek_then_read {
            ($peek:ident, $read:ident, $want:expr) => {{
                let at = r.pos;
                assert_eq!(r.$peek(), Some($want));
                assert_eq!(r.pos, at);
                assert_eq!(r.$read(), Some($want));
            }};
        }
        peek_then_read!(peek_le16, le16, 0x1234u16);
        peek_then_read!(peek_lei16, lei16, -2i16);
        peek_then_read!(peek_le32, le32, 0xDEAD_BEEFu32);
        peek_then_read!(peek_lei32, lei32, -3i32);
        peek_then_read!(peek_le64, le64, 0x0102_0304_0506_0708u64);
        peek_then_read!(peek_lei64, lei64, -4i64);
        peek_then_read!(peek_lef32, lef32, 0.5f32);
        peek_then_read!(peek_lef64, lef64, -0.25f64);
        peek_then_read!(peek_be16, be16, 0x1234u16);
        peek_then_read!(peek_bei16, bei16, -2i16);
        peek_then_read!(peek_be32, be32, 0xDEAD_BEEFu32);
        peek_then_read!(peek_bei32, bei32, -3i32);
        peek_then_read!(peek_be64, be64, 0x0102_0304_0506_0708u64);
        peek_then_read!(peek_bei64, bei64, -4i64);
        assert!(r.at_end());
        // Non-finite: plain bef keeps the NaN payload
        // bit-exact; finite writer/reader/peek refuse
        // atomically (buffer / pos unchanged).
        let nan32 = f32::from_bits(0x7FC0_0001);
        let mut w = Writer::new();
        assert!(w.try_bef32_finite(nan32).is_none());
        assert!(w.try_bef32_finite(f32::INFINITY).is_none());
        assert!(w.try_bef64_finite(f64::NAN).is_none());
        assert!(w.0.is_empty());
        w.bef32(nan32); w.bef64(f64::NEG_INFINITY);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bef32_finite(), None);
        assert_eq!(r.bef32_finite(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_bef32().map(f32::to_bits),
                   Some(0x7FC0_0001));
        assert_eq!(r.bef32().map(f32::to_bits),
                   Some(0x7FC0_0001));
        assert_eq!(r.peek_bef64_finite(), None);
        assert_eq!(r.bef64_finite(), None);
        assert_eq!(r.pos, 4);
        assert_eq!(r.bef64(), Some(f64::NEG_INFINITY));
        assert!(r.at_end());
        // Truncation: every fixed-width peek/read
        // refuses and consumes nothing.
        let short = [0x01u8, 0x02, 0x03];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_le32(), None);
        assert_eq!(r.peek_bef32(), None);
        assert_eq!(r.peek_le64(), None);
        assert_eq!(r.peek_bef64(), None);
        assert_eq!(r.bef32(), None);
        assert_eq!(r.bef64_finite(), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_le16(), Some(0x0201));
        assert_eq!(r.peek_be16(), Some(0x0102));
    }
    #[test]
    fn wave18_finite_bounded_floats_vecs_atomic_and_golden() {
        // In-box (bounds inclusive) bytes are identical
        // to the plain writers; peek agrees, never
        // moves, consume matches.
        let mut w = Writer::new();
        assert!(w.try_lef32_finite_bounded(-1.5, -1.5, 2.5)
            .is_some());
        assert!(w.try_lef64_finite_bounded(2.5, -1.5, 2.5)
            .is_some());
        assert!(w.try_bef32_finite_bounded(1.5, -1.5, 2.5)
            .is_some());
        assert!(w.try_bef64_finite_bounded(-2.25, -2.25, 0.0)
            .is_some());
        assert!(w.try_vec2_finite_bounded(
            -180.0, 90.0, (-180.0, -90.0), (180.0, 90.0))
            .is_some());
        assert!(w.try_vec3_finite_bounded(
            1.0, -64.0, 70000.0,
            (-30000000.0, -64.0, -30000000.0),
            (30000000.0, 320.0, 30000000.0)).is_some());
        let mut plain = Writer::new();
        plain.lef32(-1.5); plain.lef64(2.5);
        plain.bef32(1.5); plain.bef64(-2.25);
        plain.vec2(-180.0, 90.0);
        plain.vec3(1.0, -64.0, 70000.0);
        let buf = w.finish();
        assert_eq!(buf, plain.finish());
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_lef32_finite_bounded(-1.5, 2.5),
                   Some(-1.5));
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32_finite_bounded(-1.5, 2.5),
                   Some(-1.5));
        assert_eq!(r.peek_lef64_finite_bounded(-1.5, 2.5),
                   Some(2.5));
        assert_eq!(r.lef64_finite_bounded(-1.5, 2.5),
                   Some(2.5));
        assert_eq!(r.peek_bef32_finite_bounded(-1.5, 2.5),
                   Some(1.5));
        assert_eq!(r.bef32_finite_bounded(-1.5, 2.5),
                   Some(1.5));
        assert_eq!(r.peek_bef64_finite_bounded(-2.25, 0.0),
                   Some(-2.25));
        assert_eq!(r.bef64_finite_bounded(-2.25, 0.0),
                   Some(-2.25));
        assert_eq!(r.peek_vec2_finite_bounded(
                       (-180.0, -90.0), (180.0, 90.0)),
                   Some((-180.0, 90.0)));
        assert_eq!(r.vec2_finite_bounded(
                       (-180.0, -90.0), (180.0, 90.0)),
                   Some((-180.0, 90.0)));
        let (vmin, vmax) = ((-30000000.0, -64.0, -30000000.0),
                            (30000000.0, 320.0, 30000000.0));
        assert_eq!(r.peek_vec3_finite_bounded(vmin, vmax),
                   Some((1.0, -64.0, 70000.0)));
        assert_eq!(r.vec3_finite_bounded(vmin, vmax),
                   Some((1.0, -64.0, 70000.0)));
        assert!(r.at_end());
        // Finite but out of box (the 1e38 hole finite-
        // only left open): writer refuses whole, reader
        // and peek refuse atomically, plain/finite
        // readers still see the value.
        let mut w = Writer::new();
        assert!(w.try_vec3_finite_bounded(
            1e38, 64.0, 0.0, vmin, vmax).is_none());
        assert!(w.try_vec2_finite_bounded(
            0.0, 91.0, (-180.0, -90.0), (180.0, 90.0))
            .is_none());
        assert!(w.try_lef32_finite_bounded(3.0, -1.5, 2.5)
            .is_none());
        assert!(w.try_lef64_finite_bounded(-3.0, -1.5, 2.5)
            .is_none());
        assert!(w.try_bef32_finite_bounded(3.0, -1.5, 2.5)
            .is_none());
        assert!(w.try_bef64_finite_bounded(3.0, -1.5, 2.5)
            .is_none());
        assert!(w.0.is_empty());
        w.vec3(1e38, 64.0, 0.0);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_vec3_finite_bounded(vmin, vmax),
                   None);
        assert_eq!(r.vec3_finite_bounded(vmin, vmax), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.vec3_finite(), Some((1e38, 64.0, 0.0)));
        assert!(r.at_end());
        // Non-finite value or bound refuses everything:
        // max = inf must not smuggle inf back in, a NaN
        // bound is a contract refusal, empty range too.
        let mut w = Writer::new();
        assert!(w.try_lef32_finite_bounded(
            f32::INFINITY, 0.0, f32::INFINITY).is_none());
        assert!(w.try_lef32_finite_bounded(
            1.0, f32::NAN, 2.0).is_none());
        assert!(w.try_lef64_finite_bounded(
            1.0, 2.0, -2.0).is_none());
        assert!(w.try_vec3_finite_bounded(
            0.0, f32::NAN, 0.0, vmin, vmax).is_none());
        assert!(w.0.is_empty());
        w.lef32(f32::INFINITY); w.vec2(0.0, 0.0);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_lef32_finite_bounded(
                       0.0, f32::INFINITY), None);
        assert_eq!(r.lef32_finite_bounded(0.0, f32::INFINITY),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32(), Some(f32::INFINITY));
        assert_eq!(r.vec2_finite_bounded(
                       (f32::NAN, -90.0), (180.0, 90.0)), None);
        assert_eq!(r.pos, 4);
        assert_eq!(r.vec2(), Some((0.0, 0.0)));
        assert!(r.at_end());
        // Truncation refuses atomically.
        let short = [0x00u8, 0x00, 0xC0];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_lef32_finite_bounded(-2.0, 2.0),
                   None);
        assert_eq!(r.vec3_finite_bounded(vmin, vmax), None);
        assert_eq!(r.pos, 0);
    }
    #[test]
    fn wave19_validate_framed_batch_atomic_and_golden() {
        // Golden batch: three frames (incl. one empty,
        // which still consumes a packet slot), exact end.
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]); w.framed(&[]);
        w.framed(&[0x4C]);
        let buf = w.finish();
        assert_eq!(buf, vec![3, 0x09, 1, 2, 0, 1, 0x4C]);
        let mut r = Reader::new(&buf);
        assert_eq!(r.validate_framed_batch(3, 3), Some(3));
        assert_eq!(r.validate_framed_batch_canonical(3, 3),
                   Some(3));
        assert_eq!(r.pos, 0); // never moves
        // Caps are exact: one fewer packet slot or one
        // byte less of packet length refuses the batch.
        assert_eq!(r.validate_framed_batch(2, 3), None);
        assert_eq!(r.validate_framed_batch(3, 2), None);
        assert_eq!(r.validate_framed_batch(0, 3), None);
        assert_eq!(r.pos, 0);
        // Validated count agrees with the dispatch loop,
        // and dispatch then ends exactly at the buffer.
        let mut dispatched = 0usize;
        while !r.at_end() {
            assert!(r.framed_packet().is_some());
            dispatched += 1;
        }
        assert_eq!(dispatched, 3);
        // Mid-buffer start: only the remainder is judged.
        let mut r = Reader::new(&buf);
        assert_eq!(r.framed_packet(), Some(&[0x09, 1, 2][..]));
        assert_eq!(r.validate_framed_batch(2, 3), Some(2));
        assert_eq!(r.pos, 4);
        // Empty remainder is a valid zero-frame batch,
        // even with a zero packet cap.
        let r = Reader::new(&[]);
        assert_eq!(r.validate_framed_batch(0, 0), Some(0));
        assert_eq!(r.validate_framed_batch_canonical(0, 0),
                   Some(0));
        // Truncated tail: the whole batch is refused up
        // front, where frame-by-frame dispatch would
        // already have handed out the first packet.
        let mut bad = buf.clone();
        bad.push(5); bad.push(0xAA); // prefix 5, 1 byte
        let r = Reader::new(&bad);
        assert_eq!(r.validate_framed_batch(99, 99), None);
        assert_eq!(r.pos, 0);
        // Trailing garbage that is not a frame at all
        // (continuation prefix, no terminator) refuses.
        let mut bad = buf.clone();
        bad.push(0x80);
        assert_eq!(Reader::new(&bad)
                       .validate_framed_batch(99, 99), None);
        // Overlong prefix: plain validation keeps vanilla
        // tolerance, canonical refuses; both atomic.
        let overlong = [0x83u8, 0x80, 0x00, 0x09, 1, 2];
        let r = Reader::new(&overlong);
        assert_eq!(r.validate_framed_batch(1, 3), Some(1));
        assert_eq!(r.validate_framed_batch_canonical(1, 3),
                   None);
        assert_eq!(r.pos, 0);
        // Empty-frame flood hits the packet cap, and a
        // usize::MAX cap cannot overflow the count.
        let flood = [0u8; 8];
        let r = Reader::new(&flood);
        assert_eq!(r.validate_framed_batch(8, 0), Some(8));
        assert_eq!(r.validate_framed_batch(7, 0), None);
        assert_eq!(r.validate_framed_batch(usize::MAX, 0),
                   Some(8));
        // Corrupt cursor past the end is not an empty
        // batch (same exactness rule as at_end, wave15).
        let mut r = Reader::new(&buf);
        r.pos = buf.len() + 1;
        assert_eq!(r.validate_framed_batch(99, 99), None);
        assert_eq!(r.validate_framed_batch_canonical(99, 99),
                   None);
        assert_eq!(r.pos, buf.len() + 1);
    }

    #[test]
    fn wave19_bounded_fixed_width_atomic_and_golden() {
        // In-range (bounds inclusive) bytes identical
        // to the plain writers, for every width and
        // both endiannesses; peek agrees, never moves,
        // consume matches, exact end.
        let mut w = Writer::new();
        assert!(w.try_u8_bounded(7, 7, 9).is_some());
        assert!(w.try_i8_bounded(-3, -3, 3).is_some());
        assert!(w.try_le16_bounded(0x0201, 0, 0x0201)
            .is_some());
        assert!(w.try_lei16_bounded(-2, -2, 2).is_some());
        assert!(w.try_le32_bounded(70000, 0, 70000)
            .is_some());
        assert!(w.try_lei32_bounded(-1, -1, 3).is_some());
        assert!(w.try_le64_bounded(u64::MAX - 1, 0,
                                    u64::MAX - 1).is_some());
        assert!(w.try_lei64_bounded(i64::MIN + 1,
                                     i64::MIN + 1, 0)
            .is_some());
        assert!(w.try_be16_bounded(0x0102, 0, 0x0102)
            .is_some());
        assert!(w.try_bei16_bounded(2, -2, 2).is_some());
        assert!(w.try_be32_bounded(0x01020304, 0,
                                    0x01020304).is_some());
        assert!(w.try_bei32_bounded(-70000, -70000, 0)
            .is_some());
        assert!(w.try_be64_bounded(9, 9, 9).is_some());
        assert!(w.try_bei64_bounded(-9, -9, -9).is_some());
        let mut plain = Writer::new();
        plain.u8(7); plain.i8(-3); plain.le16(0x0201);
        plain.lei16(-2); plain.le32(70000);
        plain.lei32(-1); plain.le64(u64::MAX - 1);
        plain.lei64(i64::MIN + 1); plain.be16(0x0102);
        plain.bei16(2); plain.be32(0x01020304);
        plain.bei32(-70000); plain.be64(9);
        plain.bei64(-9);
        let buf = w.finish();
        assert_eq!(buf, plain.finish());
        assert_eq!(buf.len(), 1 + 1 + 2 + 2 + 4 + 4 + 8
                              + 8 + 2 + 2 + 4 + 4 + 8 + 8);
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_u8_bounded(7, 9), Some(7));
        assert_eq!(r.pos, 0);
        assert_eq!(r.u8_bounded(7, 9), Some(7));
        assert_eq!(r.peek_i8_bounded(-3, 3), Some(-3));
        assert_eq!(r.i8_bounded(-3, 3), Some(-3));
        assert_eq!(r.peek_le16_bounded(0, 0x0201),
                   Some(0x0201));
        assert_eq!(r.le16_bounded(0, 0x0201), Some(0x0201));
        assert_eq!(r.peek_lei16_bounded(-2, 2), Some(-2));
        assert_eq!(r.lei16_bounded(-2, 2), Some(-2));
        assert_eq!(r.peek_le32_bounded(0, 70000),
                   Some(70000));
        assert_eq!(r.le32_bounded(0, 70000), Some(70000));
        assert_eq!(r.peek_lei32_bounded(-1, 3), Some(-1));
        assert_eq!(r.lei32_bounded(-1, 3), Some(-1));
        assert_eq!(r.peek_le64_bounded(0, u64::MAX - 1),
                   Some(u64::MAX - 1));
        assert_eq!(r.le64_bounded(0, u64::MAX - 1),
                   Some(u64::MAX - 1));
        assert_eq!(r.peek_lei64_bounded(i64::MIN + 1, 0),
                   Some(i64::MIN + 1));
        assert_eq!(r.lei64_bounded(i64::MIN + 1, 0),
                   Some(i64::MIN + 1));
        assert_eq!(r.peek_be16_bounded(0, 0x0102),
                   Some(0x0102));
        assert_eq!(r.be16_bounded(0, 0x0102), Some(0x0102));
        assert_eq!(r.peek_bei16_bounded(-2, 2), Some(2));
        assert_eq!(r.bei16_bounded(-2, 2), Some(2));
        assert_eq!(r.peek_be32_bounded(0, 0x01020304),
                   Some(0x01020304));
        assert_eq!(r.be32_bounded(0, 0x01020304),
                   Some(0x01020304));
        assert_eq!(r.peek_bei32_bounded(-70000, 0),
                   Some(-70000));
        assert_eq!(r.bei32_bounded(-70000, 0), Some(-70000));
        assert_eq!(r.peek_be64_bounded(9, 9), Some(9));
        assert_eq!(r.be64_bounded(9, 9), Some(9));
        assert_eq!(r.peek_bei64_bounded(-9, -9), Some(-9));
        assert_eq!(r.bei64_bounded(-9, -9), Some(-9));
        assert!(r.at_end());
        // Out of range / empty range: writer emits
        // nothing at all (buffer stays empty across
        // every refusal), never a clamped alias.
        let mut w = Writer::new();
        assert!(w.try_u8_bounded(10, 7, 9).is_none());
        assert!(w.try_i8_bounded(4, -3, 3).is_none());
        assert!(w.try_le16_bounded(0x0202, 0, 0x0201)
            .is_none());
        assert!(w.try_lei32_bounded(4, -1, 3).is_none());
        assert!(w.try_le64_bounded(u64::MAX, 0,
                                    u64::MAX - 1).is_none());
        assert!(w.try_lei64_bounded(i64::MIN,
                                     i64::MIN + 1, 0)
            .is_none());
        assert!(w.try_bei32_bounded(1, -70000, 0)
            .is_none());
        assert!(w.try_be64_bounded(9, 10, 9).is_none());
        assert!(w.try_lei16_bounded(0, 2, -2).is_none());
        assert!(w.0.is_empty());
        // Reader/peek refuse atomically and the plain
        // reader still sees the value afterwards.
        w.lei32(99); w.le16(0xFFFF);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_lei32_bounded(-1, 3), None);
        assert_eq!(r.lei32_bounded(-1, 3), None);
        assert_eq!(r.lei32_bounded(3, -1), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lei32(), Some(99));
        assert_eq!(r.peek_le16_bounded(0, 255), None);
        assert_eq!(r.le16_bounded(0, 255), None);
        assert_eq!(r.pos, 4);
        assert_eq!(r.le16(), Some(0xFFFF));
        assert!(r.at_end());
        // Truncation refuses atomically at every width.
        let short = [0x01u8, 0x02, 0x03];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_le32_bounded(0, u32::MAX), None);
        assert_eq!(r.le32_bounded(0, u32::MAX), None);
        assert_eq!(r.bei64_bounded(i64::MIN, i64::MAX),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.le16_bounded(0, u16::MAX), Some(0x0201));
        assert_eq!(r.u8_bounded(0, u8::MAX), Some(3));
        assert!(r.at_end());
    }

    #[test]
    fn wave20_checked_nbt_state_encoders_refuse_aliasing() {
        // In range (tag extremes inclusive): identical
        // to the plain encoders, byte for byte.
        for v in [i8::MIN as i64, -1, 0, 1, i8::MAX as i64] {
            assert_eq!(try_state_byte(v), Some(state_byte(v)));
        }
        for v in [i32::MIN as i64, -2, 0, 3, i32::MAX as i64] {
            assert_eq!(try_state_int(v), Some(state_int(v)));
        }
        assert_eq!(try_state_str("north"),
                   Some(state_str("north")));
        let exact = "b".repeat(u16::MAX as usize);
        assert_eq!(try_state_str(&exact),
                   Some(state_str(&exact)));
        // Out of range: refused, never wrapped/truncated
        // into another valid state's encoding. The plain
        // forms keep their pinned aliasing (asserted in
        // audit_nbt_length_truncation_and_duplicate_states),
        // which is exactly what these must not reproduce:
        // 256 wraps to byte 0, 128..=255 alias negatives,
        // 2^32 wraps to int 0, over-long strings truncate.
        for v in [256, -256, 128, 255, -129, i64::MAX] {
            assert_eq!(try_state_byte(v), None, "byte {v}");
        }
        for v in [1i64 << 32, i64::MIN, i32::MAX as i64 + 1,
                  i32::MIN as i64 - 1] {
            assert_eq!(try_state_int(v), None, "int {v}");
        }
        let long = "a".repeat(u16::MAX as usize + 1);
        assert_eq!(try_state_str(&long), None);
        // So a refused value cannot reach block_hash as
        // the state it would have aliased: the checked
        // encoding of the real 0 state is the only way
        // to produce that (tag, value) pair here.
        assert_eq!(try_state_byte(0), Some((1, vec![0])));
        assert_eq!(try_state_int(0),
                   Some((3, vec![0, 0, 0, 0])));
    }

    #[test]
    fn wave21_checked_block_hash_refuses_impossible_nbt() {
        // Well-formed: identical to block_hash, incl.
        // the pinned golden, unsorted order, and states
        // built through the wave20 checked encoders.
        assert_eq!(try_block_hash("minecraft:stone", &[]),
                   Some(-2144268767));
        let states = vec![
            ("half".to_string(), try_state_byte(0).unwrap().0,
             try_state_byte(0).unwrap().1),
            ("facing".to_string(), try_state_str("north").unwrap().0,
             try_state_str("north").unwrap().1),
            ("age".to_string(), try_state_int(3).unwrap().0,
             try_state_int(3).unwrap().1),
        ];
        assert_eq!(try_block_hash("minecraft:oak_stairs", &states),
                   Some(block_hash("minecraft:oak_stairs", &states)));
        let mut sorted = states.clone();
        sorted.sort();
        assert_eq!(try_block_hash("minecraft:oak_stairs", &sorted),
                   try_block_hash("minecraft:oak_stairs", &states));
        // Exactly at the u16 limit (name, key, string
        // value) is well-formed and untouched.
        let exact = "b".repeat(u16::MAX as usize);
        assert_eq!(try_block_hash(&exact, &[]),
                   Some(block_hash(&exact, &[])));
        let exact_state = vec![(exact.clone(), 8u8,
                                state_str(&exact).1)];
        assert_eq!(try_block_hash("minecraft:x", &exact_state),
                   Some(block_hash("minecraft:x", &exact_state)));
        // Bounded form: cap is exact, checked first.
        assert_eq!(try_block_hash_bounded(
                       "minecraft:oak_stairs", &states, 3),
                   try_block_hash("minecraft:oak_stairs", &states));
        assert_eq!(try_block_hash_bounded(
                       "minecraft:oak_stairs", &states, 2), None);
        assert_eq!(try_block_hash_bounded("minecraft:stone", &[], 0),
                   Some(-2144268767));
        assert_eq!(try_block_hash_bounded(
                       "minecraft:oak_stairs", &states, 0), None);
        // Over-long name/key: refused, never truncated
        // into the alias the plain form produces.
        let long = "a".repeat(u16::MAX as usize + 1);
        assert_eq!(try_block_hash(&long, &[]), None);
        assert_eq!(block_hash(&long, &[]),
                   block_hash(&long[..u16::MAX as usize], &[]));
        let long_key = vec![(long.clone(), 1u8, vec![0])];
        assert_eq!(try_block_hash("minecraft:x", &long_key), None);
        // Duplicate state names refuse in any order,
        // same or different tag/value.
        let dup = vec![
            ("facing".to_string(), 8u8, state_str("north").1),
            ("facing".to_string(), 8u8, state_str("south").1),
        ];
        assert_eq!(try_block_hash("minecraft:x", &dup), None);
        let dup_tag = vec![
            ("facing".to_string(), 1u8, vec![0]),
            ("facing".to_string(), 3u8, vec![0, 0, 0, 0]),
        ];
        assert_eq!(try_block_hash("minecraft:x", &dup_tag), None);
        // Tag/payload disagreement: every pair
        // try_state_* could not have produced refuses,
        // where block_hash would hash it as-is.
        for (tag, val) in [
            (0u8, vec![]), (2, vec![0, 0]), (10, vec![0]),
            (1, vec![]), (1, vec![0, 0]),
            (3, vec![0, 0, 0]), (3, vec![0, 0, 0, 0, 0]),
            (8, vec![]), (8, vec![1]),
            (8, vec![5, 0, b'a']),          // prefix > body
            (8, vec![0, 0, b'a']),          // trailing byte
            (8, vec![1, 0, 0xFF]),         // invalid UTF-8
        ] {
            let bad = vec![("k".to_string(), tag, val)];
            assert_eq!(try_block_hash("minecraft:x", &bad), None,
                       "tag {tag}");
        }
        // One bad state refuses the whole hash, even
        // beside well-formed neighbours.
        let mut mixed = states.clone();
        mixed.push(("bad".to_string(), 1u8, vec![0, 0]));
        assert_eq!(try_block_hash("minecraft:x", &mixed), None);
        assert_eq!(try_block_hash_bounded("minecraft:x", &mixed, 99),
                   None);
    }

    #[test]
    fn wave22_semantic_state_ranges_refuse_impossible_values() {
        // In range/set/cap (boundaries inclusive):
        // identical to the wave20 checked encoders,
        // hence byte-identical to the plain forms.
        for v in [0, 3, 7] {
            assert_eq!(try_state_byte_bounded(v, 0, 7),
                       try_state_byte(v));
        }
        assert_eq!(try_state_byte_bounded(-1, -1, -1),
                   try_state_byte(-1));
        for v in [0, 15] {
            assert_eq!(try_state_int_bounded(v, 0, 15),
                       try_state_int(v));
        }
        assert_eq!(try_state_str_bounded("north", 5),
                   try_state_str("north"));
        assert_eq!(try_state_str_bounded("", 0),
                   try_state_str(""));
        assert_eq!(try_state_byte_one_of(3, &[0, 1, 3]),
                   try_state_byte(3));
        assert_eq!(try_state_int_one_of(3, &[3, 3]),
                   try_state_int(3));
        let facing = ["north", "south", "east", "west"];
        assert_eq!(try_state_str_one_of("west", &facing),
                   try_state_str("west"));
        // Representable but impossible for the state:
        // refused, where try_state_* alone accepts and
        // block_hash would mint an unregistered id.
        assert_eq!(try_state_byte(100), Some(state_byte(100)));
        assert_eq!(try_state_byte_bounded(100, 0, 7), None);
        assert_eq!(try_state_byte_bounded(-1, 0, 7), None);
        assert_eq!(try_state_int_bounded(16, 0, 15), None);
        assert_eq!(try_state_str_bounded("northh", 5), None);
        assert_eq!(try_state_str_bounded("x", 0), None);
        assert_eq!(try_state_byte_one_of(2, &[0, 1, 3]), None);
        assert_eq!(try_state_int_one_of(2, &[0, 1, 3]), None);
        for v in ["North", "northh", "nor", ""] {
            assert_eq!(try_state_str_one_of(v, &facing), None,
                       "{v:?}");
        }
        // Empty range/set refuses everything, even a
        // value the tag itself would take.
        assert_eq!(try_state_byte_bounded(0, 7, 0), None);
        assert_eq!(try_state_int_bounded(0, 1, -1), None);
        assert_eq!(try_state_byte_one_of(0, &[]), None);
        assert_eq!(try_state_int_one_of(0, &[]), None);
        assert_eq!(try_state_str_one_of("north", &[]), None);
        // Bounds/set/cap wider than the tag never widen
        // it: wave20 aliasing stays refused.
        assert_eq!(try_state_byte_bounded(128, -1000, 255),
                   None);
        assert_eq!(try_state_byte_bounded(256, 0, 1000), None);
        assert_eq!(try_state_byte_one_of(128, &[128]), None);
        assert_eq!(try_state_int_bounded(1i64 << 32, 0,
                                         i64::MAX), None);
        assert_eq!(try_state_int_one_of(1i64 << 32,
                                        &[1i64 << 32]), None);
        let long = "a".repeat(u16::MAX as usize + 1);
        assert_eq!(try_state_str_bounded(&long, usize::MAX),
                   None);
        assert_eq!(try_state_str_one_of(&long, &[&long]), None);
        let exact = "b".repeat(u16::MAX as usize);
        assert_eq!(try_state_str_bounded(&exact, usize::MAX),
                   try_state_str(&exact));
        // End to end: states built only through the
        // semantic forms hash identically via the
        // wave21 checked hash and the plain hash.
        let states = vec![
            ("age".to_string(),
             try_state_byte_bounded(3, 0, 7).unwrap().0,
             try_state_byte_bounded(3, 0, 7).unwrap().1),
            ("facing".to_string(),
             try_state_str_one_of("north", &facing).unwrap().0,
             try_state_str_one_of("north", &facing).unwrap().1),
            ("level".to_string(),
             try_state_int_bounded(15, 0, 15).unwrap().0,
             try_state_int_bounded(15, 0, 15).unwrap().1),
        ];
        assert_eq!(try_block_hash("minecraft:x", &states),
                   Some(block_hash("minecraft:x", &states)));
    }

    #[test]
    fn wave23_schema_block_hash_refuses_unregistered_states() {
        let facing = ["north", "south", "east", "west"];
        let schema = [
            StateSpec::ByteRange("age", 0, 7),
            StateSpec::StrOneOf("facing", &facing),
            StateSpec::IntOneOf("level", &[0, 15]),
        ];
        let mk = |age: i64, face: &str, level: i64| {
            let (t1, v1) = state_byte(age);
            let (t2, v2) = state_str(face);
            let (t3, v3) = state_int(level);
            vec![
                ("age".to_string(), t1, v1),
                ("facing".to_string(), t2, v2),
                ("level".to_string(), t3, v3),
            ]
        };
        // Conforming set (boundaries inclusive), any
        // order: identical to the plain hash.
        let good = mk(7, "west", 15);
        assert_eq!(
            try_block_hash_schema("minecraft:x", &good, &schema),
            Some(block_hash("minecraft:x", &good)));
        let mut shuffled = good.clone();
        shuffled.reverse();
        assert_eq!(
            try_block_hash_schema("minecraft:x", &shuffled, &schema),
            Some(block_hash("minecraft:x", &good)));
        // Raw payloads that bypassed the wave22
        // encoders: well-formed for wave21, refused
        // here — the composition gap wave23 closes.
        for bad in [mk(100, "north", 0), mk(-1, "north", 0),
                    mk(0, "northh", 0), mk(0, "North", 0),
                    mk(0, "north", 1)] {
            assert!(try_block_hash("minecraft:x", &bad).is_some());
            assert_eq!(
                try_block_hash_schema("minecraft:x", &bad, &schema),
                None);
        }
        // Missing / extra / unknown / duplicate /
        // wrong-tag state sets refuse.
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &good[..2], &schema), None);
        let mut extra = good.clone();
        let (t, v) = state_byte(1);
        extra.push(("unknown".to_string(), t, v));
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &extra, &schema), None);
        let mut renamed = good.clone();
        renamed[0].0 = "agge".to_string();
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &renamed, &schema), None);
        let mut dup = good.clone();
        dup[2].0 = "age".to_string();
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &dup, &schema), None);
        let mut wrong_tag = good.clone();
        let (t, v) = state_int(3);
        wrong_tag[0].1 = t;
        wrong_tag[0].2 = v;
        assert!(try_block_hash("minecraft:x", &wrong_tag).is_some());
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &wrong_tag, &schema), None);
        // Malformed payload and over-long block name
        // still refuse via wave21.
        let mut malformed = good.clone();
        malformed[1].2 = vec![9, 0, b'x'];
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &malformed, &schema), None);
        let long_name = "a".repeat(u16::MAX as usize + 1);
        assert_eq!(try_block_hash_schema(
            &long_name, &good, &schema), None);
        // Schema-side refusals: duplicate spec name,
        // empty range/set, over-long spec name.
        let dup_schema = [StateSpec::ByteRange("age", 0, 7),
                          StateSpec::ByteRange("age", 0, 3)];
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &good[..2], &dup_schema), None);
        for spec in [StateSpec::ByteRange("age", 7, 0),
                     StateSpec::ByteOneOf("age", &[])] {
            assert_eq!(try_block_hash_schema(
                "minecraft:x", &good[..1], &[spec]), None);
        }
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &good[..1],
            &[StateSpec::ByteRange(&long_name, 0, 7)]), None);
        // StrBounded cap and IntRange compose too.
        let capped = [StateSpec::StrBounded("facing", 5)];
        let (t, v) = state_str("north");
        let one = vec![("facing".to_string(), t, v)];
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &one, &capped),
            Some(block_hash("minecraft:x", &one)));
        let (t, v) = state_str("northh");
        let one = vec![("facing".to_string(), t, v)];
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &one, &capped), None);
        // Empty schema admits only the stateless hash.
        assert_eq!(try_block_hash_schema(
            "minecraft:stone", &[], &[]),
            Some(block_hash("minecraft:stone", &[])));
        assert_eq!(try_block_hash_schema(
            "minecraft:x", &good[..1], &[]), None);
    }
    #[test]
    fn wave24_wire_string_one_of_atomic_and_golden() {
        let facing = ["north", "south", "east", "west"];
        // Writer: listed value byte-identical to
        // plain `string`; unlisted refuses whole,
        // sentinel prefix untouched.
        let mut w = Writer::new();
        w.u8(0xAB);
        assert!(w.try_string_one_of("west", &facing).is_some());
        let mut plain = Writer::new();
        plain.u8(0xAB);
        plain.string("west");
        assert_eq!(w.0, plain.0);
        for bad in ["North", "northh", "nort", "", " west"] {
            let before = w.0.clone();
            assert!(w.try_string_one_of(bad, &facing).is_none());
            assert_eq!(w.0, before);
        }
        assert!(w.try_string_one_of("west", &[]).is_none());
        // Empty string and duplicates are listable.
        let mut w = Writer::new();
        assert!(w.try_string_one_of("", &["", ""]).is_some());
        assert_eq!(w.0, vec![0]);
        // Reader + peek + allocating form agree;
        // peek never moves, consume lands at end.
        let bytes = plain.finish();
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_string_ref_one_of(&facing),
                   Some("west"));
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_ref_one_of(&facing), Some("west"));
        assert!(r.at_end());
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.string_one_of(&facing),
                   Some("west".to_string()));
        assert!(r.at_end());
        // Unlisted (case / over-long / prefix) refuses
        // atomically: plain re-read still sees it —
        // the composition gap wave24 closes, since
        // bounded+strict both accept "North".
        for bad in ["North", "northh", "nort"] {
            let mut w = Writer::new();
            w.string(bad);
            let b = w.finish();
            let mut r = Reader::new(&b);
            assert_eq!(r.peek_string_ref_one_of(&facing), None);
            assert_eq!(r.string_ref_one_of(&facing), None);
            assert_eq!(r.pos, 0);
            assert_eq!(r.string_ref(), Some(bad));
        }
        let mut w = Writer::new();
        w.string("North");
        let b = w.finish();
        assert_eq!(Reader::new(&b).string_bounded(16),
                   Some("North".to_string()));
        // Empty set refuses even the empty string,
        // atomically; listed empty string reads.
        let mut r = Reader::new(&[0]);
        assert_eq!(r.string_ref_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_ref_one_of(&[""]), Some(""));
        assert!(r.at_end());
        // Invalid UTF-8 and truncation refuse
        // atomically (strictness not widened).
        for b in [&[1u8, 0xFF][..], &[5, b'n'][..]] {
            let mut r = Reader::new(b);
            assert_eq!(r.string_ref_one_of(&facing), None);
            assert_eq!(r.pos, 0);
        }
        // Overlong length prefix: plain one_of keeps
        // vanilla tolerance, canonical refuses the
        // same listed value atomically.
        let overlong = [0x84, 0x80, 0x80, 0x80, 0x00,
                        b'w', b'e', b's', b't'];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string_ref_one_of(&facing), Some("west"));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_string_ref_canonical_one_of(&facing),
                   None);
        assert_eq!(r.string_ref_canonical_one_of(&facing),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_ref_one_of(&facing), Some("west"));
        // Canonical form accepts the minimal prefix.
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_string_ref_canonical_one_of(&facing),
                   Some("west"));
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_ref_canonical_one_of(&facing),
                   Some("west"));
        assert!(r.at_end());
    }
    #[test]
    fn wave25_scalar_one_of_atomic_and_golden() {
        // Sparse enum: 0, 1, 3 listed, 2 is the hole
        // a range bound cannot refuse.
        let modes = [0i32, 1, 3];
        let mut w = Writer::new();
        w.u8(0xAB);
        assert!(w.try_varint32_one_of(3, &modes).is_some());
        let mut plain = Writer::new();
        plain.u8(0xAB);
        plain.varint32(3);
        assert_eq!(w.0, plain.0);
        for bad in [2, -1, 4] {
            let before = w.0.clone();
            assert!(w.try_varint32_one_of(bad, &modes).is_none());
            assert_eq!(w.0, before);
        }
        assert!(w.try_varint32_one_of(3, &[]).is_none());
        // The hole passes the old axes: bounded
        // 0..=3 and canonical both accept 2.
        let mut w2 = Writer::new();
        w2.varint32(2);
        let b2 = w2.finish();
        assert_eq!(Reader::new(&b2).varint32_bounded(0, 3),
                   Some(2));
        assert_eq!(Reader::new(&b2).varint32_canonical(),
                   Some(2));
        // Reader + peek agree; hole refuses
        // atomically and plain re-read still sees it.
        let bytes = plain.finish();
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_varint32_one_of(&modes), Some(3));
        assert_eq!(r.pos, 0);
        assert_eq!(r.varint32_one_of(&modes), Some(3));
        assert!(r.at_end());
        let mut r = Reader::new(&b2);
        assert_eq!(r.peek_varint32_one_of(&modes), None);
        assert_eq!(r.varint32_one_of(&modes), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.varint32(), Some(2));
        assert_eq!(Reader::new(&bytes[1..])
                       .varint32_one_of(&[]), None);
        // Sizing agrees with the writer, incl. hole
        // and empty set.
        assert_eq!(varint32_one_of_len(3, &modes),
                   Some(varint32_len(3)));
        assert_eq!(varint32_one_of_len(2, &modes), None);
        assert_eq!(varint32_one_of_len(3, &[]), None);
        // Unsigned + wide mirrors; a listed wide
        // value past the 32-bit width still refuses
        // (set narrows, never widens), atomically.
        let mut w = Writer::new();
        assert!(w.try_varuint32_one_of(300, &[0, 300])
                    .is_some());
        assert!(w.try_varuint32_one_of(301, &[0, 300])
                    .is_none());
        let before = w.0.clone();
        assert!(w.try_varint32_wide_one_of(
            i32::MAX as i64 + 1, &[i32::MAX as i64 + 1])
            .is_none());
        assert!(w.try_varuint32_wide_one_of(
            u32::MAX as u64 + 1, &[u32::MAX as u64 + 1])
            .is_none());
        assert_eq!(w.0, before);
        assert_eq!(varint32_wide_one_of_len(
            i32::MAX as i64 + 1, &[i32::MAX as i64 + 1]),
            None);
        assert_eq!(varuint32_wide_one_of_len(
            300, &[0, 300]), Some(varuint32_len(300)));
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varuint32_one_of(&[0, 300]),
                   Some(300));
        assert_eq!(r.varuint32_wide_one_of(&[0, 300]),
                   Some(300));
        assert!(r.at_end());
        let mut w = Writer::new();
        assert!(w.try_varint32_wide_one_of(-300, &[0, -300])
                    .is_some());
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint32_wide_one_of(&[0, -300]),
                   Some(-300));
        assert_eq!(r.varint32_wide_one_of(&[0, -300]),
                   Some(-300));
        assert!(r.at_end());
        // Genuine-64 pair keeps class-A width: a
        // listed >i32 value round-trips, the hole
        // beside it refuses atomically.
        let big = i32::MAX as i64 + 5;
        let mut w = Writer::new();
        assert!(w.try_varint64_one_of(big, &[0, big]).is_some());
        assert!(w.try_varint64_one_of(big - 1, &[0, big])
                    .is_none());
        assert!(w.try_varuint64_one_of(u64::MAX, &[u64::MAX])
                    .is_some());
        assert_eq!(varint64_one_of_len(big, &[big]),
                   Some(varint64_len(big)));
        assert_eq!(varuint64_one_of_len(1, &[u64::MAX]), None);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint64_one_of(&[0, big]),
                   Some(big));
        assert_eq!(r.varint64_one_of(&[0, big]), Some(big));
        assert_eq!(r.peek_varuint64_one_of(&[u64::MAX]),
                   Some(u64::MAX));
        assert_eq!(r.varuint64_one_of(&[u64::MAX]),
                   Some(u64::MAX));
        assert!(r.at_end());
        // Overlong encoding: plain one_of keeps
        // vanilla tolerance, canonical one_of
        // refuses the same listed value atomically.
        // varuint32 300 minimal is [0xAC, 0x02];
        // overlong 5-byte form below.
        let overlong = [0xAC, 0x82, 0x80, 0x80, 0x00];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.varuint32_one_of(&[300]), Some(300));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_varuint32_canonical_one_of(&[300]),
                   None);
        assert_eq!(r.varuint32_canonical_one_of(&[300]),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.varuint32_one_of(&[300]), Some(300));
        // Canonical forms accept minimal encodings
        // across the family (peek + consume).
        let mut w = Writer::new();
        w.varint32(-3);
        w.varuint64(7);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint32_canonical_one_of(&[-3]),
                   Some(-3));
        assert_eq!(r.peek_varint32_wide_canonical_one_of(
                       &[-3]), Some(-3));
        assert_eq!(r.varint32_canonical_one_of(&[-3]),
                   Some(-3));
        assert_eq!(r.peek_varuint32_wide_canonical_one_of(
                       &[7]), Some(7));
        assert_eq!(r.peek_varuint64_canonical_one_of(&[7]),
                   Some(7));
        assert_eq!(r.varuint64_canonical_one_of(&[7]),
                   Some(7));
        assert!(r.at_end());
        let mut w = Writer::new();
        w.varint64(7);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_varint64_canonical_one_of(&[7]),
                   Some(7));
        assert_eq!(r.varint64_canonical_one_of(&[7]),
                   Some(7));
        assert!(r.at_end());
        // Truncation refuses atomically.
        let mut r = Reader::new(&[0xAC]);
        assert_eq!(r.varuint32_one_of(&[300]), None);
        assert_eq!(r.pos, 0);
    }
    #[test]
    fn wave26_fixed_width_one_of_atomic_and_golden() {
        // Sparse enum: 0, 1, 3 listed, 2 is the hole
        // a range bound cannot refuse.
        let modes = [0u8, 1, 3];
        let mut w = Writer::new();
        w.u8(0xAB);
        assert!(w.try_u8_one_of(3, &modes).is_some());
        let mut plain = Writer::new();
        plain.u8(0xAB);
        plain.u8(3);
        assert_eq!(w.0, plain.0);
        for bad in [2u8, 4, 255] {
            let before = w.0.clone();
            assert!(w.try_u8_one_of(bad, &modes).is_none());
            assert_eq!(w.0, before);
        }
        assert!(w.try_u8_one_of(3, &[]).is_none());
        // The hole passes the old axis: bounded
        // 0..=3 accepts 2, one_of refuses it.
        let mut w2 = Writer::new();
        w2.u8(2);
        let b2 = w2.finish();
        assert_eq!(Reader::new(&b2).u8_bounded(0, 3),
                   Some(2));
        // Reader + peek agree; hole refuses
        // atomically and plain re-read still sees it.
        let bytes = plain.finish();
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_u8_one_of(&modes), Some(3));
        assert_eq!(r.pos, 0);
        assert_eq!(r.u8_one_of(&modes), Some(3));
        assert!(r.at_end());
        let mut r = Reader::new(&b2);
        assert_eq!(r.peek_u8_one_of(&modes), None);
        assert_eq!(r.u8_one_of(&modes), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.u8(), Some(2));
        assert_eq!(Reader::new(&bytes[1..])
                       .u8_one_of(&[]), None);
        // Every width/endian/signedness: listed
        // value byte-identical to the plain writer
        // and round-trips via peek+consume; the
        // neighbour hole refuses atomically on both
        // sides. Duplicates in the set are harmless.
        macro_rules! check {
            ($try_w:ident, $plain_w:ident, $peek:ident,
             $read:ident, $v:expr, $hole:expr) => {{
                let allowed = [$v, $v];
                let mut w = Writer::new();
                assert!(w.$try_w($v, &allowed).is_some());
                let mut plain = Writer::new();
                plain.$plain_w($v);
                assert_eq!(w.0, plain.0);
                let before = w.0.clone();
                assert!(w.$try_w($hole, &allowed).is_none());
                assert_eq!(w.0, before);
                assert!(w.$try_w($v, &[]).is_none());
                let b = w.finish();
                let mut r = Reader::new(&b);
                assert_eq!(r.$peek(&allowed), Some($v));
                assert_eq!(r.pos, 0);
                assert_eq!(r.$read(&allowed), Some($v));
                assert!(r.at_end());
                let mut hw = Writer::new();
                hw.$plain_w($hole);
                let hb = hw.finish();
                let mut r = Reader::new(&hb);
                assert_eq!(r.$peek(&allowed), None);
                assert_eq!(r.$read(&allowed), None);
                assert_eq!(r.pos, 0);
                assert_eq!(r.$read(&[$hole]), Some($hole));
                assert!(r.at_end());
            }};
        }
        check!(try_i8_one_of, i8, peek_i8_one_of,
               i8_one_of, -3i8, -2i8);
        check!(try_le16_one_of, le16, peek_le16_one_of,
               le16_one_of, 0x0201u16, 0x0202u16);
        check!(try_lei16_one_of, lei16,
               peek_lei16_one_of, lei16_one_of,
               -300i16, -299i16);
        check!(try_le32_one_of, le32, peek_le32_one_of,
               le32_one_of, 0x0403_0201u32, 0x0403_0202u32);
        check!(try_lei32_one_of, lei32,
               peek_lei32_one_of, lei32_one_of,
               -70000i32, -69999i32);
        check!(try_le64_one_of, le64, peek_le64_one_of,
               le64_one_of, u64::MAX, u64::MAX - 1);
        check!(try_lei64_one_of, lei64,
               peek_lei64_one_of, lei64_one_of,
               i64::MIN, i64::MIN + 1);
        check!(try_be16_one_of, be16, peek_be16_one_of,
               be16_one_of, 0x0201u16, 0x0102u16);
        check!(try_bei16_one_of, bei16,
               peek_bei16_one_of, bei16_one_of,
               -300i16, -299i16);
        check!(try_be32_one_of, be32, peek_be32_one_of,
               be32_one_of, 0x0403_0201u32, 0x0102_0304u32);
        check!(try_bei32_one_of, bei32,
               peek_bei32_one_of, bei32_one_of,
               -70000i32, -69999i32);
        check!(try_be64_one_of, be64, peek_be64_one_of,
               be64_one_of, u64::MAX, u64::MAX - 1);
        check!(try_bei64_one_of, bei64,
               peek_bei64_one_of, bei64_one_of,
               i64::MIN, i64::MIN + 1);
        // Endian is not cosmetic: the le16 bytes of
        // a listed value are a different be16 value
        // and refuse under the same set.
        let mut w = Writer::new();
        w.le16(0x0201);
        let b = w.finish();
        assert_eq!(b, vec![0x01, 0x02]);
        let mut r = Reader::new(&b);
        assert_eq!(r.be16_one_of(&[0x0201]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.le16_one_of(&[0x0201]),
                   Some(0x0201));
        // Truncation refuses atomically at width.
        let short = [0x01u8, 0x02, 0x03];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_le32_one_of(&[0x0003_0201]),
                   None);
        assert_eq!(r.le32_one_of(&[0x0003_0201]), None);
        assert_eq!(r.bei64_one_of(&[i64::MIN]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.le16_one_of(&[0x0201]),
                   Some(0x0201));
        assert_eq!(r.u8_one_of(&[3]), Some(3));
        assert!(r.at_end());
    }
    #[test]
    fn wave27_block_pos_one_of_atomic_and_golden() {
        // Sparse anchor set: the hole triple
        // (0, 64, 1) sits inside the bounding box a
        // range bound cannot refuse, and the mixed
        // triple (0, -64, 300) recombines components
        // each listed in some other triple.
        let anchors = [(0, 64, 0), (0, 64, 3),
                       (-1, -64, 300)];
        let mut w = Writer::new();
        w.u8(0xAB);
        assert!(w.try_block_pos_one_of(-1, -64, 300,
                                      &anchors)
                    .is_some());
        let mut plain = Writer::new();
        plain.u8(0xAB);
        plain.block_pos(-1, -64, 300);
        assert_eq!(w.0, plain.0);
        for bad in [(0, 64, 1), (0, -64, 300),
                    (0, 65, 0), (1, 64, 0)] {
            let before = w.0.clone();
            assert!(w.try_block_pos_one_of(
                bad.0, bad.1, bad.2, &anchors).is_none());
            assert_eq!(w.0, before);
        }
        assert!(w.try_block_pos_one_of(0, 64, 0, &[])
                    .is_none());
        // Duplicates in the set are harmless.
        let dup = [(0, 64, 0), (0, 64, 0)];
        assert!(Writer::new()
            .try_block_pos_one_of(0, 64, 0, &dup)
            .is_some());
        // The hole passes the old axis: bounded
        // accepts it, one_of refuses it.
        let mut w2 = Writer::new();
        w2.block_pos(0, 64, 1);
        let b2 = w2.finish();
        assert_eq!(Reader::new(&b2).block_pos_bounded(
                       (-1, -64, 0), (0, 64, 300)),
                   Some((0, 64, 1)));
        // Reader + peek agree; hole refuses
        // atomically and plain re-read still sees it.
        let bytes = plain.finish();
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_block_pos_one_of(&anchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_one_of(&anchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        let mut r = Reader::new(&b2);
        assert_eq!(r.peek_block_pos_one_of(&anchors),
                   None);
        assert_eq!(r.block_pos_one_of(&anchors), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos(), Some((0, 64, 1)));
        assert_eq!(Reader::new(&bytes[1..])
                       .block_pos_one_of(&[]), None);
        // Sizing agrees with the writer, incl. hole,
        // mixed triple, and empty set.
        assert_eq!(block_pos_one_of_len(-1, -64, 300,
                                        &anchors),
                   Some(block_pos_len(-1, -64, 300)));
        assert_eq!(block_pos_one_of_len(-1, -64, 300,
                                        &anchors),
                   Some(bytes.len() - 1));
        assert_eq!(block_pos_one_of_len(0, 64, 1,
                                        &anchors), None);
        assert_eq!(block_pos_one_of_len(0, -64, 300,
                                        &anchors), None);
        assert_eq!(block_pos_one_of_len(0, 64, 0, &[]),
                   None);
        // Signed form: same membership, different y
        // bytes for negative y, and the unsigned-y
        // bytes are a different signed triple that
        // refuses under the same set atomically.
        let mut sw = Writer::new();
        assert!(sw.try_signed_block_pos_one_of(
            -1, -64, 300, &anchors).is_some());
        let mut splain = Writer::new();
        splain.signed_block_pos(-1, -64, 300);
        assert_eq!(sw.0, splain.0);
        assert_ne!(sw.0, bytes[1..]);
        let sb = sw.finish();
        let mut r = Reader::new(&sb);
        assert_eq!(r.peek_signed_block_pos_one_of(
                       &anchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.signed_block_pos_one_of(&anchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        assert_eq!(signed_block_pos_one_of_len(
                       -1, -64, 300, &anchors),
                   Some(sb.len()));
        assert_eq!(signed_block_pos_one_of_len(
                       0, 64, 1, &anchors), None);
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.signed_block_pos_one_of(&anchors),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_one_of(&anchors),
                   Some((-1, -64, 300)));
        // Wide mirrors; a listed triple past the i32
        // width still refuses (set narrows, never
        // widens), atomically, sizing included.
        let wanchors = [(0i64, 64, 0), (-1, -64, 300)];
        let mut w = Writer::new();
        assert!(w.try_block_pos_wide_one_of(
            -1, -64, 300, &wanchors).is_some());
        assert_eq!(w.0, bytes[1..]);
        let before = w.0.clone();
        let big = i32::MAX as i64 + 1;
        assert!(w.try_block_pos_wide_one_of(
            big, 64, 0, &[(big, 64, 0)]).is_none());
        assert!(w.try_signed_block_pos_wide_one_of(
            0, 64, big, &[(0, 64, big)]).is_none());
        assert!(w.try_block_pos_wide_one_of(
            0, 64, 1, &wanchors).is_none());
        assert_eq!(w.0, before);
        assert_eq!(block_pos_wide_one_of_len(
                       big, 64, 0, &[(big, 64, 0)]), None);
        assert_eq!(signed_block_pos_wide_one_of_len(
                       0, 64, big, &[(0, 64, big)]), None);
        assert_eq!(block_pos_wide_one_of_len(
                       -1, -64, 300, &wanchors),
                   Some(bytes.len() - 1));
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_block_pos_wide_one_of(
                       &wanchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.block_pos_wide_one_of(&wanchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        let mut w = Writer::new();
        assert!(w.try_signed_block_pos_wide_one_of(
            -1, -64, 300, &wanchors).is_some());
        assert_eq!(w.0, sb);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_signed_block_pos_wide_one_of(
                       &wanchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.signed_block_pos_wide_one_of(
                       &wanchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        assert_eq!(signed_block_pos_wide_one_of_len(
                       -1, -64, 300, &wanchors),
                   Some(sb.len()));
        // Overlong component: plain one_of keeps
        // vanilla tolerance, canonical one_of
        // refuses the same listed triple atomically.
        // (0, 64, 0) minimal is [0x00, 0x40, 0x00];
        // x overlong below.
        let overlong = [0x80u8, 0x00, 0x40, 0x00];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.block_pos_one_of(&anchors),
                   Some((0, 64, 0)));
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_block_pos_canonical_one_of(
                       &anchors), None);
        assert_eq!(r.block_pos_canonical_one_of(
                       &anchors), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos_one_of(&anchors),
                   Some((0, 64, 0)));
        // Canonical forms accept minimal encodings
        // across the family (peek + consume).
        let mut r = Reader::new(&bytes[1..]);
        assert_eq!(r.peek_block_pos_canonical_one_of(
                       &anchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.peek_block_pos_wide_canonical_one_of(
                       &wanchors),
                   Some((-1, -64, 300)));
        assert_eq!(r.block_pos_canonical_one_of(
                       &anchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        let mut r = Reader::new(&sb);
        assert_eq!(r.peek_signed_block_pos_canonical_one_of(
                       &anchors),
                   Some((-1, -64, 300)));
        assert_eq!(
            r.peek_signed_block_pos_wide_canonical_one_of(
                &wanchors),
            Some((-1, -64, 300)));
        assert_eq!(r.signed_block_pos_canonical_one_of(
                       &anchors),
                   Some((-1, -64, 300)));
        assert!(r.at_end());
        // Canonical hole still refuses atomically.
        let mut r = Reader::new(&b2);
        assert_eq!(r.block_pos_canonical_one_of(
                       &anchors), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.block_pos(), Some((0, 64, 1)));
        // Truncation refuses atomically.
        let short = &bytes[1..bytes.len() - 1];
        let mut r = Reader::new(short);
        assert_eq!(r.peek_block_pos_one_of(&anchors),
                   None);
        assert_eq!(r.block_pos_one_of(&anchors), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave28_float_vec_one_of_atomic_and_golden() {
        // Sparse set with a hole: 2.0 is inside the
        // wave18 box 0..=3 yet refuses everywhere,
        // atomically; listed bytes are the plain
        // golden bytes (1.5f32 = 0x3FC00000).
        let steps = [0.0f32, 1.0, 1.0, 3.0];
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_lef32_one_of(1.5, &steps).is_none());
        assert!(w.try_lef32_one_of(2.0, &steps).is_none());
        assert!(w.try_lef32_one_of(1.0, &[]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_lef32_one_of(1.0, &steps).is_some());
        let mut plain = Writer::new();
        plain.lef32(1.0);
        assert_eq!(w.0[1..], plain.0[..]);
        let b = w.finish();
        let mut r = Reader::new(&b[1..]);
        assert_eq!(r.peek_lef32_one_of(&steps), Some(1.0));
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32_one_of(&steps), Some(1.0));
        assert!(r.at_end());
        let hole = 2.0f32.to_le_bytes();
        let mut r = Reader::new(&hole);
        assert_eq!(r.peek_lef32_one_of(&steps), None);
        assert_eq!(r.lef32_one_of(&steps), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32(), Some(2.0));
        let golden = [0x00u8, 0x00, 0xC0, 0x3F];
        let mut w = Writer::new();
        assert!(w.try_lef32_one_of(1.5, &[1.5]).is_some());
        assert_eq!(w.0, golden);
        // Bit-exact, not float equality: a 0.0
        // listing refuses -0.0 (writer and reader),
        // a -0.0 listing admits only -0.0.
        let mut w = Writer::new();
        assert!(w.try_lef32_one_of(-0.0, &[0.0]).is_none());
        assert!(w.0.is_empty());
        assert!(w.try_lef32_one_of(-0.0, &[-0.0]).is_some());
        assert_eq!(w.0, vec![0, 0, 0, 0x80]);
        let neg_zero = (-0.0f32).to_le_bytes();
        let mut r = Reader::new(&neg_zero);
        assert_eq!(r.lef32_one_of(&[0.0]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32_one_of(&[-0.0])
                       .map(|v| v.to_bits()),
                   Some((-0.0f32).to_bits()));
        // NaN payloads: plain one_of admits only the
        // listed payload bit-exactly; finite_one_of
        // refuses a listed NaN/inf outright.
        let nan_a = f32::from_bits(0x7FC0_0001);
        let nan_b = f32::from_bits(0x7FC0_0002);
        let mut w = Writer::new();
        assert!(w.try_lef32_one_of(nan_b, &[nan_a]).is_none());
        assert!(w.try_lef32_finite_one_of(nan_a, &[nan_a])
                    .is_none());
        assert!(w.try_lef32_finite_one_of(
            f32::INFINITY, &[f32::INFINITY]).is_none());
        assert!(w.0.is_empty());
        assert!(w.try_lef32_one_of(nan_a, &[nan_a]).is_some());
        assert_eq!(w.0, nan_a.to_le_bytes());
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_lef32_finite_one_of(&[nan_a]), None);
        assert_eq!(r.lef32_finite_one_of(&[nan_a]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.lef32_one_of(&[nan_a])
                       .map(|v| v.to_bits()),
                   Some(0x7FC0_0001));
        // f64 + big-endian mirrors, golden + hole.
        let mut w = Writer::new();
        assert!(w.try_lef64_one_of(2.0, &[0.0, 1.0, 3.0])
                    .is_none());
        assert!(w.try_lef64_finite_one_of(1.5, &[1.5])
                    .is_some());
        assert_eq!(w.0, 1.5f64.to_le_bytes());
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_lef64_one_of(&[1.5]), Some(1.5));
        assert_eq!(r.lef64_finite_one_of(&[1.5]), Some(1.5));
        assert!(r.at_end());
        let mut w = Writer::new();
        assert!(w.try_bef32_one_of(1.5, &[1.5]).is_some());
        assert_eq!(w.0, vec![0x3F, 0xC0, 0x00, 0x00]);
        assert!(w.try_bef64_finite_one_of(
            f64::NEG_INFINITY, &[f64::NEG_INFINITY])
            .is_none());
        assert!(w.try_bef64_one_of(-0.0, &[0.0]).is_none());
        assert!(w.try_bef64_finite_one_of(1.5, &[1.5])
                    .is_some());
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_bef32_finite_one_of(&[1.5]),
                   Some(1.5));
        assert_eq!(r.bef32_one_of(&[1.5]), Some(1.5));
        assert_eq!(r.peek_bef64_one_of(&[1.5]), Some(1.5));
        assert_eq!(r.bef64_finite_one_of(&[1.5]), Some(1.5));
        assert!(r.at_end());
        let hole = 2.0f64.to_be_bytes();
        let mut r = Reader::new(&hole);
        assert_eq!(r.bef64_one_of(&[0.0, 1.0, 3.0]), None);
        assert_eq!(r.pos, 0);
        // Vec tuples: exact tuple only -- (1, 3)
        // refuses although 1 and 3 are each listed
        // in some other tuple; finite form refuses a
        // listed NaN component whole.
        let anchors2 = [(0.0f32, 64.0), (1.0, 0.0), (0.0, 3.0)];
        let mut w = Writer::new();
        w.u8(0xBB);
        assert!(w.try_vec2_one_of(1.0, 3.0, &anchors2)
                    .is_none());
        assert!(w.try_vec2_one_of(0.0, 64.0, &[]).is_none());
        assert_eq!(w.0, vec![0xBB]);
        assert!(w.try_vec2_finite_one_of(0.0, 64.0, &anchors2)
                    .is_some());
        let mut plain = Writer::new();
        plain.vec2(0.0, 64.0);
        assert_eq!(w.0[1..], plain.0[..]);
        let b = w.finish();
        let mut r = Reader::new(&b[1..]);
        assert_eq!(r.peek_vec2_one_of(&anchors2),
                   Some((0.0, 64.0)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.vec2_finite_one_of(&anchors2),
                   Some((0.0, 64.0)));
        assert!(r.at_end());
        let mut w = Writer::new();
        assert!(w.try_vec2_one_of(1.0, 3.0, &anchors2)
                    .is_none());
        w.vec2(1.0, 3.0);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_vec2_finite_one_of(&anchors2), None);
        assert_eq!(r.vec2_one_of(&anchors2), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.vec2(), Some((1.0, 3.0)));
        let anchors3 = [(0.0f32, 64.0, 0.0), (-1.0, -64.0, 300.0)];
        let mut w = Writer::new();
        assert!(w.try_vec3_one_of(0.0, 64.0, 300.0, &anchors3)
                    .is_none());
        assert!(w.try_vec3_finite_one_of(
            nan_a, 64.0, 0.0, &[(nan_a, 64.0, 0.0)]).is_none());
        assert!(w.0.is_empty());
        assert!(w.try_vec3_one_of(-1.0, -64.0, 300.0, &anchors3)
                    .is_some());
        let mut plain = Writer::new();
        plain.vec3(-1.0, -64.0, 300.0);
        assert_eq!(w.0, plain.0);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_vec3_finite_one_of(&anchors3),
                   Some((-1.0, -64.0, 300.0)));
        assert_eq!(r.vec3_one_of(&anchors3),
                   Some((-1.0, -64.0, 300.0)));
        assert!(r.at_end());
        // Truncation refuses atomically (scalar+vec).
        let short = &b[..b.len() - 1];
        let mut r = Reader::new(short);
        assert_eq!(r.peek_vec3_one_of(&anchors3), None);
        assert_eq!(r.vec3_finite_one_of(&anchors3), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&golden[..3]);
        assert_eq!(r.peek_lef32_one_of(&[1.5]), None);
        assert_eq!(r.lef32_finite_one_of(&[1.5]), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave29_packet_header_one_of_atomic_and_golden() {
        // Sparse phase set with a hole: 0x0A is a
        // perfectly in-field id yet refuses
        // everywhere, atomically; listed bytes are
        // the plain golden bytes.
        let phase = [0x09u32, 0x91, 0x91];
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_packet_one_of(0x0A, &phase).is_none());
        assert!(w.try_packet_one_of(0x09, &[]).is_none());
        // A listed id past the 10-bit field still
        // refuses: the set never widens the wire.
        assert!(w.try_packet_one_of(0x400, &[0x400]).is_none());
        assert!(w.try_packet_header_one_of(0x09, 4, 0, &phase)
                    .is_none());
        assert!(w.try_packet_header_one_of(0x0A, 0, 0, &phase)
                    .is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_packet_one_of(0x91, &phase).is_some());
        assert_eq!(w.0, vec![0xAA, 0x91, 0x01]);
        let mut plain = Writer::new();
        plain.packet(0x91);
        assert_eq!(w.0[1..], plain.0[..]);
        // Sub-clients are range-checked, never
        // set-matched: a listed id with 3/3 passes.
        let mut w = Writer::new();
        assert!(w.try_packet_header_one_of(0x09, 1, 2, &phase)
                    .is_some());
        assert_eq!(w.0, vec![0x89, 0x48]);
        let mut plain = Writer::new();
        plain.packet_header(0x09, 1, 2);
        assert_eq!(w.0, plain.0);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header_one_of(&phase),
                   Some((0x09, 1, 2)));
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header_strict_canonical_one_of(&phase),
                   Some((0x09, 1, 2)));
        assert!(r.at_end());
        // Sizing agrees with the writers.
        assert_eq!(packet_one_of_len(0x91, &phase), Some(2));
        assert_eq!(packet_one_of_len(0x0A, &phase), None);
        assert_eq!(packet_one_of_len(0x09, &[]), None);
        assert_eq!(packet_one_of_len(0x400, &[0x400]), None);
        assert_eq!(packet_header_one_of_len(0x09, 1, 2, &phase),
                   Some(2));
        assert_eq!(packet_header_one_of_len(0x09, 4, 2, &phase),
                   None);
        assert_eq!(packet_header_one_of_len(0x0A, 1, 2, &phase),
                   None);
        // Hole id: peek and every reader form refuse
        // atomically, then the plain read still sees
        // the same header (fallback re-read).
        let mut w = Writer::new();
        w.packet_header(0x0A, 3, 3);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header_one_of(&phase), None);
        assert_eq!(r.peek_packet_header_strict_one_of(&phase),
                   None);
        assert_eq!(r.packet_header_canonical_one_of(&phase),
                   None);
        assert_eq!(r.packet_header_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.packet_header(), Some((0x0A, 3, 3)));
        // Reserved bits above 13: plain/canonical
        // one_of keep ignoring them, strict forms
        // refuse atomically.
        let mut w = Writer::new();
        w.varuint32(0x09 | (1 << 10) | (2 << 12) | (1 << 14));
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_packet_header_strict_one_of(&phase),
                   None);
        assert_eq!(r.packet_header_strict_canonical_one_of(&phase),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_packet_header_canonical_one_of(&phase),
                   Some((0x09, 1, 2)));
        assert_eq!(r.packet_header_one_of(&phase),
                   Some((0x09, 1, 2)));
        // Overlong header inside 5 bytes: plain and
        // strict one_of keep accepting it, canonical
        // forms refuse atomically.
        // (0x09 | 1<<10 | 2<<12) overlong-encoded:
        let mut w = Writer::new();
        w.varuint32(0x09 | (1 << 10) | (2 << 12));
        let minimal = w.finish();
        assert_eq!(minimal, vec![0x89, 0x48]);
        let overlong = [0x89u8, 0xC8, 0x00];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_packet_header_canonical_one_of(&phase),
                   None);
        assert_eq!(r.packet_header_strict_canonical_one_of(&phase),
                   None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_packet_header_strict_one_of(&phase),
                   Some((0x09, 1, 2)));
        assert_eq!(r.packet_header_one_of(&phase),
                   Some((0x09, 1, 2)));
        // Truncation refuses atomically.
        let short = [0x80u8];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_packet_header_one_of(&phase), None);
        assert_eq!(r.packet_header_one_of(&phase), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave30_count32_one_of_atomic_and_golden() {
        // Sparse count set with holes: 2/3 are under
        // the wave8/9 cap of 4 yet refuse everywhere,
        // atomically; listed bytes are the plain
        // golden bytes (300 = 0xAC 0x02 LEB128).
        let slots = [0usize, 1, 4, 4, 300];
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_count32_one_of(2, &slots).is_none());
        assert!(w.try_count32_one_of(3, &slots).is_none());
        assert!(w.try_count32_one_of(1, &[]).is_none());
        // A listed count past u32::MAX still refuses:
        // the set never widens the wire.
        let huge = u32::MAX as usize + 1;
        assert!(w.try_count32_one_of(huge, &[huge]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_count32_one_of(300, &slots).is_some());
        assert_eq!(w.0, vec![0xAA, 0xAC, 0x02]);
        let mut plain = Writer::new();
        plain.count32(300);
        assert_eq!(w.0[1..], plain.0[..]);
        let b = w.finish();
        let mut r = Reader::new(&b[1..]);
        assert_eq!(r.peek_count32_one_of(&slots), Some(300));
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_count32_canonical_one_of(&slots),
                   Some(300));
        assert_eq!(r.count32_canonical_one_of(&slots),
                   Some(300));
        assert!(r.at_end());
        // Sizing agrees with the writer.
        assert_eq!(count32_one_of_len(300, &slots), Some(2));
        assert_eq!(count32_one_of_len(0, &slots), Some(1));
        assert_eq!(count32_one_of_len(2, &slots), None);
        assert_eq!(count32_one_of_len(1, &[]), None);
        assert_eq!(count32_one_of_len(huge, &[huge]), None);
        // Hole count: peek and both reader forms
        // refuse atomically, then the plain/bounded
        // reads still see the same count (fallback
        // re-read; the cap alone would have passed).
        let mut w = Writer::new();
        w.count32(2);
        let b = w.finish();
        assert_eq!(b, vec![0x02]);
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_count32_one_of(&slots), None);
        assert_eq!(r.peek_count32_canonical_one_of(&slots),
                   None);
        assert_eq!(r.count32_one_of(&slots), None);
        assert_eq!(r.count32_canonical_one_of(&slots), None);
        assert_eq!(r.count32_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.count32_bounded(4), Some(2));
        // Overlong count prefix inside 5 bytes: the
        // plain one_of form keeps accepting it, the
        // canonical form refuses atomically.
        // (4 overlong-encoded as 0x84 0x00.)
        let overlong = [0x84u8, 0x00];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.peek_count32_canonical_one_of(&slots),
                   None);
        assert_eq!(r.count32_canonical_one_of(&slots), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_count32_one_of(&slots), Some(4));
        assert_eq!(r.count32_one_of(&slots), Some(4));
        assert!(r.at_end());
        // Overflow prefix (5th byte past u32 bits)
        // refuses atomically even though the low
        // bits spell a listed count.
        let overflow = [0x84u8, 0x80, 0x80, 0x80, 0x10];
        let mut r = Reader::new(&overflow);
        assert_eq!(r.peek_count32_one_of(&slots), None);
        assert_eq!(r.count32_one_of(&slots), None);
        assert_eq!(r.pos, 0);
        // Truncation refuses atomically.
        let short = [0xACu8];
        let mut r = Reader::new(&short);
        assert_eq!(r.peek_count32_one_of(&slots), None);
        assert_eq!(r.count32_canonical_one_of(&slots), None);
        assert_eq!(r.pos, 0);
    }

    #[test]
    fn wave31_uuid_one_of_atomic_and_golden() {
        // Known-identity set with a duplicate; the
        // nil UUID and every unlisted identity
        // refuse everywhere, atomically. Listed
        // bytes are the plain golden bytes: each
        // 8-byte half byte-reversed on the wire.
        let alice: [u8; 16] =
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let bob: [u8; 16] = [0xAB; 16];
        let nil = [0u8; 16];
        let known = [alice, bob, alice];
        let golden: [u8; 16] =
            [7, 6, 5, 4, 3, 2, 1, 0, 15, 14, 13, 12, 11, 10, 9, 8];
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_uuid_one_of(&nil, &known).is_none());
        assert!(w.try_uuid_one_of(&alice, &[]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_uuid_one_of(&alice, &known).is_some());
        assert_eq!(w.0[1..], golden[..]);
        let mut plain = Writer::new();
        plain.uuid(&alice);
        assert_eq!(w.0[1..], plain.0[..]);
        let b = w.finish();
        let mut r = Reader::new(&b[1..]);
        assert_eq!(r.peek_uuid_one_of(&known), Some(alice));
        assert_eq!(r.pos, 0);
        assert_eq!(r.uuid_one_of(&known), Some(alice));
        assert!(r.at_end());
        // Sizing agrees with the writer.
        assert_eq!(uuid_one_of_len(&alice, &known), Some(16));
        assert_eq!(uuid_one_of_len(&bob, &known), Some(16));
        assert_eq!(uuid_one_of_len(&nil, &known), None);
        assert_eq!(uuid_one_of_len(&alice, &[]), None);
        // The half-reversed twin: its wire bytes
        // are alice's logical bytes, so a set
        // matched on raw wire bytes would admit
        // it. Decoded membership refuses it
        // atomically, then the plain read still
        // sees it (fallback re-read).
        let twin = golden;
        let mut w = Writer::new();
        assert!(w.try_uuid_one_of(&twin, &known).is_none());
        assert!(w.0.is_empty());
        let mut w = Writer::new();
        w.uuid(&twin);
        let b = w.finish();
        assert_eq!(b, alice.to_vec());
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_uuid_one_of(&known), None);
        assert_eq!(r.uuid_one_of(&known), None);
        assert_eq!(r.uuid_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.uuid(), Some(twin));
        // Nil admits only when listed.
        let mut w = Writer::new();
        assert!(w.try_uuid_one_of(&nil, &[nil]).is_some());
        assert_eq!(w.0, vec![0u8; 16]);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.uuid_one_of(&known), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.uuid_one_of(&[nil]), Some(nil));
        // Truncation refuses atomically, listed
        // prefix or not; a cursor past the buffer
        // end refuses without moving.
        let short = &golden[..15];
        let mut r = Reader::new(short);
        assert_eq!(r.peek_uuid_one_of(&known), None);
        assert_eq!(r.uuid_one_of(&known), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&golden);
        r.pos = golden.len() + 1;
        assert_eq!(r.peek_uuid_one_of(&known), None);
        assert_eq!(r.uuid_one_of(&known), None);
        assert_eq!(r.pos, golden.len() + 1);
    }

    #[test]
    fn wave32_blob_one_of_atomic_and_golden() {
        // Known-payload set with a duplicate; every
        // unlisted body refuses everywhere,
        // atomically. Listed bytes are the plain
        // golden bytes: Varuint32 prefix + body.
        let nbt: &[u8] = &[0x0A, 0x00, 0x00];
        let magic: &[u8] = &[0xDE, 0xAD];
        let known: &[&[u8]] = &[nbt, magic, nbt];
        let golden: &[u8] = &[3, 0x0A, 0x00, 0x00];
        let mut w = Writer::new();
        w.u8(0xAA);
        // Unlisted, prefix-of-listed, listed-plus-
        // tail, and unlisted-empty all refuse.
        assert!(w.try_bytes32_one_of(&[0x0A, 0x00, 0x01], known)
            .is_none());
        assert!(w.try_bytes32_one_of(&[0x0A, 0x00], known)
            .is_none());
        assert!(w.try_framed_one_of(
            &[0x0A, 0x00, 0x00, 0x00], known).is_none());
        assert!(w.try_bytes32_one_of(&[], known).is_none());
        assert!(w.try_bytes32_one_of(nbt, &[]).is_none());
        assert!(w.try_framed_one_of(magic, &[]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_bytes32_one_of(nbt, known).is_some());
        assert_eq!(w.0[1..], golden[..]);
        let mut plain = Writer::new();
        plain.bytes32(nbt);
        assert_eq!(w.0[1..], plain.0[..]);
        let mut plain = Writer::new();
        plain.framed(nbt);
        assert_eq!(w.0[1..], plain.0[..]);
        let b = w.finish();
        let mut r = Reader::new(&b[1..]);
        assert_eq!(r.peek_bytes32_one_of(known), Some(nbt));
        assert_eq!(r.peek_framed_packet_one_of(known), Some(nbt));
        assert_eq!(r.peek_bytes32_canonical_one_of(known),
            Some(nbt));
        assert_eq!(r.peek_framed_packet_canonical_one_of(known),
            Some(nbt));
        assert_eq!(r.pos, 0);
        assert_eq!(r.bytes32_one_of(known), Some(nbt));
        assert!(r.at_end());
        // Sizing agrees with the writers.
        assert_eq!(framed32_one_of_len(nbt, known), Some(4));
        assert_eq!(framed32_one_of_len(magic, known), Some(3));
        assert_eq!(framed32_one_of_len(&[], known), None);
        assert_eq!(framed32_one_of_len(&[0x0A, 0x00], known),
            None);
        assert_eq!(framed32_one_of_len(nbt, &[]), None);
        // Unlisted body refuses atomically, then the
        // plain read still sees it (fallback).
        let mut w = Writer::new();
        w.bytes32(&[0x0A, 0x00, 0x01]);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.peek_bytes32_one_of(known), None);
        assert_eq!(r.bytes32_one_of(known), None);
        assert_eq!(r.framed_packet_one_of(known), None);
        assert_eq!(r.bytes32_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.bytes32(), Some(&[0x0A, 0x00, 0x01][..]));
        // Empty body admits only when listed; an
        // empty set refuses even it.
        let mut w = Writer::new();
        assert!(w.try_framed_one_of(&[], &[&[]]).is_some());
        assert_eq!(w.0, vec![0]);
        assert_eq!(framed32_one_of_len(&[], &[&[]]), Some(1));
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.bytes32_one_of(known), None);
        assert_eq!(r.bytes32_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.framed_packet_one_of(&[&[]]),
            Some(&[][..]));
        assert!(r.at_end());
        // Overlong prefix of a listed body: plain
        // tolerance admits, canonical refuses
        // atomically, plain then still admits.
        let overlong: &[u8] =
            &[0x83, 0x80, 0x80, 0x80, 0x00, 0x0A, 0x00, 0x00];
        let mut r = Reader::new(overlong);
        assert_eq!(r.peek_bytes32_canonical_one_of(known), None);
        assert_eq!(r.bytes32_canonical_one_of(known), None);
        assert_eq!(r.framed_packet_canonical_one_of(known),
            None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.peek_bytes32_one_of(known), Some(nbt));
        assert_eq!(r.bytes32_one_of(known), Some(nbt));
        assert!(r.at_end());
        // Over-cap hostile prefix refuses atomically
        // even with the body present; truncation
        // and a cursor past the end likewise.
        let mut hostile = vec![100u8];
        hostile.extend_from_slice(&[0xAA; 100]);
        let mut r = Reader::new(&hostile);
        assert_eq!(r.peek_framed_packet_one_of(known), None);
        assert_eq!(r.framed_packet_one_of(known), None);
        assert_eq!(r.pos, 0);
        let short: &[u8] = &[3, 0x0A, 0x00];
        let mut r = Reader::new(short);
        assert_eq!(r.peek_bytes32_one_of(known), None);
        assert_eq!(r.bytes32_one_of(known), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(golden);
        r.pos = golden.len() + 1;
        assert_eq!(r.peek_bytes32_one_of(known), None);
        assert_eq!(r.bytes32_one_of(known), None);
        assert_eq!(r.pos, golden.len() + 1);
    }

    #[test]
    fn wave33_bool_one_of_atomic_and_golden() {
        // Must-be-true set with a duplicate; the
        // opposite value refuses everywhere,
        // atomically. Listed bytes are the plain
        // golden byte.
        let only_true: &[bool] = &[true, true];
        let only_false: &[bool] = &[false];
        let mut w = Writer::new();
        w.u8(0xAA);
        assert!(w.try_bool_one_of(false, only_true).is_none());
        assert!(w.try_bool_one_of(true, only_false).is_none());
        assert!(w.try_bool_one_of(true, &[]).is_none());
        assert!(w.try_bool_one_of(false, &[]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_bool_one_of(true, only_true).is_some());
        assert_eq!(w.0, vec![0xAA, 1]);
        let mut plain = Writer::new();
        plain.bool(true);
        assert_eq!(w.0[1..], plain.0[..]);
        assert!(w.try_bool_one_of(false, &[false, true])
            .is_some());
        assert_eq!(w.0, vec![0xAA, 1, 0]);
        // Sizing agrees with the writer.
        assert_eq!(bool_one_of_len(true, only_true), Some(1));
        assert_eq!(bool_one_of_len(false, only_true), None);
        assert_eq!(bool_one_of_len(false, only_false), Some(1));
        assert_eq!(bool_one_of_len(true, &[]), None);
        // Listed true: tolerant form admits any
        // nonzero byte, strict form only wire 1.
        for wire in [1u8, 2, 0xFF] {
            let buf = [wire];
            let mut r = Reader::new(&buf);
            assert_eq!(r.peek_bool_one_of(only_true),
                Some(true));
            assert_eq!(r.pos, 0);
            assert_eq!(r.bool_one_of(only_true), Some(true));
            assert!(r.at_end());
            let mut r = Reader::new(&buf);
            let strict = if wire == 1 {
                Some(true)
            } else {
                None
            };
            assert_eq!(r.peek_bool_strict_one_of(only_true),
                strict);
            assert_eq!(r.bool_strict_one_of(only_true),
                strict);
            assert_eq!(r.pos, usize::from(wire == 1));
            if wire != 1 {
                // Fallback plain read still sees it.
                assert_eq!(r.bool(), Some(true));
            }
        }
        // Listed false admits only wire 0, in both
        // forms; wire 1/2 refuse atomically.
        let mut r = Reader::new(&[0]);
        assert_eq!(r.peek_bool_one_of(only_false),
            Some(false));
        assert_eq!(r.peek_bool_strict_one_of(only_false),
            Some(false));
        assert_eq!(r.bool_one_of(only_false), Some(false));
        assert!(r.at_end());
        for wire in [1u8, 2] {
            let buf = [wire];
            let mut r = Reader::new(&buf);
            assert_eq!(r.peek_bool_one_of(only_false), None);
            assert_eq!(r.bool_one_of(only_false), None);
            assert_eq!(r.bool_strict_one_of(only_false),
                None);
            assert_eq!(r.pos, 0);
            assert_eq!(r.bool(), Some(true));
        }
        // Wire 0 against must-be-true, empty set,
        // truncation, and a cursor past the end
        // all refuse atomically.
        let mut r = Reader::new(&[0]);
        assert_eq!(r.bool_one_of(only_true), None);
        assert_eq!(r.bool_strict_one_of(only_true), None);
        assert_eq!(r.bool_one_of(&[]), None);
        assert_eq!(r.bool_strict_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.bool(), Some(false));
        let mut r = Reader::new(&[]);
        assert_eq!(r.peek_bool_one_of(only_true), None);
        assert_eq!(r.bool_one_of(only_true), None);
        assert_eq!(r.bool_strict_one_of(only_true), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&[1]);
        r.pos = 2;
        assert_eq!(r.peek_bool_one_of(only_true), None);
        assert_eq!(r.bool_one_of(only_true), None);
        assert_eq!(r.bool_strict_one_of(only_true), None);
        assert_eq!(r.pos, 2);
    }

    #[test]
    fn wave34_bytes_one_of_atomic_and_golden() {
        // Known 3-byte magics (one duplicated)
        // plus other-width entries that must
        // never match a 3-byte field.
        let magic: &[u8] = &[0x0A, 0x00, 0x00];
        let alt: &[u8] = &[0xFF, 0xFF, 0xFF];
        let known: &[&[u8]] =
            &[magic, magic, alt, &[0x0A, 0x00], &[]];
        let mut w = Writer::new();
        w.u8(0xAA);
        // Prefix, extension, same-width
        // unlisted, and empty set all refuse
        // atomically.
        assert!(w.try_bytes_one_of(&[0x0A, 0x00, 0x01],
            &[magic, alt]).is_none());
        assert!(w.try_bytes_one_of(&[0x0A, 0x00],
            &[magic, alt]).is_none());
        assert!(w.try_bytes_one_of(
            &[0x0A, 0x00, 0x00, 0x00],
            &[magic, alt]).is_none());
        assert!(w.try_bytes_one_of(magic, &[]).is_none());
        assert_eq!(w.0, vec![0xAA]);
        assert!(w.try_bytes_one_of(magic, known).is_some());
        // Golden: raw bytes only, no length
        // prefix (wave32's wire would add one).
        let mut plain = Writer::new();
        plain.bytes(magic);
        assert_eq!(w.0[1..], plain.0[..]);
        assert_eq!(w.0, vec![0xAA, 0x0A, 0x00, 0x00]);
        // Sizing agrees with the writer.
        assert_eq!(bytes_one_of_len(magic, known), Some(3));
        assert_eq!(bytes_one_of_len(&[0x0A, 0x00, 0x01],
            known), None);
        assert_eq!(bytes_one_of_len(&[], known), Some(0));
        assert_eq!(bytes_one_of_len(magic, &[]), None);
        // Peek classifies without consuming;
        // the byte after the field survives.
        let buf = [0x0A, 0x00, 0x00, 0x7F];
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bytes_one_of(3, known),
            Some(magic));
        assert_eq!(r.pos, 0);
        assert_eq!(r.bytes_one_of(3, known), Some(magic));
        assert_eq!(r.u8(), Some(0x7F));
        assert!(r.at_end());
        // Width is exact: a listed 2-byte entry
        // admits at width 2, but the 3-byte
        // magic refuses at widths 2 and 4 even
        // though its bytes are present.
        let mut r = Reader::new(&buf);
        assert_eq!(r.bytes_one_of(2, known),
            Some(&[0x0A, 0x00][..]));
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bytes_one_of(2, &[magic]), None);
        assert_eq!(r.bytes_one_of(2, &[magic]), None);
        assert_eq!(r.bytes_one_of(4, &[magic]), None);
        assert_eq!(r.pos, 0);
        // Same-width unlisted and empty set
        // refuse atomically; plain fallback
        // still reads the field.
        let buf = [0x0A, 0x00, 0x01];
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(3, &[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.bytes(3), Some(&buf[..]));
        // Width 0 admits only a listed empty
        // entry, consuming nothing.
        let mut r = Reader::new(&buf);
        assert_eq!(r.peek_bytes_one_of(0, known),
            Some(&[][..]));
        assert_eq!(r.bytes_one_of(0, known), Some(&[][..]));
        assert_eq!(r.bytes_one_of(0, &[magic]), None);
        assert_eq!(r.bytes_one_of(0, &[]), None);
        assert_eq!(r.pos, 0);
        assert!(w.try_bytes_one_of(&[], known).is_some());
        assert_eq!(w.0, vec![0xAA, 0x0A, 0x00, 0x00]);
        // Truncation, a hostile width, and a
        // cursor past the end (width 0
        // included) all refuse atomically.
        let short: &[u8] = &[0x0A, 0x00];
        let mut r = Reader::new(short);
        assert_eq!(r.peek_bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(usize::MAX, known), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&buf);
        r.pos = buf.len() + 1;
        assert_eq!(r.peek_bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(3, known), None);
        assert_eq!(r.bytes_one_of(0, known), None);
        assert_eq!(r.pos, buf.len() + 1);
    }

    #[test]
    fn wave35_batch_strict_one_of_atomic_and_golden() {
        // Golden batch: id 0x09 with payload, then a
        // header-only id 0x4C frame. The set carries a
        // duplicate and a past-the-field id (0x400),
        // both harmless.
        let allowed: &[u32] = &[0x09, 0x4C, 0x4C, 0x400];
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]); w.framed(&[0x4C]);
        let buf = w.finish();
        assert_eq!(buf, vec![3, 0x09, 1, 2, 1, 0x4C]);
        let r = Reader::new(&buf);
        assert_eq!(r.validate_framed_batch_one_of(2, 3, allowed),
                   Some(2));
        assert_eq!(r.validate_framed_batch_strict(2, 3), Some(2));
        assert_eq!(r.validate_framed_batch_strict_canonical(2, 3),
                   Some(2));
        assert_eq!(r.validate_framed_batch_strict_one_of(
                       2, 3, allowed), Some(2));
        assert_eq!(r.validate_framed_batch_canonical_one_of(
                       2, 3, allowed), Some(2));
        assert_eq!(
            r.validate_framed_batch_strict_canonical_one_of(
                2, 3, allowed), Some(2));
        assert_eq!(r.pos, 0); // never moves
        // Wave19 caps still bind under every axis.
        assert_eq!(r.validate_framed_batch_one_of(1, 3, allowed),
                   None);
        assert_eq!(r.validate_framed_batch_one_of(2, 2, allowed),
                   None);
        assert_eq!(r.validate_framed_batch_strict(0, 3), None);
        // Validated batch dispatches exactly as judged:
        // every header re-reads under the same set and
        // the walk ends at the buffer end.
        let mut r = Reader::new(&buf);
        let mut ids = Vec::new();
        while !r.at_end() {
            let frame = r.framed_packet().unwrap();
            ids.push(Reader::new(frame)
                .packet_header_one_of(allowed).unwrap().0);
        }
        assert_eq!(ids, vec![0x09, 0x4C]);
        // A hole id anywhere refuses the whole batch
        // up front, where plain validation (and
        // frame-by-frame dispatch) would pass the
        // first packet before meeting it.
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]); w.framed(&[0x0A]);
        let hole = w.finish();
        let r = Reader::new(&hole);
        assert_eq!(r.validate_framed_batch(2, 3), Some(2));
        assert_eq!(r.validate_framed_batch_one_of(2, 3, allowed),
                   None);
        assert_eq!(r.validate_framed_batch_strict_one_of(
                       2, 3, allowed), None);
        assert_eq!(r.validate_framed_batch_one_of(2, 3, &[]),
                   None);
        assert_eq!(r.pos, 0);
        // Mid-buffer start: only the remainder judged.
        let mut r = Reader::new(&hole);
        assert_eq!(r.framed_packet(), Some(&[0x09, 1, 2][..]));
        assert_eq!(r.validate_framed_batch_one_of(1, 3, &[0x0A]),
                   Some(1));
        assert_eq!(r.pos, 4);
        // Empty frame: plain validation counts it,
        // every header form refuses it (no header).
        let mut w = Writer::new();
        w.framed(&[0x09, 1, 2]); w.framed(&[]);
        let with_empty = w.finish();
        let r = Reader::new(&with_empty);
        assert_eq!(r.validate_framed_batch(2, 3), Some(2));
        assert_eq!(r.validate_framed_batch_canonical(2, 3),
                   Some(2));
        assert_eq!(r.validate_framed_batch_strict(2, 3), None);
        assert_eq!(r.validate_framed_batch_one_of(2, 3, allowed),
                   None);
        // Exactly-empty remainder is Some(0) under
        // every axis, empty set and zero cap included.
        let r = Reader::new(&[]);
        assert_eq!(r.validate_framed_batch_strict(0, 0), Some(0));
        assert_eq!(r.validate_framed_batch_one_of(0, 0, &[]),
                   Some(0));
        assert_eq!(
            r.validate_framed_batch_strict_canonical_one_of(
                0, 0, &[]), Some(0));
        // Reserved bits above 13 (header value
        // (1<<14)|9): tolerant one_of and canonical
        // one_of admit, every strict form refuses.
        let reserved = [4u8, 0x89, 0x80, 0x01, 0xAA];
        let r = Reader::new(&reserved);
        assert_eq!(r.validate_framed_batch_one_of(1, 4, allowed),
                   Some(1));
        assert_eq!(r.validate_framed_batch_canonical_one_of(
                       1, 4, allowed), Some(1));
        assert_eq!(r.validate_framed_batch_strict(1, 4), None);
        assert_eq!(r.validate_framed_batch_strict_one_of(
                       1, 4, allowed), None);
        assert_eq!(
            r.validate_framed_batch_strict_canonical_one_of(
                1, 4, allowed), None);
        // Overlong header (id 9 in 2 bytes): plain and
        // strict one_of admit, canonical forms refuse.
        let overlong_hdr = [2u8, 0x89, 0x00];
        let r = Reader::new(&overlong_hdr);
        assert_eq!(r.validate_framed_batch_one_of(1, 2, allowed),
                   Some(1));
        assert_eq!(r.validate_framed_batch_strict_one_of(
                       1, 2, allowed), Some(1));
        assert_eq!(r.validate_framed_batch_canonical_one_of(
                       1, 2, allowed), None);
        assert_eq!(r.validate_framed_batch_strict_canonical(1, 2),
                   None);
        // Overlong length prefix: one_of/strict admit,
        // canonical one_of refuses (both widths judged).
        let overlong_pfx = [0x83u8, 0x80, 0x00, 0x09, 1, 2];
        let r = Reader::new(&overlong_pfx);
        assert_eq!(r.validate_framed_batch_one_of(1, 3, allowed),
                   Some(1));
        assert_eq!(r.validate_framed_batch_strict(1, 3), Some(1));
        assert_eq!(r.validate_framed_batch_canonical_one_of(
                       1, 3, allowed), None);
        // Sub-clients are never set-matched: id 9 with
        // sender 2 / target 3 (header 0x3809) admits
        // under strict and one_of alike.
        let sub = [3u8, 0x89, 0x70, 0xAA];
        let r = Reader::new(&sub);
        assert_eq!(r.validate_framed_batch_strict(1, 3), Some(1));
        assert_eq!(r.validate_framed_batch_one_of(1, 3, &[9]),
                   Some(1));
        // A listed past-the-field id never matches the
        // decoded id it would alias: header value
        // 0x400 is id 0 / sender 1, admitted by &[0],
        // refused by &[0x400].
        let alias = [3u8, 0x80, 0x08, 0xAA];
        let r = Reader::new(&alias);
        assert_eq!(r.validate_framed_batch_one_of(1, 3, &[0]),
                   Some(1));
        assert_eq!(r.validate_framed_batch_one_of(1, 3, &[0x400]),
                   None);
        // Truncated header inside a well-framed body
        // (continuation byte, no terminator): plain
        // validation passes the framing, header forms
        // refuse the batch.
        let trunc_hdr = [1u8, 0x80];
        let r = Reader::new(&trunc_hdr);
        assert_eq!(r.validate_framed_batch(1, 1), Some(1));
        assert_eq!(r.validate_framed_batch_strict(1, 1), None);
        assert_eq!(r.validate_framed_batch_one_of(1, 1, allowed),
                   None);
        // Corrupt cursor past the end is not an empty
        // batch under any axis, and never moves.
        let mut r = Reader::new(&buf);
        r.pos = buf.len() + 1;
        assert_eq!(r.validate_framed_batch_strict(99, 99), None);
        assert_eq!(r.validate_framed_batch_one_of(99, 99, allowed),
                   None);
        assert_eq!(r.pos, buf.len() + 1);
    }
    #[test]
    fn wave36_string_canonical_one_of_atomic_and_golden() {
        // Golden: listed value, minimal prefix.
        // Duplicate entries are harmless.
        let allowed: &[&str] = &["south", "north", "north"];
        let mut w = Writer::new();
        w.string("north");
        let buf = w.finish();
        assert_eq!(buf, b"\x05north".to_vec());
        let mut r = Reader::new(&buf);
        assert_eq!(r.string_canonical_one_of(allowed),
                   Some("north".to_string()));
        assert_eq!(r.pos, buf.len());
        // Overlong prefix (5 in 2 bytes): plain
        // one_of admits, canonical one_of refuses
        // atomically even though the value is
        // listed, and the refused bytes re-read
        // plainly from the same offset.
        let overlong = [0x85u8, 0x00, b'n', b'o', b'r', b't', b'h'];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string_canonical_one_of(allowed), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_one_of(allowed),
                   Some("north".to_string()));
        assert_eq!(r.pos, overlong.len());
        // Hole values refuse atomically (exact
        // match only) and re-read plainly.
        for hole in ["northh", "North", ""] {
            let mut w = Writer::new();
            w.string(hole);
            let buf = w.finish();
            let mut r = Reader::new(&buf);
            assert_eq!(r.string_canonical_one_of(allowed),
                       None);
            assert_eq!(r.pos, 0);
            assert_eq!(r.string(), Some(hole.to_string()));
        }
        // Empty set refuses even the empty string;
        // a listed empty string admits canonically.
        let mut r = Reader::new(&[0u8]);
        assert_eq!(r.string_canonical_one_of(&[]), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_canonical_one_of(&[""]),
                   Some(String::new()));
        assert_eq!(r.pos, 1);
        // Invalid UTF-8 and truncation refuse
        // atomically, prefix included.
        let bad = [1u8, 0xFF];
        let mut r = Reader::new(&bad);
        assert_eq!(r.string_canonical_one_of(allowed), None);
        assert_eq!(r.pos, 0);
        let trunc = [5u8, b'n', b'o'];
        let mut r = Reader::new(&trunc);
        assert_eq!(r.string_canonical_one_of(allowed), None);
        assert_eq!(r.pos, 0);
        // Mid-buffer: failure leaves pos at the
        // field start, success advances past it.
        let mut w = Writer::new();
        w.u8(0xAA); w.string("south"); w.u8(0xBB);
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        assert_eq!(r.u8(), Some(0xAA));
        assert_eq!(r.string_canonical_one_of(&["north"]),
                   None);
        assert_eq!(r.pos, 1);
        assert_eq!(r.string_canonical_one_of(allowed),
                   Some("south".to_string()));
        assert_eq!(r.u8(), Some(0xBB));
        assert!(r.at_end());
    }
    #[test]
    fn wave37_string_one_of_len_matches_writer() {
        // Golden: listed value sizes prefix + body,
        // exactly what try_string_one_of writes.
        // Duplicate entries are harmless.
        let allowed: &[&str] = &["south", "north", "north"];
        assert_eq!(string_one_of_len("north", allowed), Some(6));
        let mut w = Writer::new();
        assert!(w.try_string_one_of("north", allowed).is_some());
        assert_eq!(w.finish().len(), 6);
        // Hole values (exact match only) size as
        // None, matching the writer's refusal, and
        // the refused writer leaves the buffer empty.
        for hole in ["northh", "North", "nor", ""] {
            assert_eq!(string_one_of_len(hole, allowed), None);
            let mut w = Writer::new();
            assert!(w.try_string_one_of(hole, allowed).is_none());
            assert!(w.finish().is_empty());
        }
        // Empty set refuses everything; a listed
        // empty string sizes as the 1-byte prefix.
        assert_eq!(string_one_of_len("", &[]), None);
        assert_eq!(string_one_of_len("north", &[]), None);
        assert_eq!(string_one_of_len("", &["", ""]), Some(1));
        // Multi-byte body: size counts bytes, not
        // chars, agreeing with the written field.
        let uni: &[&str] = &["🧱é"];
        assert_eq!(string_one_of_len("🧱é", uni),
                   Some(1 + "🧱é".len()));
        let mut w = Writer::new();
        assert!(w.try_string_one_of("🧱é", uni).is_some());
        assert_eq!(w.finish().len(), 1 + "🧱é".len());
        // Prefix width grows with the body: a listed
        // 128-byte value needs a 2-byte prefix.
        let long = "a".repeat(128);
        assert_eq!(string_one_of_len(&long, &[&long]), Some(130));
        assert_eq!(string_one_of_len(&long, allowed), None);
        // Const context, like the other *_len sizing.
        const N: Option<usize> =
            string_one_of_len("north", &["north", "south"]);
        assert_eq!(N, Some(6));
    }
    #[test]
    fn wave38_block_hash_alloc_paths_hash_and_refuse_same() {
        // Known hash unchanged.
        assert_eq!(block_hash("minecraft:stone", &[]),
                   -2144268767);
        // Unsorted small list (stack-sort path)
        // hashes exactly as the sorted list, and
        // the checked form agrees.
        let (t1, v1) = state_str("north");
        let (t2, v2) = state_byte(1);
        let (t3, v3) = state_int(3);
        let sorted = vec![
            ("a_state".to_string(), t2, v2.clone()),
            ("facing".to_string(), t1, v1.clone()),
            ("z_state".to_string(), t3, v3.clone()),
        ];
        let unsorted = vec![
            ("z_state".to_string(), t3, v3),
            ("a_state".to_string(), t2, v2),
            ("facing".to_string(), t1, v1),
        ];
        let want = block_hash("minecraft:oak_stairs", &sorted);
        assert_eq!(block_hash("minecraft:oak_stairs",
                              &unsorted), want);
        assert_eq!(try_block_hash("minecraft:oak_stairs",
                                  &sorted), Some(want));
        assert_eq!(try_block_hash("minecraft:oak_stairs",
                                  &unsorted), Some(want));
        // Unsorted list past the stack cap (Vec
        // path) still hashes as its sorted form.
        let mut many: Vec<(String, u8, Vec<u8>)> = (0..17)
            .map(|i| {
                let (t, v) = state_int(i);
                (format!("s{i:02}"), t, v)
            })
            .collect();
        let want_many = block_hash("minecraft:x", &many);
        many.reverse();
        assert_eq!(block_hash("minecraft:x", &many),
                   want_many);
        assert_eq!(try_block_hash("minecraft:x", &many),
                   Some(want_many));
        // Duplicate state names refuse in both
        // sorted-adjacent and unsorted order.
        let (t, v) = state_byte(0);
        let dup_sorted = vec![
            ("a".to_string(), t, v.clone()),
            ("a".to_string(), t, v.clone()),
            ("b".to_string(), t, v.clone()),
        ];
        let dup_unsorted = vec![
            ("b".to_string(), t, v.clone()),
            ("a".to_string(), t, v.clone()),
            ("a".to_string(), t, v),
        ];
        assert_eq!(try_block_hash("minecraft:x", &dup_sorted),
                   None);
        assert_eq!(try_block_hash("minecraft:x",
                                  &dup_unsorted), None);
        // Schema: sorted and unsorted schemas
        // admit the same states; a hole value
        // and duplicate spec names (either
        // order) refuse.
        let facing = ["north", "south"];
        let schema_sorted = [
            StateSpec::ByteRange("a_state", 0, 1),
            StateSpec::StrOneOf("facing", &facing),
            StateSpec::IntRange("z_state", 0, 3),
        ];
        let schema_unsorted = [
            StateSpec::IntRange("z_state", 0, 3),
            StateSpec::ByteRange("a_state", 0, 1),
            StateSpec::StrOneOf("facing", &facing),
        ];
        assert_eq!(try_block_hash_schema(
                       "minecraft:oak_stairs", &unsorted,
                       &schema_sorted), Some(want));
        assert_eq!(try_block_hash_schema(
                       "minecraft:oak_stairs", &sorted,
                       &schema_unsorted), Some(want));
        let hole = [
            StateSpec::ByteRange("a_state", 0, 0),
            StateSpec::StrOneOf("facing", &facing),
            StateSpec::IntRange("z_state", 0, 3),
        ];
        assert_eq!(try_block_hash_schema(
                       "minecraft:oak_stairs", &sorted,
                       &hole), None);
        // Duplicate spec names refuse whether
        // adjacent-sorted or unsorted.
        let dup_schema_sorted = [
            StateSpec::ByteRange("a_state", 0, 1),
            StateSpec::ByteRange("a_state", 0, 1),
        ];
        assert_eq!(try_block_hash_schema(
                       "minecraft:x", &sorted[..2],
                       &dup_schema_sorted), None);
        let dup_schema_unsorted = [
            StateSpec::IntRange("z_state", 0, 3),
            StateSpec::ByteRange("a_state", 0, 1),
            StateSpec::ByteRange("a_state", 0, 1),
        ];
        assert_eq!(try_block_hash_schema(
                       "minecraft:x", &sorted,
                       &dup_schema_unsorted), None);
    }
    #[test]
    fn wave39_vec_single_transfer_golden_and_atomic() {
        // Golden: prefix/suffix untouched, components in
        // order, -0.0 sign and NaN payload bit-exact --
        // the single-transfer form must emit exactly the
        // bytes three `lef32` writes emitted.
        let mut w = Writer::new();
        w.u8(0xAA);
        w.vec3(1.5, -0.0, f32::from_bits(0x7fc0_0001));
        w.vec2(-2.5, 64.0);
        w.u8(0xBB);
        let buf = w.finish();
        assert_eq!(buf, vec![
            0xAA,
            0, 0, 0xC0, 0x3F, 0, 0, 0, 0x80,
            1, 0, 0xC0, 0x7F,
            0, 0, 0x20, 0xC0, 0, 0, 0x80, 0x42,
            0xBB,
        ]);
        // Round-trip is bit-exact and lands exactly on
        // the following field.
        let mut r = Reader::new(&buf);
        assert_eq!(r.u8(), Some(0xAA));
        let (x, y, z) = r.vec3().unwrap();
        assert_eq!(x.to_bits(), 1.5f32.to_bits());
        assert_eq!(y.to_bits(), (-0.0f32).to_bits());
        assert_eq!(z.to_bits(), 0x7fc0_0001);
        assert_eq!(r.vec2(), Some((-2.5, 64.0)));
        assert_eq!(r.u8(), Some(0xBB));
        assert!(r.at_end());
        // A truncated vector (incl. one component short)
        // refuses atomically mid-buffer: `pos` stays at
        // the field start, never past a whole component.
        for cut in [0usize, 4, 8, 11] {
            let mut r = Reader::new(&buf[..1 + cut]);
            assert_eq!(r.u8(), Some(0xAA));
            assert_eq!(r.vec3(), None);
            assert_eq!(r.pos, 1);
        }
        let short2 = [0xAAu8, 1, 2, 3, 4, 5, 6, 7];
        let mut r = Reader::new(&short2);
        assert_eq!(r.u8(), Some(0xAA));
        assert_eq!(r.vec2(), None);
        assert_eq!(r.pos, 1);
        // Corrupt cursor past the end refuses without
        // moving, as the per-component form did.
        let mut r = Reader { buf: &[0u8; 12], pos: 13 };
        assert_eq!(r.vec3(), None);
        assert_eq!(r.pos, 13);
        let mut r = Reader { buf: &[0u8; 8], pos: 9 };
        assert_eq!(r.vec2(), None);
        assert_eq!(r.pos, 9);
    }
    #[test]
    fn wave40_pos_uuid_single_transfer_golden() {
        // Golden: prefix/suffix untouched and the
        // single-transfer forms emit exactly the bytes
        // the sequential varint32/varuint32 (and two
        // half) writes emitted. Negative y in
        // `block_pos` is its full u32 bit pattern
        // (5 bytes), where `signed_block_pos` zigzags
        // it to one byte -- the two must not merge.
        let mut w = Writer::new();
        w.u8(0xAA);
        w.block_pos(1, -1, -2);
        w.signed_block_pos(1, -1, -2);
        w.u8(0xBB);
        let buf = w.finish();
        assert_eq!(buf, vec![
            0xAA,
            2, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 3,
            2, 1, 3,
            0xBB,
        ]);
        assert_eq!(block_pos_len(1, -1, -2), 7);
        assert_eq!(signed_block_pos_len(1, -1, -2), 3);
        let mut r = Reader::new(&buf);
        assert_eq!(r.u8(), Some(0xAA));
        assert_eq!(r.block_pos(), Some((1, -1, -2)));
        assert_eq!(r.signed_block_pos(), Some((1, -1, -2)));
        assert_eq!(r.u8(), Some(0xBB));
        assert!(r.at_end());
        // Extremes: i32::MIN zigzags to u32::MAX and
        // i32::MAX to u32::MAX - 1, both 5-byte
        // components; written length agrees with the
        // sizing helpers, and the wide forms (in
        // range) emit identical bytes.
        let mut w = Writer::new();
        w.block_pos(i32::MIN, 0, i32::MAX);
        w.signed_block_pos(i32::MAX, i32::MIN, -64);
        let buf = w.finish();
        assert_eq!(buf, vec![
            0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0,
            0xFE, 0xFF, 0xFF, 0xFF, 0x0F,
            0xFE, 0xFF, 0xFF, 0xFF, 0x0F,
            0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0x7F,
        ]);
        assert_eq!(buf.len(),
                   block_pos_len(i32::MIN, 0, i32::MAX)
                       + signed_block_pos_len(
                           i32::MAX, i32::MIN, -64));
        let mut wide = Writer::new();
        wide.block_pos_wide(i32::MIN as i64, 0,
                            i32::MAX as i64);
        wide.signed_block_pos_wide(i32::MAX as i64,
                                   i32::MIN as i64, -64);
        assert_eq!(wide.finish(), buf);
        let mut r = Reader::new(&buf);
        assert_eq!(r.block_pos(),
                   Some((i32::MIN, 0, i32::MAX)));
        assert_eq!(r.signed_block_pos(),
                   Some((i32::MAX, i32::MIN, -64)));
        assert!(r.at_end());
        // Zero position is three zero bytes, and a
        // refused checked wide position still writes
        // nothing (atomicity the single transfer must
        // not break).
        let mut w = Writer::new();
        w.block_pos(0, 0, 0);
        assert!(w.try_block_pos_wide(0, i64::MAX, 0).is_none());
        assert!(w.try_signed_block_pos_wide(i64::MIN, 0, 0)
                    .is_none());
        assert_eq!(w.finish(), vec![0, 0, 0]);
        // UUID golden: each 8-byte half reversed, in
        // one field between its neighbours, and the
        // reader round-trips the logical identity.
        let id: [u8; 16] =
            [0, 1, 2, 3, 4, 5, 6, 7,
             8, 9, 10, 11, 12, 13, 14, 15];
        let mut w = Writer::new();
        w.u8(0xAA);
        w.uuid(&id);
        w.u8(0xBB);
        let buf = w.finish();
        assert_eq!(buf, vec![
            0xAA,
            7, 6, 5, 4, 3, 2, 1, 0,
            15, 14, 13, 12, 11, 10, 9, 8,
            0xBB,
        ]);
        let mut r = Reader::new(&buf);
        assert_eq!(r.u8(), Some(0xAA));
        assert_eq!(r.uuid(), Some(id));
        assert_eq!(r.u8(), Some(0xBB));
        assert!(r.at_end());
    }
    #[test]
    fn block_pos_triple_fast_paths_golden() {
        // Golden: the fixed-size triple shapes
        // (1+1+1, 2+1+2, 2+2+2) and the gate
        // boundary just past them emit exactly
        // the sequential encodings. 2+1+2 is the
        // typical `block_pos` (y raw, one byte);
        // 2+2+2 is `signed_block_pos` (y zigzag).
        let mut w = Writer::new();
        w.block_pos(1000, 64, -1000);
        assert_eq!(w.finish(),
                   vec![0xD0, 0x0F, 64, 0xCF, 0x0F]);
        let mut w = Writer::new();
        w.signed_block_pos(1000, 64, -1000);
        assert_eq!(w.finish(),
                   vec![0xD0, 0x0F, 0x80, 0x01,
                        0xCF, 0x0F]);
        let mut w = Writer::new();
        w.block_pos(63, 127, 63);
        w.block_pos(64, 128, 64);
        w.block_pos(8191, 127, 8191);
        w.block_pos(8192, 64, 8192);
        assert_eq!(w.finish(), vec![
            126, 127, 126,
            0x80, 0x01, 0x80, 0x01, 0x80, 0x01,
            0xFE, 0x7F, 127, 0xFE, 0x7F,
            0x80, 0x80, 0x01, 64, 0x80, 0x80, 0x01,
        ]);
        // Every boundary coordinate combination
        // matches the sequential writes, the
        // sizing helpers, and the reader, on
        // both sides of each fast-path gate.
        for x in [0, 1, -1, 63, 64, -64, -65,
                  8191, 8192, -8192, -8193,
                  i32::MIN, i32::MAX] {
            for y in [0, 1, -1, 63, 64, 127, 128,
                      16383, 16384, -64, -65] {
                for z in [0, -1, 64, -65, 8192] {
                    let mut w = Writer::new();
                    w.block_pos(x, y, z);
                    let mut seq = Writer::new();
                    seq.varint32(x);
                    seq.varuint32(y as u32);
                    seq.varint32(z);
                    assert_eq!(w.0, seq.0, "{x} {y} {z}");
                    assert_eq!(w.0.len(),
                               block_pos_len(x, y, z));
                    let mut r = Reader::new(&w.0);
                    assert_eq!(r.block_pos(),
                               Some((x, y, z)));
                    assert!(r.at_end());
                    let mut w = Writer::new();
                    w.signed_block_pos(x, y, z);
                    let mut seq = Writer::new();
                    seq.varint32(x);
                    seq.varint32(y);
                    seq.varint32(z);
                    assert_eq!(w.0, seq.0, "{x} {y} {z}");
                    assert_eq!(w.0.len(),
                        signed_block_pos_len(x, y, z));
                    let mut r = Reader::new(&w.0);
                    assert_eq!(r.signed_block_pos(),
                               Some((x, y, z)));
                    assert!(r.at_end());
                }
            }
        }
    }
    #[test]
    fn wave41_varuint_single_byte_fast_path() {
        // Golden: the fast path must be indistinguishable from
        // the loop it bypasses -- value, consumed width, and
        // atomic refusal -- at every width boundary.
        // One-byte values through both bounded widths, between
        // neighbours so a width slip desyncs the suffix.
        for v in [0u8, 1, 0x3F, 0x7F] {
            let buf = [0xAA, v, 0xBB];
            let mut r = Reader::new(&buf);
            assert_eq!(r.u8(), Some(0xAA));
            assert_eq!(r.varuint32(), Some(v as u32));
            assert_eq!(r.pos, 2);
            assert_eq!(r.u8(), Some(0xBB));
            let mut r = Reader::new(&buf);
            assert_eq!(r.u8(), Some(0xAA));
            assert_eq!(r.varuint64(), Some(v as u64));
            assert_eq!(r.pos, 2);
        }
        // Multi-byte values still take the loop: 0x80 is the
        // smallest continuation byte, and overlong forms inside
        // the budget keep their plain tolerance.
        let mut r = Reader::new(&[0x80, 0x01, 0xBB]);
        assert_eq!(r.varuint32(), Some(128));
        assert_eq!(r.pos, 2);
        let mut r = Reader::new(&[0x85, 0x80, 0x80, 0x80, 0x00]);
        assert_eq!(r.varuint32(), Some(5));
        assert_eq!(r.pos, 5);
        // Width extremes unchanged: u32::MAX (5th byte 0x0F)
        // passes, 0x1F there overflows atomically; u64::MAX
        // (10th byte 0x01) passes, 0x02 overflows atomically.
        let mut r = Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(r.varuint32(), Some(u32::MAX));
        let mut r = Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F]);
        assert_eq!(r.varuint32(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
              0xFF, 0xFF, 0xFF, 0xFF, 0x01]);
        assert_eq!(r.varuint64(), Some(u64::MAX));
        let mut r = Reader::new(
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
              0xFF, 0xFF, 0xFF, 0xFF, 0x02]);
        assert_eq!(r.varuint64(), None);
        assert_eq!(r.pos, 0);
        // Truncation and a corrupt cursor refuse without moving,
        // exactly as the loop form did.
        let mut r = Reader::new(&[0x80]);
        assert_eq!(r.varuint32(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader { buf: &[0u8; 4], pos: 5 };
        assert_eq!(r.varuint32(), None);
        assert_eq!(r.pos, 5);
        // Sequential mixed widths stay in sync end to end.
        let mut w = Writer::new();
        for v in [0u64, 127, 128, 300, 70_000, u32::MAX as u64] {
            w.varuint32(v as u32);
        }
        let buf = w.finish();
        let mut r = Reader::new(&buf);
        for v in [0u32, 127, 128, 300, 70_000, u32::MAX] {
            assert_eq!(r.varuint32(), Some(v));
        }
        assert!(r.at_end());
    }
    #[test]
    fn wave42_block_pos_triple_scan_golden_and_atomic() {
        // Golden extremes between neighbours: the single
        // scan must consume exactly the three sequential
        // varuint32 widths the old form did (5+1+5 here),
        // or the suffix desyncs.
        let mut buf = vec![0xAA];
        let mut w = Writer::new();
        w.block_pos(i32::MIN, -64, i32::MAX);
        w.signed_block_pos(i32::MAX, i32::MIN, -1);
        buf.extend_from_slice(&w.finish());
        buf.push(0xBB);
        let mut r = Reader::new(&buf);
        assert_eq!(r.u8(), Some(0xAA));
        assert_eq!(r.block_pos(),
                   Some((i32::MIN, -64, i32::MAX)));
        assert_eq!(r.signed_block_pos(),
                   Some((i32::MAX, i32::MIN, -1)));
        assert_eq!(r.u8(), Some(0xBB));
        assert!(r.at_end());
        // Overlong components inside 5 bytes keep plain
        // tolerance in every slot (x=1, y=2, z=-1 zigzag).
        let overlong = [
            0x82, 0x80, 0x80, 0x80, 0x00,
            0x82, 0x00,
            0x81, 0x80, 0x00,
        ];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.block_pos(), Some((1, 2, -1)));
        assert!(r.at_end());
        // A 5th byte past 0x0F in any slot, a 6-byte
        // component, and truncation mid-y / mid-z all
        // refuse atomically: pos never moves, so the
        // caller can re-read plainly at the same offset.
        let overflow_x = [0xFF, 0xFF, 0xFF, 0xFF, 0x1F, 0, 0];
        let overflow_z = [0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F];
        let six_byte_y = [0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 0];
        for bad in [&overflow_x[..], &overflow_z[..],
                    &six_byte_y[..], &[0x02, 0x80][..],
                    &[0x02, 0x02, 0x80][..], &[0x02, 0x02][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.block_pos(), None);
            assert_eq!(r.pos, 0);
            let mut r = Reader::new(bad);
            assert_eq!(r.signed_block_pos(), None);
            assert_eq!(r.pos, 0);
        }
        // Corrupt cursor past the end refuses unmoved,
        // and the wide/canonical/bounded wrappers over
        // the new scan still agree with the plain read.
        let mut r = Reader { buf: &[0u8; 4], pos: 5 };
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 5);
        let mut w = Writer::new();
        w.block_pos(-300, 70, 12_345);
        let buf = w.finish();
        assert_eq!(Reader::new(&buf).block_pos_wide(),
                   Some((-300, 70, 12_345)));
        assert_eq!(Reader::new(&buf).block_pos_canonical(),
                   Some((-300, 70, 12_345)));
        assert_eq!(Reader::new(&buf).block_pos_bounded(
                       (-512, 0, 0), (0, 128, 99_999)),
                   Some((-300, 70, 12_345)));
    }
    #[test]
    fn wave43_plain_batch_walk_matches_dispatch() {
        // Oracle: the layered dispatch loop the plain
        // validator used to mirror call-for-call. The
        // wave43 offset walk must agree with it on
        // every buffer/cap pair, `pos` unmoved.
        fn oracle(
            buf: &[u8], max_packets: usize, max_len: usize,
        ) -> Option<usize> {
            let mut p = Reader::new(buf);
            let mut c = 0usize;
            while !p.at_end() {
                if c >= max_packets { return None; }
                p.framed_packet_bounded(max_len)?;
                c += 1;
            }
            Some(c)
        }
        let mut big = vec![0xAC, 0x02]; // len 300
        big.extend_from_slice(&[7u8; 300]);
        big.push(0); // trailing empty frame
        let bufs: &[&[u8]] = &[
            &[],
            &[0],
            &[0, 0, 0],
            &[2, 0xAA, 0xBB, 0, 1, 0xCC],
            &[0x82, 0x80, 0x00, 0xAA, 0xBB], // overlong len 2
            &[0x81, 0x80, 0x80, 0x80, 0x00, 0xAA],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F], // 5th byte past u32
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x7F],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], // u32::MAX, no body
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00], // 6-byte prefix
            &[3, 0xAA],        // truncated body
            &[0x80],           // truncated prefix
            &[1, 0xAA, 0x80],  // good frame, truncated tail
            &[1, 0xAA, 5, 0xBB], // good frame, over-long tail
            &big,
        ];
        for buf in bufs {
            for (mp, ml) in [(0, 0), (1, 0), (2, 2), (3, 10),
                             (99, 1), (99, 99), (2, 300),
                             (usize::MAX, usize::MAX)] {
                let r = Reader::new(buf);
                assert_eq!(r.validate_framed_batch(mp, ml),
                           oracle(buf, mp, ml),
                           "buf={buf:?} caps=({mp},{ml})");
                assert_eq!(r.pos, 0);
            }
        }
        // Golden pins: overlong prefix passes plain,
        // refuses canonical (fast path must not leak
        // into the layered axes); empty frames count.
        let overlong = [0x82, 0x80, 0x00, 0xAA, 0xBB];
        assert_eq!(Reader::new(&overlong)
                       .validate_framed_batch(1, 2), Some(1));
        assert_eq!(Reader::new(&overlong)
                       .validate_framed_batch_canonical(1, 2),
                   None);
        assert_eq!(Reader::new(&[0, 0, 0])
                       .validate_framed_batch(2, 0), None);
        assert_eq!(Reader::new(&[0, 0, 0])
                       .validate_framed_batch(3, 0), Some(3));
        // Nonzero cursor, exact end, corrupt cursor.
        let mut r = Reader { buf: &[9, 1, 0xAA, 0], pos: 1 };
        assert_eq!(r.validate_framed_batch(2, 1), Some(2));
        assert_eq!(r.pos, 1);
        r.pos = 4;
        assert_eq!(r.validate_framed_batch(0, 0), Some(0));
        r.pos = 5;
        assert_eq!(r.validate_framed_batch(9, 9), None);
        assert_eq!(r.pos, 5);
    }
    #[test]
    fn wave44_framed_single_scan_matches_layered() {
        // Oracle: the pre-wave44 layered form
        // (`varuint32` + `remaining()` + `bytes()`,
        // restore on refusal). The single tail scan
        // must agree with it on value *and* final
        // `pos`, plain and canonical, or dispatch
        // desyncs / a refusal half-consumes a frame.
        fn oracle<'a>(
            buf: &'a [u8], canonical: bool,
        ) -> (Option<&'a [u8]>, usize) {
            let mut r = Reader::new(buf);
            let start = r.pos;
            let Some(ln) = r.varuint32().map(u64::from)
            else {
                r.pos = start;
                return (None, r.pos);
            };
            if canonical
                && r.pos - start != varuint32_len(ln as u32)
            {
                r.pos = start;
                return (None, r.pos);
            }
            if ln > r.remaining() as u64 {
                r.pos = start;
                return (None, r.pos);
            }
            match r.bytes(ln as usize) {
                Some(b) => (Some(b), r.pos),
                None => { r.pos = start; (None, r.pos) }
            }
        }
        let mut big = vec![0xAC, 0x02]; // len 300
        big.extend_from_slice(&[7u8; 300]);
        big.push(0); // trailing empty frame
        let mut len128 = vec![0x80, 0x01];
        len128.extend_from_slice(&[9u8; 128]);
        let bufs: &[&[u8]] = &[
            &[],
            &[0],
            &[2, 0xAA, 0xBB, 0, 1, 0xCC],
            &[0x82, 0x80, 0x00, 0xAA, 0xBB], // overlong len 2
            &[0x81, 0x80, 0x80, 0x80, 0x00, 0xAA],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F], // 5th past u32
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x7F],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], // u32::MAX, no body
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00], // 6-byte prefix
            &[3, 0xAA],        // truncated body
            &[0x80],           // truncated prefix
            &[0x80, 0x80, 0x80, 0x80], // prefix never ends
            &big,
            &len128,
        ];
        for buf in bufs {
            for canonical in [false, true] {
                let (want, want_pos) = oracle(buf, canonical);
                let mut r = Reader::new(buf);
                let got = if canonical {
                    r.framed_packet_canonical()
                } else {
                    r.framed_packet()
                };
                assert_eq!(got, want,
                           "buf={buf:?} canonical={canonical}");
                assert_eq!(r.pos, want_pos,
                           "buf={buf:?} canonical={canonical}");
            }
            // `bytes32` shares the scan: same result.
            let mut r = Reader::new(buf);
            assert_eq!(r.bytes32(), oracle(buf, false).0);
            assert_eq!(r.pos, oracle(buf, false).1);
        }
        // Sequential dispatch: frames back to back,
        // exact end; bounded wrapper over the scan.
        let buf = [2, 0xAA, 0xBB, 0, 1, 0xCC];
        let mut r = Reader::new(&buf);
        assert_eq!(r.framed_packet(), Some(&[0xAA, 0xBB][..]));
        assert_eq!(r.framed_packet_bounded(0), Some(&[][..]));
        assert_eq!(r.framed_packet(), Some(&[0xCC][..]));
        assert!(r.at_end());
        let mut r = Reader::new(&buf);
        assert_eq!(r.framed_packet_bounded(1), None);
        assert_eq!(r.pos, 0);
        // Nonzero cursor and corrupt cursor past the
        // end (incl. the ln == 0 hole the layered
        // form restored explicitly): refused unmoved.
        let mut r = Reader { buf: &[9, 1, 0xAA], pos: 1 };
        assert_eq!(r.framed_packet(), Some(&[0xAA][..]));
        assert!(r.at_end());
        let mut r = Reader { buf: &[0], pos: 2 };
        assert_eq!(r.framed_packet(), None);
        assert_eq!(r.pos, 2);
        assert_eq!(r.framed_packet_canonical(), None);
        assert_eq!(r.pos, 2);
    }
    #[test]
    fn wave45_string_body_single_scan_matches_layered() {
        // Oracle: the pre-wave45 layered form
        // (`varuint32` + canonical width +
        // `remaining()`/cap + `bytes()`, restore on
        // refusal). Riding the wave44 framed scan
        // must agree with it on value *and* final
        // `pos` for every buffer/cap/canonical
        // triple, or the string family desyncs / a
        // refusal half-consumes a field.
        fn oracle<'a>(
            buf: &'a [u8], max: usize, canonical: bool,
        ) -> (Option<&'a [u8]>, usize) {
            let mut r = Reader::new(buf);
            let start = r.pos;
            let Some(ln) = r.varuint32().map(u64::from)
            else {
                r.pos = start;
                return (None, r.pos);
            };
            if canonical
                && r.pos - start != varuint32_len(ln as u32)
            {
                r.pos = start;
                return (None, r.pos);
            }
            if ln > r.remaining() as u64 || ln > max as u64 {
                r.pos = start;
                return (None, r.pos);
            }
            match r.bytes(ln as usize) {
                Some(b) => (Some(b), r.pos),
                None => { r.pos = start; (None, r.pos) }
            }
        }
        let mut big = vec![0xAC, 0x02]; // len 300
        big.extend_from_slice(&[b'x'; 300]);
        big.push(0); // trailing empty string
        let mut len128 = vec![0x80, 0x01];
        len128.extend_from_slice(&[b'y'; 128]);
        let bufs: &[&[u8]] = &[
            &[],
            &[0],
            &[3, b'a', b'b', b'c', 0],
            &[2, 0xFF, 0xFE], // invalid UTF-8 body
            &[0x83, 0x80, 0x00, b'a', b'b', b'c'],
            &[0x81, 0x80, 0x80, 0x80, 0x00, b'a'],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F], // 5th past u32
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x7F],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], // u32::MAX, no body
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x00], // 6-byte prefix
            &[3, b'a'],        // truncated body
            &[0x80],           // truncated prefix
            &[0x80, 0x80, 0x80, 0x80], // prefix never ends
            &big,
            &len128,
        ];
        for buf in bufs {
            for max in [0, 1, 2, 3, 128, 300, usize::MAX] {
                for canonical in [false, true] {
                    let (want, want_pos) =
                        oracle(buf, max, canonical);
                    let mut r = Reader::new(buf);
                    let got =
                        r.string_bytes_inner(max, canonical);
                    assert_eq!(got, want,
                        "buf={buf:?} max={max} canonical={canonical}");
                    assert_eq!(r.pos, want_pos,
                        "buf={buf:?} max={max} canonical={canonical}");
                }
            }
        }
        // Golden pins through the public family:
        // overlong prefix passes plain, refuses
        // canonical atomically; over-cap refuses
        // before the UTF-8 scan, `pos` restored;
        // invalid UTF-8 still refuses atomically
        // (the scan is bytes-only, strictness is
        // the caller's, unchanged).
        let overlong = [0x83, 0x80, 0x00, b'a', b'b', b'c'];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string_ref(), Some("abc"));
        assert!(r.at_end());
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string_ref_canonical(), None);
        assert_eq!(r.pos, 0);
        let mut r = Reader::new(&overlong);
        assert_eq!(r.string_bounded(2), None);
        assert_eq!(r.pos, 0);
        assert_eq!(r.string_bounded(3).as_deref(), Some("abc"));
        let mut r = Reader::new(&[2, 0xFF, 0xFE]);
        assert_eq!(r.string(), None);
        assert_eq!(r.pos, 0);
        // `bytes32_one_of` shares the scan: listed
        // body admitted, unlisted/over-cap refused
        // atomically.
        let mut r = Reader::new(&[2, 0xAA, 0xBB]);
        assert_eq!(r.bytes32_one_of(&[&[0xAA, 0xBB][..]]),
                   Some(&[0xAA, 0xBB][..]));
        let mut r = Reader::new(&[2, 0xAA, 0xBB]);
        assert_eq!(r.bytes32_one_of(&[&[0xAA][..]]), None);
        assert_eq!(r.pos, 0);
        // Nonzero cursor, sequential reads, and a
        // corrupt cursor past the end refused
        // unmoved (incl. the ln == 0 hole).
        let buf = [9, 1, b'a', 0];
        let mut r = Reader { buf: &buf, pos: 1 };
        assert_eq!(r.string_ref(), Some("a"));
        assert_eq!(r.string_ref(), Some(""));
        assert!(r.at_end());
        let mut r = Reader { buf: &[0], pos: 2 };
        assert_eq!(r.string_ref(), None);
        assert_eq!(r.pos, 2);
        assert_eq!(r.string_bounded(0), None);
        assert_eq!(r.pos, 2);
    }

    #[test]
    fn wave46_fixed_width_single_tail_scan_matches_layered() {
        // Oracle: the pre-wave46 layered form
        // (`bytes(N)` + `try_into`). The
        // const-generic tail scan must agree on
        // value *and* final `pos` for every
        // width/buffer/cursor triple, incl.
        // truncation and corrupt cursors, or a
        // fixed field desyncs / half-consumes.
        fn check<const N: usize>(buf: &[u8], pos: usize) {
            let mut want = Reader { buf, pos };
            let want_v = want.bytes(N)
                .map(|b| <[u8; N]>::try_from(b).ok())
                .flatten();
            let mut got = Reader { buf, pos };
            assert_eq!(got.fixed::<N>().copied(), want_v,
                "N={N} buf={buf:?} pos={pos}");
            assert_eq!(got.pos, want.pos,
                "N={N} buf={buf:?} pos={pos}");
        }
        let full: [u8; 18] = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
            0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10,
            0x11, 0x12,
        ];
        for len in 0..=full.len() {
            for pos in [0, 1, 2, len, len + 1, usize::MAX - 1,
                        usize::MAX] {
                let buf = &full[..len];
                check::<2>(buf, pos);
                check::<4>(buf, pos);
                check::<8>(buf, pos);
                check::<12>(buf, pos);
                check::<16>(buf, pos);
            }
        }
        // Golden pins through the public family:
        // every width/endian, sequential reads,
        // bit-exact NaN payloads, peek agreement.
        let mut r = Reader::new(&full);
        assert_eq!(r.peek_le16(), Some(0x0201));
        assert_eq!(r.le16(), Some(0x0201));
        assert_eq!(r.be16(), Some(0x0304));
        assert_eq!(r.le32(), Some(0x0807_0605));
        assert_eq!(r.be64(), Some(0x090A_0B0C_0D0E_0F10));
        assert_eq!(r.pos, 16);
        assert_eq!(r.le16(), Some(0x1211));
        assert!(r.at_end());
        let nan32 = 0x7FC0_0001u32.to_le_bytes();
        let mut r = Reader::new(&nan32);
        assert_eq!(r.lef32().map(f32::to_bits),
                   Some(0x7FC0_0001));
        let nan64 = 0x7FF8_0000_0000_0001u64.to_be_bytes();
        let mut r = Reader::new(&nan64);
        assert_eq!(r.bef64().map(f64::to_bits),
                   Some(0x7FF8_0000_0000_0001));
        // vec2/vec3/uuid ride the same scan:
        // golden values, truncation atomic.
        let mut w = Writer::new();
        w.vec3(1.0, -2.5, 3.25);
        w.uuid(&[0, 1, 2, 3, 4, 5, 6, 7,
                 8, 9, 10, 11, 12, 13, 14, 15]);
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert_eq!(r.vec3(), Some((1.0, -2.5, 3.25)));
        assert_eq!(r.uuid(),
                   Some([0, 1, 2, 3, 4, 5, 6, 7,
                         8, 9, 10, 11, 12, 13, 14, 15]));
        assert!(r.at_end());
        for cut in 0..b.len() {
            let mut r = Reader::new(&b[..cut]);
            if cut < 12 {
                assert_eq!(r.vec3(), None, "cut={cut}");
                assert_eq!(r.pos, 0, "cut={cut}");
            } else {
                assert!(r.vec3().is_some(), "cut={cut}");
                assert_eq!(r.uuid(), None, "cut={cut}");
                assert_eq!(r.pos, 12, "cut={cut}");
            }
        }
        // Corrupt cursor past the end (incl. the
        // `usize::MAX` the old `checked_add`
        // guarded): refused unmoved, every width.
        for pos in [3, usize::MAX - 1, usize::MAX] {
            let mut r = Reader { buf: &[1, 2], pos };
            assert_eq!(r.le16(), None, "pos={pos}");
            assert_eq!(r.lef64(), None, "pos={pos}");
            assert_eq!(r.vec2(), None, "pos={pos}");
            assert_eq!(r.uuid(), None, "pos={pos}");
            assert_eq!(r.pos, pos, "pos={pos}");
        }
    }
    #[test]
    fn wave47_batch_walk_single_byte_prefix_matches_loop() {
        // Oracle: the layered dispatch loop (as in
        // wave43). The wave47 single-byte branch
        // must agree with it at the 127/128 prefix
        // boundary and everywhere the generic loop
        // still runs (overlong, truncated, past
        // u32, 6-byte), `pos` unmoved.
        fn oracle(
            buf: &[u8], max_packets: usize, max_len: usize,
        ) -> Option<usize> {
            let mut p = Reader::new(buf);
            let mut c = 0usize;
            while !p.at_end() {
                if c >= max_packets { return None; }
                p.framed_packet_bounded(max_len)?;
                c += 1;
            }
            Some(c)
        }
        // Every body length around the single-/
        // multi-byte prefix boundary, alone and
        // concatenated, caps binding exactly.
        let mut batch = Vec::new();
        for ln in [0usize, 1, 2, 63, 64, 126, 127, 128,
                   129, 255, 300] {
            let mut w = Writer::new();
            w.framed(&vec![0xABu8; ln]);
            let frame = w.finish();
            batch.extend_from_slice(&frame);
            for (mp, ml) in [(0, ln), (1, ln),
                             (1, ln.saturating_sub(1)),
                             (usize::MAX, usize::MAX)] {
                let r = Reader::new(&frame);
                assert_eq!(r.validate_framed_batch(mp, ml),
                           oracle(&frame, mp, ml),
                           "ln={ln} caps=({mp},{ml})");
                assert_eq!(r.pos, 0);
            }
            assert_eq!(Reader::new(&frame)
                           .validate_framed_batch(1, ln),
                       Some(1), "ln={ln}");
        }
        assert_eq!(Reader::new(&batch)
                       .validate_framed_batch(11, 300),
                   Some(11));
        assert_eq!(Reader::new(&batch)
                       .validate_framed_batch(10, 300),
                   None);
        assert_eq!(Reader::new(&batch)
                       .validate_framed_batch(11, 299),
                   None);
        // Generic-loop territory must not change:
        // overlong small length passes plain /
        // refuses canonical, truncated single-byte
        // frame, 5th byte past u32, 6-byte prefix,
        // good small frame then a corrupt tail.
        let bufs: &[&[u8]] = &[
            &[0x81, 0x00, 0xAA], // overlong len 1
            &[0xFF, 0x00],       // len 127, no body
            &[0x80, 0x01],       // len 128, no body
            &[1, 0xAA, 0xFF, 0xFF, 0xFF, 0xFF, 0x1F],
            &[1, 0xAA, 0x80, 0x80, 0x80, 0x80, 0x80, 0],
            &[2, 0xAA, 0xBB, 0x80], // truncated tail
        ];
        for buf in bufs {
            for (mp, ml) in [(0, 0), (1, 1), (2, 127),
                             (99, 99),
                             (usize::MAX, usize::MAX)] {
                let r = Reader::new(buf);
                assert_eq!(r.validate_framed_batch(mp, ml),
                           oracle(buf, mp, ml),
                           "buf={buf:?} caps=({mp},{ml})");
                assert_eq!(r.pos, 0);
            }
        }
        assert_eq!(Reader::new(&[0x81, 0x00, 0xAA])
                       .validate_framed_batch(1, 1),
                   Some(1));
        assert_eq!(Reader::new(&[0x81, 0x00, 0xAA])
                       .validate_framed_batch_canonical(1, 1),
                   None);
        // Nonzero / corrupt cursor, exact end.
        let mut r = Reader { buf: &[9, 1, 0xAA, 0], pos: 1 };
        assert_eq!(r.validate_framed_batch(2, 1), Some(2));
        assert_eq!(r.pos, 1);
        r.pos = 5;
        assert_eq!(r.validate_framed_batch(9, 9), None);
        assert_eq!(r.pos, 5);
    }
    #[test]
    fn wave48_varuint_single_byte_before_tail_matches_oracle() {
        // Oracle: the pre-wave48 tail-first form,
        // restated independently. The wave48
        // `get(start)` fast path must agree on value
        // *and* final `pos` for every budget/width,
        // incl. the one-byte overflow check, a
        // continuation byte under a one-byte budget,
        // truncation, overlong forms, and corrupt
        // cursors -- or a count/id half-consumes.
        fn oracle(
            buf: &[u8], pos: usize,
            max_bytes: u32, last_low_max: u64,
        ) -> (Option<u64>, usize) {
            if max_bytes == 0 { return (None, pos); }
            let tail = buf.get(pos..).unwrap_or(&[]);
            let Some(&b0) = tail.first() else {
                return (None, pos);
            };
            if b0 < 0x80 {
                if max_bytes == 1
                    && b0 as u64 > last_low_max
                {
                    return (None, pos);
                }
                return (Some(b0 as u64), pos + 1);
            }
            if max_bytes == 1 { return (None, pos); }
            let mut result = (b0 & 0x7F) as u64;
            for i in 1..max_bytes {
                let Some(&b) = tail.get(i as usize)
                else { return (None, pos) };
                let low = (b & 0x7F) as u64;
                if i == max_bytes - 1
                    && low > last_low_max
                {
                    return (None, pos);
                }
                result |= low << (i * 7);
                if b & 0x80 == 0 {
                    return (Some(result),
                            pos + i as usize + 1);
                }
            }
            (None, pos)
        }
        let bufs: &[&[u8]] = &[
            &[], &[0], &[1], &[0x7F], &[0x80], &[0xFF],
            &[0x80, 0x01], &[0x81, 0x00], &[0xFF, 0x7F],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F],
            &[0x80, 0x80, 0x80, 0x80, 0x80, 0x01],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
              0xFF, 0xFF, 0xFF, 0x01],
            &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
              0xFF, 0xFF, 0xFF, 0x02],
            &[9, 0x2A, 0x80, 0x01],
        ];
        for buf in bufs {
            for pos in [0, 1, buf.len(), buf.len() + 1,
                        usize::MAX - 1, usize::MAX] {
                for (mb, lm) in [(0, 0), (1, 0), (1, 1),
                                 (1, 0x7F), (2, 0x7F),
                                 (5, 0x0F), (10, 1)] {
                    let mut r = Reader { buf, pos };
                    let got = r.varuint_bounded(mb, lm);
                    assert_eq!((got, r.pos),
                               oracle(buf, pos, mb, lm),
                               "buf={buf:?} pos={pos} \
                                budget=({mb},{lm})");
                }
            }
        }
        // Golden pins through the public family:
        // single-byte boundary, sequential reads,
        // one-byte-budget overflow via a bounded
        // canonical path is covered above; here
        // the plain readers at a nonzero cursor.
        let mut r = Reader { buf: &[9, 0x7F, 0x80, 0x01, 0],
                             pos: 1 };
        assert_eq!(r.varuint32(), Some(0x7F));
        assert_eq!(r.varuint(), Some(128));
        assert_eq!(r.varint32(), Some(0));
        assert!(r.at_end());
    }
    #[test]
    fn wave49_varuint_two_three_byte_fast_paths_match_oracle() {
        // Writer oracle: the pre-wave49 generic loop,
        // restated independently. The fixed 2-/3-byte
        // extends must emit its exact bytes at and
        // around both width boundaries (127/128,
        // 16383/16384, 2^21-1/2^21) and past them, or
        // every header/count after the field desyncs.
        fn oracle_write(n: u64) -> Vec<u8> {
            let mut buf = Vec::new();
            let mut n = n;
            loop {
                let b = (n & 0x7F) as u8;
                n >>= 7;
                if n == 0 { buf.push(b); break; }
                buf.push(b | 0x80);
            }
            buf
        }
        let mut values: Vec<u64> = vec![
            0, 1, 127, 128, 129, 300, 16_383, 16_384,
            16_385, 0x1F_FFFF, 0x20_0000, 0x20_0001,
            u32::MAX as u64, u64::MAX,
        ];
        // Deterministic sweep across the 2-/3-byte
        // ranges, not just their edges.
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..4096 {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            values.push(s % 0x40_0000);
        }
        for n in values {
            let mut w = Writer::new();
            w.u8(0xEE); // prefix byte: append, not overwrite
            w.varuint(n);
            let mut want = vec![0xEE];
            want.extend_from_slice(&oracle_write(n));
            assert_eq!(w.0, want, "write n={n}");
            assert_eq!(w.0.len() - 1, varuint_len(n), "len n={n}");
            let mut r = Reader::new(&w.0[1..]);
            assert_eq!(r.varuint(), Some(n), "read n={n}");
            assert!(r.at_end(), "read pos n={n}");
        }
        // Golden pins at the boundaries.
        for (n, want) in [
            (128u64, &[0x80, 0x01][..]),
            (16_383, &[0xFF, 0x7F][..]),
            (16_384, &[0x80, 0x80, 0x01][..]),
            (0x1F_FFFF, &[0xFF, 0xFF, 0x7F][..]),
            (0x20_0000, &[0x80, 0x80, 0x80, 0x01][..]),
        ] {
            let mut w = Writer::new();
            w.varuint(n);
            assert_eq!(&w.0[..], want, "golden n={n}");
        }
        // Reader: the two-byte branch must keep the
        // generic loop's contract -- overlong passes
        // plain / refuses canonical, a two-byte budget
        // still refuses overflow past `last_low_max`,
        // truncation and corrupt cursors refuse
        // atomically, and a continuation second byte
        // still reaches the loop (3+ byte forms).
        let mut r = Reader::new(&[0x80, 0x00]);
        assert_eq!(r.varuint32(), Some(0));
        assert_eq!(r.pos, 2);
        let mut r = Reader::new(&[0x80, 0x00]);
        assert_eq!(r.varuint32_canonical(), None);
        assert_eq!(r.pos, 0);
        for (buf, mb, lm, want) in [
            (&[0xFF, 0x7F][..], 2, 0x7F, Some(16_383)),
            (&[0xFF, 0x7F][..], 2, 0x0F, None),
            (&[0xFF, 0x10][..], 2, 0x0F, None),
            (&[0xFF, 0x0F][..], 2, 0x0F, Some(0x7FF)),
            (&[0x80][..], 5, 0x0F, None), // truncated 2nd byte
            (&[0x80, 0x80, 0x01][..], 5, 0x0F, Some(16_384)),
            (&[0x80, 0x80][..], 5, 0x0F, None),
        ] {
            let mut r = Reader::new(buf);
            assert_eq!(r.varuint_bounded(mb, lm), want,
                       "buf={buf:?} budget=({mb},{lm})");
            assert_eq!(r.pos, if want.is_some() {
                varuint_len(want.unwrap()).max(2)
            } else { 0 }, "pos buf={buf:?}");
        }
        for pos in [2, 3, usize::MAX - 1, usize::MAX] {
            let mut r = Reader { buf: &[0x80, 0x01], pos };
            assert_eq!(r.varuint32(), None, "pos={pos}");
            assert_eq!(r.pos, pos, "pos={pos}");
        }
        // Sequential two-byte reads at a nonzero
        // cursor (the packet-header dispatch shape).
        let mut r = Reader { buf: &[9, 0xAC, 0x02, 0x80, 0x01],
                             pos: 1 };
        assert_eq!(r.packet_header(), Some((300, 0, 0)));
        assert_eq!(r.varuint32(), Some(128));
        assert!(r.at_end());
    }
    #[test]
    fn wave50_varuint_four_five_byte_fast_paths_match_oracle() {
        // Writer oracle: the generic loop, restated
        // independently (as wave49). The fixed
        // 4-/5-byte extends must emit its exact
        // bytes at and around both new boundaries
        // (2^28-1/2^28, u32::MAX/u32::MAX+1 --
        // the latter still takes the loop) and
        // across the whole u32 range, or every
        // field after a wide count/position
        // desyncs.
        fn oracle_write(n: u64) -> Vec<u8> {
            let mut buf = Vec::new();
            let mut n = n;
            loop {
                let b = (n & 0x7F) as u8;
                n >>= 7;
                if n == 0 { buf.push(b); break; }
                buf.push(b | 0x80);
            }
            buf
        }
        let mut values: Vec<u64> = vec![
            0x1F_FFFF, 0x20_0000, 0x20_0001,
            0x0FFF_FFFF, 0x1000_0000, 0x1000_0001,
            u32::MAX as u64 - 1, u32::MAX as u64,
            u32::MAX as u64 + 1, u64::MAX,
        ];
        // Deterministic sweep across the full
        // 4-/5-byte ranges, not just their edges.
        let mut s = 0xD1B5_4A32_D192_ED03u64;
        for _ in 0..8192 {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            values.push(s % 0x1_0000_0000);
        }
        for n in values {
            let mut w = Writer::new();
            w.u8(0xEE); // prefix: append, not overwrite
            w.varuint(n);
            let mut want = vec![0xEE];
            want.extend_from_slice(&oracle_write(n));
            assert_eq!(w.0, want, "write n={n}");
            assert_eq!(w.0.len() - 1, varuint_len(n),
                       "len n={n}");
            let mut r = Reader::new(&w.0[1..]);
            assert_eq!(r.varuint(), Some(n), "read n={n}");
            assert!(r.at_end(), "read pos n={n}");
            if n <= u32::MAX as u64 {
                let mut r = Reader::new(&w.0[1..]);
                assert_eq!(r.varuint32(), Some(n as u32),
                           "read32 n={n}");
                assert!(r.at_end(), "read32 pos n={n}");
            }
        }
        // Golden pins at the new boundaries.
        for (n, want) in [
            (0x0FFF_FFFFu64, &[0xFF, 0xFF, 0xFF, 0x7F][..]),
            (0x1000_0000, &[0x80, 0x80, 0x80, 0x80, 0x01][..]),
            (u32::MAX as u64,
             &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F][..]),
            (u32::MAX as u64 + 1,
             &[0x80, 0x80, 0x80, 0x80, 0x10][..]),
        ] {
            let mut w = Writer::new();
            w.varuint(n);
            assert_eq!(&w.0[..], want, "golden n={n}");
        }
        // Varint32 extremes zigzag into the
        // five-byte width; round-trip exact.
        for v in [i32::MIN, i32::MIN + 1, -1, 0, 1,
                  i32::MAX - 1, i32::MAX] {
            let mut w = Writer::new();
            w.varint32(v);
            let mut r = Reader::new(&w.0);
            assert_eq!(r.varint32(), Some(v), "varint32 {v}");
            assert!(r.at_end(), "varint32 pos {v}");
        }
    }
    #[test]
    fn wave51_varuint_three_byte_fast_path_matches_oracle() {
        // Reader oracle: the pre-wave51 generic
        // bounded loop, restated independently.
        // The terminal-third-byte branch and the
        // loop seeded with three folded bytes
        // must agree with it on value *and*
        // consumed width, or every field after a
        // three-byte count/position desyncs.
        fn oracle_read(buf: &[u8], max_bytes: u32,
                       last_low_max: u64)
            -> Option<(u64, usize)>
        {
            if max_bytes == 0 { return None; }
            let mut result = 0u64;
            for i in 0..max_bytes {
                let b = *buf.get(i as usize)?;
                let low = (b & 0x7F) as u64;
                if i == max_bytes - 1 && low > last_low_max {
                    return None;
                }
                result |= low << (i * 7);
                if b & 0x80 == 0 {
                    return Some((result, i as usize + 1));
                }
            }
            None
        }
        // Deterministic buffers across the
        // 1..=5-byte widths (continuation bytes
        // forced where a width needs them, raw
        // elsewhere), judged under both the
        // 32-bit and 64-bit budgets plus the
        // tight 2-/3-byte budgets the new
        // branches special-case.
        let mut s = 0xA24B_AED4_963E_E407u64;
        let mut next = move || {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            s
        };
        for _ in 0..8192 {
            let width = 1 + (next() % 5) as usize;
            let mut buf = [0u8; 6];
            for (i, slot) in buf.iter_mut().enumerate() {
                let b = next() as u8;
                *slot = if i + 1 < width {
                    b | 0x80
                } else if i + 1 == width {
                    b & 0x7F
                } else {
                    b
                };
            }
            for (mb, lm) in [(2, 0x7F), (3, 0x7F),
                             (3, 0x0F), (5, 0x0F),
                             (10, 1)] {
                let want = oracle_read(&buf, mb, lm);
                let mut r = Reader::new(&buf);
                assert_eq!(r.varuint_bounded(mb, lm),
                           want.map(|(v, _)| v),
                           "buf={buf:?} budget=({mb},{lm})");
                assert_eq!(r.pos,
                           want.map_or(0, |(_, w)| w),
                           "pos buf={buf:?} budget=({mb},{lm})");
            }
        }
        // Golden/budget pins at the new branch:
        // three-byte edges, its overflow check,
        // overlong tolerance, truncation, the
        // two-byte budget refusing a continuation
        // second byte, and the seeded loop
        // carrying 4-/5-/10-byte forms.
        for (buf, mb, lm, want, pos) in [
            (&[0x80, 0x80, 0x01][..], 5, 0x0F,
             Some(16_384), 3),
            (&[0xFF, 0xFF, 0x7F][..], 3, 0x7F,
             Some(0x1F_FFFF), 3),
            (&[0xFF, 0xFF, 0x7F][..], 3, 0x0F,
             None, 0),
            (&[0xFF, 0xFF, 0x0F][..], 3, 0x0F,
             Some(0x3_FFFF), 3),
            (&[0x80, 0x80, 0x00][..], 5, 0x0F,
             Some(0), 3), // overlong, plain passes
            (&[0x80, 0x80][..], 5, 0x0F,
             None, 0), // truncated third byte
            (&[0x80, 0x80, 0x01][..], 2, 0x7F,
             None, 0), // continuation past 2-byte budget
            (&[0x80, 0x80, 0x80][..], 3, 0x7F,
             None, 0), // continuation past 3-byte budget
            (&[0x80, 0x80, 0x80, 0x01][..], 5, 0x0F,
             Some(0x20_0000), 4),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F][..], 5, 0x0F,
             Some(u32::MAX as u64), 5),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F][..], 5, 0x0F,
             None, 0),
            (&[0x80, 0x80, 0x80, 0x80, 0x80,
               0x80, 0x80, 0x80, 0x80, 0x01][..], 10, 1,
             Some(1u64 << 63), 10),
            (&[0x80, 0x80, 0x80, 0x80, 0x80,
               0x80, 0x80, 0x80, 0x80, 0x02][..], 10, 1,
             None, 0),
        ] {
            let mut r = Reader::new(buf);
            assert_eq!(r.varuint_bounded(mb, lm), want,
                       "buf={buf:?} budget=({mb},{lm})");
            assert_eq!(r.pos, pos,
                       "pos buf={buf:?} budget=({mb},{lm})");
        }
        // Overlong three-byte form refuses
        // canonical atomically, as wave49's
        // two-byte form did.
        let mut r = Reader::new(&[0x80, 0x80, 0x00]);
        assert_eq!(r.varuint32_canonical(), None);
        assert_eq!(r.pos, 0);
        // Corrupt cursors refuse unmoved.
        for pos in [3, 4, usize::MAX - 1, usize::MAX] {
            let mut r = Reader {
                buf: &[0x80, 0x80, 0x01], pos,
            };
            assert_eq!(r.varuint32(), None, "pos={pos}");
            assert_eq!(r.pos, pos, "pos={pos}");
        }
        // Sequential three-byte reads at a
        // nonzero cursor (count then position).
        let mut r = Reader {
            buf: &[9, 0x80, 0x80, 0x01,
                   0xFF, 0xFF, 0x7F],
            pos: 1,
        };
        assert_eq!(r.count32(), Some(16_384));
        assert_eq!(r.varuint32(), Some(0x1F_FFFF));
        assert!(r.at_end());
    }
    #[test]
    fn wave52_varuint_four_five_byte_fast_paths_match_oracle() {
        // Reader oracle: the generic bounded
        // loop, restated independently (as
        // wave51). The terminal-fourth/-fifth-
        // byte branches and the loop seeded with
        // five folded bytes must agree with it
        // on value *and* consumed width, or
        // every field after a wide count/
        // position desyncs.
        fn oracle_read(buf: &[u8], max_bytes: u32,
                       last_low_max: u64)
            -> Option<(u64, usize)>
        {
            if max_bytes == 0 { return None; }
            let mut result = 0u64;
            for i in 0..max_bytes {
                let b = *buf.get(i as usize)?;
                let low = (b & 0x7F) as u64;
                if i == max_bytes - 1 && low > last_low_max {
                    return None;
                }
                result |= low << (i * 7);
                if b & 0x80 == 0 {
                    return Some((result, i as usize + 1));
                }
            }
            None
        }
        // Deterministic buffers across the
        // 1..=10-byte widths, judged under the
        // 32-/64-bit budgets plus the tight
        // 3-/4-/5-byte budgets the new branches
        // special-case.
        let mut s = 0x8EBC_6AF0_9C88_C6E3u64;
        let mut next = move || {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            s
        };
        for _ in 0..8192 {
            let width = 1 + (next() % 10) as usize;
            let mut buf = [0u8; 11];
            for (i, slot) in buf.iter_mut().enumerate() {
                let b = next() as u8;
                *slot = if i + 1 < width {
                    b | 0x80
                } else if i + 1 == width {
                    b & 0x7F
                } else {
                    b
                };
            }
            for (mb, lm) in [(3, 0x7F), (4, 0x7F),
                             (4, 0x0F), (5, 0x0F),
                             (5, 0x7F), (10, 1)] {
                let want = oracle_read(&buf, mb, lm);
                let mut r = Reader::new(&buf);
                assert_eq!(r.varuint_bounded(mb, lm),
                           want.map(|(v, _)| v),
                           "buf={buf:?} budget=({mb},{lm})");
                assert_eq!(r.pos,
                           want.map_or(0, |(_, w)| w),
                           "pos buf={buf:?} budget=({mb},{lm})");
            }
        }
        // Golden/budget pins at the new
        // branches: four-/five-byte edges, their
        // overflow checks, overlong tolerance,
        // truncation at each new byte, budgets
        // refusing a continuation byte, and the
        // seeded loop carrying 6-/10-byte forms.
        for (buf, mb, lm, want, pos) in [
            (&[0x80, 0x80, 0x80, 0x01][..], 5, 0x0F,
             Some(0x20_0000), 4),
            (&[0xFF, 0xFF, 0xFF, 0x7F][..], 4, 0x7F,
             Some(0x0FFF_FFFF), 4),
            (&[0xFF, 0xFF, 0xFF, 0x7F][..], 4, 0x0F,
             None, 0),
            (&[0xFF, 0xFF, 0xFF, 0x0F][..], 4, 0x0F,
             Some(0x1FF_FFFF), 4),
            (&[0x80, 0x80, 0x80, 0x80, 0x01][..], 5, 0x0F,
             Some(0x1000_0000), 5),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F][..], 5, 0x0F,
             Some(u32::MAX as u64), 5),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F][..], 5, 0x0F,
             None, 0),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0x1F][..], 10, 1,
             Some(0x1_FFFF_FFFF), 5),
            (&[0x80, 0x80, 0x80, 0x00][..], 5, 0x0F,
             Some(0), 4), // overlong, plain passes
            (&[0x80, 0x80, 0x80, 0x80, 0x00][..], 5, 0x0F,
             Some(0), 5), // overlong, plain passes
            (&[0x80, 0x80, 0x80][..], 5, 0x0F,
             None, 0), // truncated fourth byte
            (&[0x80, 0x80, 0x80, 0x80][..], 5, 0x0F,
             None, 0), // truncated fifth byte
            (&[0x80, 0x80, 0x80, 0x01][..], 3, 0x7F,
             None, 0), // continuation past 3-byte budget
            (&[0x80, 0x80, 0x80, 0x80, 0x01][..], 4, 0x7F,
             None, 0), // continuation past 4-byte budget
            (&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01][..],
             5, 0x0F, None, 0), // past 5-byte budget
            (&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01][..],
             10, 1, Some(1u64 << 35), 6),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
               0xFF, 0xFF, 0xFF, 0x01][..], 10, 1,
             Some(u64::MAX), 10),
            (&[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
               0xFF, 0xFF, 0xFF, 0x02][..], 10, 1,
             None, 0),
        ] {
            let mut r = Reader::new(buf);
            assert_eq!(r.varuint_bounded(mb, lm), want,
                       "buf={buf:?} budget=({mb},{lm})");
            assert_eq!(r.pos, pos,
                       "pos buf={buf:?} budget=({mb},{lm})");
        }
        // Overlong four-/five-byte forms refuse
        // canonical atomically, as the narrower
        // forms did; varint32 extremes (five
        // bytes after zigzag) read back exact.
        for buf in [&[0x80, 0x80, 0x80, 0x00][..],
                    &[0x80, 0x80, 0x80, 0x80, 0x00][..]] {
            let mut r = Reader::new(buf);
            assert_eq!(r.varuint32_canonical(), None);
            assert_eq!(r.pos, 0);
        }
        for v in [i32::MIN, -1, 0, 1, i32::MAX] {
            let mut w = Writer::new();
            w.varint32(v);
            let mut r = Reader::new(&w.0);
            assert_eq!(r.varint32(), Some(v), "varint32 {v}");
            assert!(r.at_end(), "varint32 pos {v}");
        }
        // Corrupt cursors refuse unmoved.
        for pos in [5, 6, usize::MAX - 1, usize::MAX] {
            let mut r = Reader {
                buf: &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F],
                pos,
            };
            assert_eq!(r.varuint32(), None, "pos={pos}");
            assert_eq!(r.pos, pos, "pos={pos}");
        }
        // Sequential wide reads at a nonzero
        // cursor (position components).
        let mut r = Reader {
            buf: &[9, 0xFF, 0xFF, 0xFF, 0x7F,
                   0x80, 0x80, 0x80, 0x80, 0x01],
            pos: 1,
        };
        assert_eq!(r.varuint32(), Some(0x0FFF_FFFF));
        assert_eq!(r.varuint32(), Some(0x1000_0000));
        assert!(r.at_end());
    }
    #[test]
    fn wave53_block_pos_triple_fast_paths_match_oracle() {
        // Oracle: three sequential scalar reads,
        // the contract wave42's scan mirrors.
        // The terminal-second/-third-byte
        // branches and the loop seeded with
        // three folded bytes must agree with it
        // on value *and* final `pos` (atomic on
        // refusal), plain and signed, or every
        // field after a position desyncs.
        fn oracle(buf: &[u8], signed: bool)
            -> Option<((i32, i32, i32), usize)>
        {
            let mut r = Reader::new(buf);
            let x = r.varint32()?;
            let y = if signed {
                r.varint32()?
            } else {
                r.varuint32()? as i32
            };
            let z = r.varint32()?;
            Some(((x, y, z), r.pos))
        }
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            s
        };
        for _ in 0..8192 {
            let width = (next() % 17) as usize;
            let mut buf = [0u8; 16];
            for slot in buf.iter_mut() {
                *slot = next() as u8;
            }
            let buf = &buf[..width];
            for signed in [false, true] {
                let want = oracle(buf, signed);
                let mut r = Reader::new(buf);
                let got = if signed {
                    r.signed_block_pos()
                } else {
                    r.block_pos()
                };
                assert_eq!(got, want.map(|(v, _)| v),
                           "buf={buf:?} signed={signed}");
                assert_eq!(r.pos,
                           want.map_or(0, |(_, p)| p),
                           "pos buf={buf:?} signed={signed}");
            }
        }
        // Golden shapes at the new branches:
        // 2+1+2, 2+2+2 signed, 3+2+3, and the
        // seeded loop's 4-/5-byte components,
        // each followed by a sentinel byte.
        for (x, y, z) in [(1000, 70, -1000),
                          (-8192, 16_383, 8191),
                          (100_000, 300, -100_000),
                          (i32::MIN, -64, i32::MAX),
                          (0, 0, 0), (-1, -1, -1)] {
            let mut w = Writer::new();
            w.block_pos(x, y, z);
            w.u8(0xBB);
            let buf = w.finish();
            let mut r = Reader::new(&buf);
            assert_eq!(r.block_pos(), Some((x, y, z)));
            assert_eq!(r.u8(), Some(0xBB));
            assert!(r.at_end());
            let mut w = Writer::new();
            w.signed_block_pos(x, y, z);
            let buf = w.finish();
            let mut r = Reader::new(&buf);
            assert_eq!(r.signed_block_pos(),
                       Some((x, y, z)));
            assert!(r.at_end());
        }
        // Overlong two-/three-byte components
        // keep plain tolerance in every slot
        // (x=1 zigzag, y=2, z=-1 zigzag), and
        // refuse canonical atomically.
        let overlong = [0x82, 0x80, 0x00,
                        0x82, 0x00,
                        0x81, 0x80, 0x00];
        let mut r = Reader::new(&overlong);
        assert_eq!(r.block_pos(), Some((1, 2, -1)));
        assert!(r.at_end());
        let mut r = Reader::new(&overlong);
        assert_eq!(r.block_pos_canonical(), None);
        assert_eq!(r.pos, 0);
        // Truncation at the second/third byte
        // of any slot, a 5th byte past 0x0F,
        // and a 6-byte component all refuse
        // atomically, as wave42 pinned.
        for bad in [&[0x80][..], &[0x80, 0x80][..],
                    &[0x80, 0x00, 0x80][..],
                    &[0x80, 0x00, 0x80, 0x80][..],
                    &[0x80, 0x00, 0x80, 0x00, 0x80][..],
                    &[0x80, 0x00, 0x80, 0x00,
                      0x80, 0x80][..],
                    &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F,
                      0, 0][..],
                    &[0, 0, 0xFF, 0xFF, 0xFF, 0xFF,
                      0x7F][..],
                    &[0, 0x80, 0x80, 0x80, 0x80,
                      0x80, 0x00, 0][..]] {
            let mut r = Reader::new(bad);
            assert_eq!(r.block_pos(), None,
                       "bad={bad:?}");
            assert_eq!(r.pos, 0, "pos bad={bad:?}");
            let mut r = Reader::new(bad);
            assert_eq!(r.signed_block_pos(), None,
                       "bad={bad:?}");
            assert_eq!(r.pos, 0, "pos bad={bad:?}");
        }
        // Corrupt cursor past the end refuses
        // unmoved.
        let mut r = Reader { buf: &[0u8; 4], pos: 5 };
        assert_eq!(r.block_pos(), None);
        assert_eq!(r.pos, 5);
    }
    #[test]
    fn wave54_framed_prefix_fast_paths_match_oracle() {
        // Oracle: the layered form (`varuint32` +
        // canonical width + `remaining()` +
        // `bytes()`, restore on refusal) for one
        // frame, and a `framed_packet_bounded`
        // dispatch loop for whole-batch
        // validation. The terminal-second/-third
        // -byte branches and the loop seeded with
        // three folded bytes in both scans must
        // agree with them on value *and* final
        // `pos`, or validation and dispatch judge
        // different widths and a batch desyncs.
        fn oracle_frame<'a>(
            buf: &'a [u8], canonical: bool,
        ) -> (Option<&'a [u8]>, usize) {
            let mut r = Reader::new(buf);
            let Some(ln) = r.varuint32().map(u64::from)
            else { return (None, 0) };
            if canonical
                && r.pos != varuint32_len(ln as u32)
            {
                return (None, 0);
            }
            if ln > r.remaining() as u64 {
                return (None, 0);
            }
            match r.bytes(ln as usize) {
                Some(b) => (Some(b), r.pos),
                None => (None, 0),
            }
        }
        fn oracle_batch(
            buf: &[u8], max_packets: usize,
            max_packet_len: usize,
        ) -> Option<usize> {
            let mut r = Reader::new(buf);
            let mut count = 0usize;
            while !r.at_end() {
                if count >= max_packets { return None; }
                r.framed_packet_bounded(max_packet_len)?;
                count += 1;
            }
            Some(count)
        }
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            s
        };
        for _ in 0..8192 {
            let width = (next() % 41) as usize;
            let mut buf = [0u8; 40];
            for slot in buf.iter_mut() {
                *slot = next() as u8;
            }
            // Bias half the buffers toward a
            // plausible two-/three-byte prefix so
            // the new branches, not just refusal,
            // are exercised against the oracle.
            if next() & 1 == 0 && width >= 3 {
                buf[0] = 0x80 | (next() % 32) as u8;
                buf[1] = (next() % 4) as u8;
                if next() & 1 == 0 {
                    buf[1] |= 0x80;
                    buf[2] = (next() % 2) as u8;
                }
            }
            let buf = &buf[..width];
            for canonical in [false, true] {
                let (want, want_pos) =
                    oracle_frame(buf, canonical);
                let mut r = Reader::new(buf);
                let got = if canonical {
                    r.framed_packet_canonical()
                } else {
                    r.framed_packet()
                };
                assert_eq!(got, want,
                    "buf={buf:?} canonical={canonical}");
                assert_eq!(r.pos, want_pos,
                    "pos buf={buf:?} canonical={canonical}");
            }
            for (mp, ml) in [(0, 0), (1, 127), (2, 300),
                             (usize::MAX, usize::MAX)] {
                assert_eq!(
                    Reader::new(buf)
                        .validate_framed_batch(mp, ml),
                    oracle_batch(buf, mp, ml),
                    "batch buf={buf:?} mp={mp} ml={ml}");
            }
        }
        // Golden widths at both new branches and
        // their boundaries, each batch ending in
        // a sentinel frame: validation counts
        // both, dispatch returns both bodies.
        for body_len in [0usize, 1, 127, 128, 129,
                         300, 16_383, 16_384, 20_000] {
            let mut w = Writer::new();
            w.framed(&vec![0x5Au8; body_len]);
            w.framed(&[0xBB]);
            let buf = w.finish();
            // Cap admits the 1-byte sentinel too.
            assert_eq!(Reader::new(&buf)
                .validate_framed_batch(
                    2, body_len.max(1)),
                Some(2), "body_len={body_len}");
            assert_eq!(Reader::new(&buf)
                .validate_framed_batch(
                    1, body_len.max(1)),
                None, "cap body_len={body_len}");
            if body_len > 1 {
                assert_eq!(Reader::new(&buf)
                    .validate_framed_batch(
                        2, body_len - 1),
                    None, "len cap body_len={body_len}");
            }
            let mut r = Reader::new(&buf);
            assert_eq!(r.framed_packet_canonical()
                .map(<[u8]>::len), Some(body_len));
            assert_eq!(r.framed_packet(),
                       Some(&[0xBBu8][..]));
            assert!(r.at_end());
        }
        // Overlong two-/three-byte prefixes keep
        // plain tolerance in both scans and
        // refuse canonical dispatch atomically.
        let mut overlong = vec![0x80, 0x81, 0x00];
        overlong.extend_from_slice(&[9u8; 128]);
        for buf in [&[0x82, 0x00, 0xAA, 0xBB][..],
                    &[0x82, 0x80, 0x00, 0xAA, 0xBB][..],
                    &overlong[..]] {
            assert_eq!(Reader::new(buf)
                .validate_framed_batch(1, 128),
                Some(1), "buf={buf:?}");
            let mut r = Reader::new(buf);
            assert!(r.framed_packet().is_some());
            assert!(r.at_end());
            let mut r = Reader::new(buf);
            assert_eq!(r.framed_packet_canonical(),
                       None, "buf={buf:?}");
            assert_eq!(r.pos, 0);
        }
        // Truncation at the second/third prefix
        // byte, a 5th byte past 0x0F, and a
        // 6-byte prefix refuse in both scans,
        // dispatch atomically.
        for bad in [&[0x80][..], &[0x80, 0x80][..],
                    &[0x80, 0x80, 0x80][..],
                    &[0xFF, 0xFF, 0xFF, 0xFF, 0x1F][..],
                    &[0x80, 0x80, 0x80, 0x80,
                      0x80, 0x00][..],
                    &[0xAC, 0x02, 1, 2, 3][..]] {
            assert_eq!(Reader::new(bad)
                .validate_framed_batch(
                    usize::MAX, usize::MAX),
                None, "bad={bad:?}");
            let mut r = Reader::new(bad);
            assert_eq!(r.framed_packet(), None,
                       "bad={bad:?}");
            assert_eq!(r.pos, 0, "pos bad={bad:?}");
        }
        // Corrupt cursor past the end refuses
        // unmoved in both scans.
        let r = Reader { buf: &[0u8; 4], pos: 5 };
        assert_eq!(r.validate_framed_batch(9, 9), None);
        let mut r = Reader { buf: &[0u8; 4], pos: 5 };
        assert_eq!(r.framed_packet(), None);
        assert_eq!(r.pos, 5);
    }
}
