//! A fast, deterministic, non-cryptographic hasher in the FxHash family
//! (rotate-xor-multiply, as popularised by rustc's FxHash; the seed, the
//! non-zero initial state, the parallel one-multiply word fold and
//! the one-multiply finish avalanche here are this crate's own) for
//! hot maps keyed by small integers, such as chunk
//! coordinates, and by trusted strings.
//!
//! The seed is fixed, so hash values are reproducible within a build but
//! are not a stable format: never persist them or send them on the wire,
//! and iteration order of maps using this hasher carries no meaning.
//! Because the seed is fixed and public, this hasher offers no HashDoS
//! resistance; do not key it by attacker-controlled strings.
//!
//! Copied from Horizon `horizon-core/src/fast_hash.rs` (the `FxHasher`/
//! `FxHashMap`/`FxHashSet` API and the seed; Horizon's `FxBuild` alias
//! is not exported, as no Bedrock caller names it), then harmonised
//! for Bedrock: the live Bedrock callers key these maps by signed
//! block/chunk pairs, triples and quadruples, `i32`/`i64` chunk
//! keys, `u32` entity/palette ids, `NonZeroU32` residency ids,
//! level UUIDs (a dimension name plus
//! `[i32; 4]`), `bool`/`u8`-tagged coordinate tuples, `usize`
//! density-cell ids, `BlockPos`/`ChunkPos`/`TickTypeId`/
//! `DecorationBiome`/`BlockEventData`/`JoinSeq`/`Owner`/`Location`/
//! `DimensionKey` values, horizon-mod-runtime's generic attachment
//! handle `H`, horizon-gameplay mob_index's generic key `K`, `u64`
//! mod-held ids, trusted runtime/dimension/profile/model-layer
//! names (`&'static str`
//! and owned `String`), the registry's bounded saved-state `Tag`
//! cache, and (via `FxHasher` directly) item stacks hashed for
//! stack_memo's 128 slots, so every integer width up to 64 bits is
//! fed as one word (`u128`/`i128` as two words, low
//! half first), byte writes encode their length in a marker bit
//! in the final word (exact multiples in the final step's own
//! rotation, paying no extra step) and step with different
//! rotations than integer words (domain separation, see
//! `write`), and the recurrence
//! below replaces Horizon's affine `(hash + word) * SEED`
//! step and bare rotate (see the notes on `add`/`finish`). Hash values
//! are internal only, so this changes no wire or save format.
//!
//! Single owner of the fast-hash family for the whole tree, and all
//! three `pub` surfaces below have external production callers, so
//! none can be demoted to `pub(crate)`/`cfg(test)` from this file:
//! `FxHasher` is named directly by horizon-client-lib's stack_memo
//! slot hasher (and is embedded in both aliases), while
//! `FxHashMap`/`FxHashSet` are used by the root crate's worldgen
//! overlay/cache maps and entities tick set, this crate's
//! density/geometry/paletted/ticks maps, horizon-world's
//! block-state-properties/registry/level-ticks/worldgen caches,
//! horizon-client-lib's join-seq residency/grid, ticket levels and
//! mobs, horizon-gameplay (allays, api_values, item_areas, lan/idle,
//! minecarts, mob_index, mob_level, tick_profile, villager_level,
//! via the `horizon_client::fast_hash` re-export), and
//! horizon-mod-runtime's attachment index. No local
//! FxHasher/FastMap/FastSet duplicate remains elsewhere, and
//! `horizon_client::fast_hash` is a plain re-export of this
//! module, not a second copy. (The only other `Hasher` impl in
//! src/+crates/ is horizon-threads' `AddrHash`, which is not part
//! of this family: it is
//! the heap sampler's address-identity hasher for its allocation
//! hot path, keyed only by `usize`.)
use std::hash::{BuildHasherDefault, Hasher};

const SEED: u64 = 0xf135_7aea_2e62_a9c5;

/// The parallel word fold xored into each step in `add_rotated`:
/// a `>> 32` xor-fold of the input, one odd multiply (the XXH3
/// avalanche constant) and a `>> 29` xor-fold, hence bijective.
/// The input fold is load-bearing: without it the fold product's
/// low bits saw only the low bits of `word ^ prev`, so a last
/// field differing only in a high bit -- a packed id's tag bit,
/// the last byte of an exact-multiple byte write -- left the low
/// bucket bits almost fixed (`(x, 0)`/`(x, 1 << 55)` shared a
/// bucket modulo 8 for 930/1024 `x`, expectation 128; one-bit
/// avalanche bottomed at 3 flipped bits). Folding the high half
/// down first puts every input bit into the product's low half
/// (single-bit tags share a bucket modulo 8 at expectation and a
/// one-bit change flips 18..=48 output bits, mean 32.0, with the
/// finish avalanche below; pinned by
/// `high_bit_tag_does_not_fix_low_bucket_bits`).
/// It takes `word ^ prev`, not the word
/// alone, and runs beside the step multiply instead of feeding it:
/// the previous design pre-mixed the word through a one-multiply
/// avalanche (`^ >> 37`, multiply, `^ >> 32`) inside the step
/// product, which put two multiplies in series on the dependency
/// chain of every word -- the hottest path this crate has, and
/// pair/triple chunk keys pay it two/three times per lookup. Here
/// both multiplies depend only on `prev`/`word`, so the chain is
/// one multiply deep; the instruction count is the same minus the
/// pre-mix's first xor-shift. (Local timings under the shared
/// build load were too noisy to quote; the claim is the shorter
/// dependency chain, not a measured percentage.)
///
/// Two details are load-bearing, both measured against the naive
/// parallel form. Folding `word` alone left the last-field tag
/// differential rigid again (`(x, 0)`/`(x, 1)` shared a bucket
/// modulo 8 for 0/4096 `x`, because the fold term was then a
/// constant xor and the product's low bits move in lockstep);
/// xoring `prev` in makes the fold term prefix-dependent and the
/// statistic random (`(x, 0)`/`(x, 1)` share a bucket modulo 8
/// for 479/4096 `x`, expectation 512). The fold shift is 29, not
/// 32, so the fold contributes product bits 29..=60 to the low
/// half rather than collapsing onto the raw product's low half,
/// whose low bits see only low input bits; strided ids spread
/// over the low buckets (pinned by
/// `strided_ids_spread_over_buckets`), and sequential/grid/tag
/// spread matches the serial pre-mix within noise.
#[inline]
fn fold64(h: u64) -> u64 {
    let h = h ^ (h >> 32);
    let h = h.wrapping_mul(0x1656_6791_9e37_79f9);
    h ^ (h >> 29)
}

// `Clone`/`Copy` are Horizon's original surface and `Clone` is
// load-bearing in production: cloning an `FxHashMap`/`FxHashSet`
// (e.g. horizon-client-lib ticket_levels' `Paused`, which derives
// `Clone` over an `FxHashSet<(i32, i32)>`) requires the builder --
// hence this hasher -- to be `Clone`. There is deliberately no
// `Debug`: no caller in src/+crates/ formats an `FxHasher` (the
// only direct production caller, stack_memo's slot hasher, only
// feeds and finishes it), Horizon's original had none, the derived
// impl would print the private running state, and `Debug` on the
// maps/sets themselves does not need it (std's `HashMap`/`HashSet`
// `Debug` impls bound only the key/value types), so `Paused`'s
// derived `Debug` is unaffected.
#[derive(Clone, Copy)]
pub struct FxHasher {
    hash: u64,
}
impl Default for FxHasher {
    #[inline]
    fn default() -> Self {
        // A non-zero initial state, so empty input does not finish
        // as 0 and the first word (an all-zero key's origin field,
        // index 0) is mixed against a non-zero state in both the
        // product and the fold term, not against nothing.
        Self { hash: SEED }
    }
}
impl FxHasher {
    /// One integer word (every `write_u*`/`write_i*` specialisation).
    #[inline]
    fn add(&mut self, word: u64) {
        self.add_rotated::<5>(word);
    }
    /// One full byte-string payload word (`write`'s non-final
    /// words). The different rotation is the domain separation
    /// documented on `write`: a byte write must not be
    /// reproducible word for word by integer fields.
    #[inline]
    fn add_bytes_word(&mut self, word: u64) {
        self.add_rotated::<17>(word);
    }
    /// The final word of a byte write whose length is not a
    /// multiple of 8 (or is empty): the zero-padded tail with
    /// the length's remainder encoded as a marker bit, stepped
    /// with a third rotation so a write's boundary is marked by
    /// the step type itself (see `write`).
    #[inline]
    fn add_bytes_final(&mut self, word: u64) {
        self.add_rotated::<29>(word);
    }
    /// The final word of a non-empty exact-multiple byte write:
    /// the last payload word itself, stepped with a fourth
    /// rotation. The step type carries what a marker bit cannot
    /// (there is no spare bit in a full word): it says "the
    /// write ends here and this word is all payload", so exact
    /// multiples pay no extra bare-marker step -- an 8-byte
    /// payload is one step, not two (see `write`).
    #[inline]
    fn add_bytes_final_exact(&mut self, word: u64) {
        self.add_rotated::<41>(word);
    }
    #[inline]
    fn add_rotated<const ROT: u32>(&mut self, word: u64) {
        // Rotate-xor before the multiply, as in rustc's FxHash. A plain
        // `(hash + word) * SEED` recurrence is affine over Z/2^64, so
        // exact collisions are constructible by arithmetic alone: the
        // pair `(a, b)` hashed identically to `(a + 1, b - SEED)`, and
        // likewise for longer composite keys (positions, packed ids).
        // The rotate makes each step non-linear in the previous state,
        // so no such closed-form collision family exists.
        //
        // The previous state is also xored back in (halves swapped)
        // after the multiply. Without it, a word equal to
        // `state.rotate_left(ROT)` -- one crafted 8-byte word in a
        // `Tag::ByteArray` key of the registry's saved-states map, or
        // one full-width field of a composite key -- zeroed the state
        // and erased every earlier field, so keys differing only
        // before that word collided exactly once their suffixes
        // matched. With the xor-back (and the fold term below),
        // that word leaves prefix-dependent terms behind instead
        // of nothing.
        //
        // The xor-back alone still left the state exactly
        // forceable: `SEED` is odd, hence invertible, so for any
        // prefix state and any chosen target state one crafted word
        // `rotate_left(ROT) ^ (target ^ rotate_left(32)) * SEED^-1`
        // landed on that target, erasing the prefix just as surely
        // as the zeroing word did (keys differing only before it
        // collided exactly once their suffixes matched). Feeding
        // the word back rotated outside the multiply closed that
        // closed form, but not the bit-serial one: with only the
        // raw word inside the multiply and rotated outside it, the
        // forcing equation is triangular bit by bit (product bit
        // `i` depends only on word bits `<= i`, the rotated term
        // on one known-or-derivable bit), so 27 free low bits plus
        // the 27 remaining constraint bits gave a practical ~2^27
        // search for a word landing any prefix on any chosen state
        // -- e.g. `0x6df0_1e05_9caf_5112` after prefix `1`
        // reproduced prefix `999`'s state exactly, so `(1, that
        // word, 7)` and `(999, 7)` collided. The parallel
        // `fold64(word ^ prev)` term breaks the triangularity
        // without lengthening the dependency chain (see
        // `fold64`): its bit `i` depends on fold-product bits `i`
        // and `i + 29`, hence on word bits up to `i + 29`, so no
        // bit-serial derivation exists. `fold64` is bijective, so
        // distinct words stay distinct inputs to it.
        //
        // The rotated word feed-back is therefore gone: the fold
        // term supersedes both defences it provided (no closed
        // form, no triangularity), and it cost a rotate (a shift
        // for the narrow integer fields) plus an xor -- and the
        // register pressure to keep the word alive across both
        // multiplies -- on every word of every key. The xor-back
        // stays: it is what separates complementary prefix states
        // after a zeroing word, whose fold inputs coincide
        // (`fold64(rot(p) ^ p) == fold64(rot(!p) ^ !p)`), pinned
        // by `zeroing_word_keeps_complementary_prefixes_apart`.
        // Hash values change for non-zero words; they are
        // internal only (see the module docs), and the bucket,
        // slot, strided and avalanche differentials below pin the
        // distribution the shorter step must keep.
        //
        // The constant `SEED` xor at the end keeps the zero state
        // from being absorbing: without it a state of exactly 0
        // (however reached) fed a zero word stayed 0, so trailing
        // zero fields after it were invisible and distinct keys
        // collapsed onto their shared suffix. It costs one xor
        // with a constant the step already loads. (The fold term
        // is also 0 there -- `fold64(0 ^ 0) == 0` -- so the zero
        // state still steps exactly to `SEED`.)
        let prev = self.hash;
        self.hash = (prev.rotate_left(ROT) ^ word).wrapping_mul(SEED)
            ^ fold64(word ^ prev)
            ^ prev.rotate_left(32)
            ^ SEED;
    }
    /// The generic byte-write body, outlined cold: `write` only
    /// routes payloads over 24 bytes here, so the common names
    /// (a 15-byte `minecraft:stone`, a 19-byte
    /// `minecraft:overworld`, dimension/profile names) hash
    /// inline at the call site instead of paying a call into
    /// this loop-and-jump-table body plus the stack spill of
    /// the running state around it. Contract: the sole caller
    /// (`write`'s `_` arm) routes only payloads over 24 bytes
    /// here, so this body steps exactly the sequence `write`'s
    /// small path steps for those lengths -- no hash value
    /// depends on which side of the 24-byte split a payload
    /// falls -- and it carries no short-payload tail arms:
    /// those were unreachable from the only call site, and
    /// keeping them invited editing dead code as if it ran.
    /// Pinned directly by
    /// `write_long_contract_matches_write_above_inline_split`.
    #[cold]
    #[inline(never)]
    fn write_long(&mut self, bytes: &[u8]) {
        debug_assert!(bytes.len() > 24, "write_long contract: >24 bytes");
        // Encode the length in the final word instead of stepping
        // a separate length word first. The old length-first form
        // paid one whole extra `add_rotated` (two multiplies on
        // the dependency chain) for every byte write whose length
        // is not a multiple of 8 -- a 15-byte name took 3 steps
        // for 2 words of payload, a short name 2 steps for 1.
        // Here full words step as payload and the tail word
        // carries a marker bit at byte `rest.len()`: the number
        // of payload steps plus the marker position recover the
        // exact length, so strings differing only in trailing
        // zero bytes (and the empty string versus no write at
        // all) still differ. A non-empty exact multiple has no
        // tail to carry a marker and no spare bit in its last
        // full word, so it used to pay a whole extra bare-marker
        // step -- an 8-byte `Tag::ByteArray`/name payload took
        // two steps for one word. Instead its last word steps
        // with a fourth rotation (`add_bytes_final_exact`): the
        // step type itself encodes "ends here, all payload", the
        // payload-step count recovers the length, and no extra
        // step is paid. The encoding into the stepped
        // (rotation, word) sequence is injective: payload steps
        // precede exactly one final step, whose rotation says
        // whether the final word is marker-encoded tail or full
        // payload -- so `write(b"a")` (final-29 marker word
        // `0x161`) cannot be spelled by the 8-byte
        // `write(b"a\x01\0\0\0\0\0\0")` (final-41 word `0x161`),
        // nor `write(b"")` by `write(b"\x01\0\0\0\0\0\0\0")`.
        //
        // The final word steps with its own rotation (29/41, vs
        // payload 17 and integer 5), which is what keeps split
        // writes self-delimiting without the length prefix: each
        // write ends with exactly one final-rotation step and no
        // payload/integer step uses either, so a concatenation of
        // writes cannot be repartitioned into different writes
        // (with a shared rotation it could: `write(b"a")` then
        // `write(b"")` would spell the same two words as the
        // single 8-byte `write(b"a\x01\0\0\0\0\0\0")`). It is
        // also the domain separation from integer fields: with
        // the integer step, a byte write was word-for-word
        // identical to integer fields spelling its length and
        // payload -- `write(b"")` hashed exactly as the integer
        // `0u64`, and `write(b"abcdefgh")` exactly as the pair
        // `(8u64, u64::from_le_bytes(*b"abcdefgh"))` -- so a
        // composite or manually hashed key mixing a byte-string
        // field with integer fields (a name/`Tag::ByteArray`
        // beside packed ids, an item stack's name beside its
        // count) had exact collisions by construction, no search
        // needed. The byte steps' different rotations mean no
        // integer tuple reproduces a byte write identically;
        // equality is back to being an ordinary hash collision.
        let (words, rest) = bytes.as_chunks::<8>();
        if rest.is_empty() {
            // Exact multiple over 24 bytes: `words` is non-empty
            // by the contract above, so `split_last` cannot fail.
            let (last, payload) = words.split_last().unwrap();
            for word in payload {
                self.add_bytes_word(u64::from_le_bytes(*word));
            }
            self.add_bytes_final_exact(u64::from_le_bytes(*last));
            return;
        }
        for word in words {
            self.add_bytes_word(u64::from_le_bytes(*word));
        }
        // Build the tail word without a variable-length copy:
        // zeroing an 8-byte buffer and `copy_from_slice`-ing
        // `rest` into it compiles to a `memcpy` call, dwarfing
        // the two multiplies of the step itself. Exact multiples
        // having returned above, `rest` holds 1..=7 bytes and
        // the payload is over 24 bytes, so the same tail word
        // is the payload's last 8 bytes shifted right past the
        // bytes that belong to the previous word: one fixed-size
        // load and a shift, bit-for-bit the word the copy
        // produced, so no hash value changes. (The under-8-byte
        // tail construction lives in `write`'s small path, the
        // only place it can execute.)
        let tail_word =
            u64::from_le_bytes(*bytes.last_chunk::<8>().unwrap()) >> ((8 - rest.len()) * 8);
        self.add_bytes_final(tail_word | (1u64 << (rest.len() * 8)));
    }
}
impl Hasher for FxHasher {
    #[inline(always)]
    fn write(&mut self, bytes: &[u8]) {
        // Small payloads step inline, long ones take the cold
        // body in `write_long`. Both step the identical
        // (rotation, word) sequence documented there -- payload
        // words, then one final word carrying the length marker
        // (or the exact-final rotation at 8/16/24 bytes) -- so
        // hash values are unchanged at every length; only the
        // call, the word loop and the length dispatch are
        // skipped for the names that dominate the string-keyed
        // maps. The inline split sits at 24 bytes, not 16: the
        // `minecraft:` namespace alone is 10 bytes, so most
        // namespaced ids (`minecraft:overworld`,
        // `minecraft:the_nether`, `minecraft:stone_stairs`)
        // land at 17..=24 bytes and used to pay the cold call
        // plus loop setup for what is two payload words and a
        // final word. The tail constructions are the same
        // fixed-size loads `write_long` uses: an overlapping
        // last-8 load shifted right at 9..=15 and 17..=23
        // bytes, an exact-length match below 8. Resolve the
        // payload/final words first and step them once, below:
        // stepping inside each length arm would duplicate the
        // two-multiply step per arm in every inlined call site.
        let (payload, payload2, final_word, exact) = match bytes.len() {
            0..=7 => {
                let tail_word = match *bytes {
                    [] => 0,
                    [a] => u64::from(a),
                    [a, b] => u64::from(u16::from_le_bytes([a, b])),
                    [a, b, c] => u64::from_le_bytes([a, b, c, 0, 0, 0, 0, 0]),
                    [a, b, c, d] => u64::from(u32::from_le_bytes([a, b, c, d])),
                    [a, b, c, d, e] => u64::from_le_bytes([a, b, c, d, e, 0, 0, 0]),
                    [a, b, c, d, e, f] => u64::from_le_bytes([a, b, c, d, e, f, 0, 0]),
                    [a, b, c, d, e, f, g] => {
                        u64::from_le_bytes([a, b, c, d, e, f, g, 0])
                    }
                    _ => unreachable!(),
                };
                (None, None, tail_word | (1u64 << (bytes.len() * 8)), false)
            }
            8 => (
                None,
                None,
                u64::from_le_bytes(*bytes.first_chunk::<8>().unwrap()),
                true,
            ),
            9..=15 => {
                let tail_word = u64::from_le_bytes(*bytes.last_chunk::<8>().unwrap())
                    >> ((16 - bytes.len()) * 8);
                (
                    Some(u64::from_le_bytes(*bytes.first_chunk::<8>().unwrap())),
                    None,
                    tail_word | (1u64 << ((bytes.len() - 8) * 8)),
                    false,
                )
            }
            16 => (
                Some(u64::from_le_bytes(*bytes.first_chunk::<8>().unwrap())),
                None,
                u64::from_le_bytes(*bytes.last_chunk::<8>().unwrap()),
                true,
            ),
            17..=23 => {
                let tail_word = u64::from_le_bytes(*bytes.last_chunk::<8>().unwrap())
                    >> ((24 - bytes.len()) * 8);
                (
                    Some(u64::from_le_bytes(*bytes.first_chunk::<8>().unwrap())),
                    Some(u64::from_le_bytes(
                        *bytes[8..].first_chunk::<8>().unwrap(),
                    )),
                    tail_word | (1u64 << ((bytes.len() - 16) * 8)),
                    false,
                )
            }
            24 => (
                Some(u64::from_le_bytes(*bytes.first_chunk::<8>().unwrap())),
                Some(u64::from_le_bytes(
                    *bytes[8..].first_chunk::<8>().unwrap(),
                )),
                u64::from_le_bytes(*bytes.last_chunk::<8>().unwrap()),
                true,
            ),
            _ => {
                self.write_long(bytes);
                return;
            }
        };
        if let Some(word) = payload {
            self.add_bytes_word(word);
        }
        if let Some(word) = payload2 {
            self.add_bytes_word(word);
        }
        if exact {
            self.add_bytes_final_exact(final_word);
        } else {
            self.add_bytes_final(final_word);
        }
    }
    // `write_length_prefix`/`write_str` are unstable to override on
    // this toolchain (hasher_prefixfree_extras), so the defaults stand:
    // length prefix routes to `write_usize` (the same single `add`),
    // and `write_str` is `write` plus a 0xff terminator word.
    // The integer specialisations below feed the zero-extended bit
    // pattern of the value as a single word (unlike `write`, which
    // marker-encodes its length), so a signed value and its unsigned counterpart of
    // the same width hash alike; they only skip the byte-slice round
    // trip.
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_u128(&mut self, i: u128) {
        self.add(i as u64);
        self.add((i >> 64) as u64);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
    #[inline]
    fn write_i8(&mut self, i: i8) {
        self.add(u64::from(i as u8));
    }
    #[inline]
    fn write_i16(&mut self, i: i16) {
        self.add(u64::from(i as u16));
    }
    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.add(u64::from(i as u32));
    }
    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.add(i as u64);
    }
    #[inline]
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i as u128);
    }
    #[inline]
    fn write_isize(&mut self, i: isize) {
        self.add(i as usize as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        // Avalanche the state with one multiply; do not return
        // the raw state, and do not merely xor-fold it. The
        // step's final multiply leaves the low bucket bits with
        // a deterministic differential: however well spread
        // their counts are, the low bits of a product depend
        // only on the low bits of its factors, so changing only
        // the last field moved them in lockstep for every
        // prefix -- `(x, 0)` and `(x, 1)` shared their low
        // three bits and differed in bit 3 for all `x`, and
        // likewise `(x, z, false)`/`(x, z, true)`. In a small
        // table (bucket mask within those bits) every such
        // tagged pair landed in exactly the same bucket; in a
        // larger one the pairs were still rigidly paired eight
        // buckets apart modulo 16. Bucket-count spread tests
        // cannot see this; a differential test can
        // (`last_field_tag_does_not_fix_low_bucket_bits`).
        //
        // The previous finish, `hash ^ (hash >> 32) ^
        // (hash >> 60)`, decorrelated those low bits but left
        // the middle bits rigid instead: flipping bit 58 of the
        // last field flipped output bit 35 for 98.7% of
        // prefixes, and the bits stack_memo picks its slot
        // from, `(finish() >> 32) % 128`, clustered hard on
        // high-bit tags -- `(x, 0)` and `(x, 1 << 62)` shared
        // a slot for 7136/65536 `x` (expectation 512), bit 63
        // for 3436/65536, while bits 37..=61 almost never
        // shared one. Distribution tests cannot see this
        // either; the slot differential test can
        // (`slot_bits_do_not_cluster_on_high_bit_tag`).
        //
        // One odd multiply spreads the state's low bits upward
        // and the xor-fold brings the product's high half back
        // down, so every output bit depends on the whole state:
        // the worst one-bit avalanche deviation over all
        // input/output bit pairs is now ~0.015 of prefixes
        // (was 0.487), slot sharing is at expectation for every
        // tag bit, and the low-bucket differentials above stay
        // at expectation. Both operations are bijective (odd
        // multiply, triangular xor-fold), so the finish creates
        // and removes no full-width collisions. It costs one
        // multiply per hash, not per word, and one shift/xor
        // pair fewer than the xor-fold finish it replaces; the
        // high 32 bits are no longer passed through untouched,
        // which only re-rolls hashbrown's top-7 control bits
        // and stack_memo's slot pick, both internal.
        let mixed = self.hash.wrapping_mul(0xd6e8_feb8_6659_fd93);
        mixed ^ (mixed >> 32)
    }
}
// No exported `FxBuild` builder alias: no production caller names it
// (callers construct maps/sets via `Default`/`with_capacity_and_hasher`
// with the hasher type inferred), so the builder stays spelled out
// here and any future caller must name `BuildHasherDefault<FxHasher>`
// explicitly rather than depending on a dead surface.
pub type FxHashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FxHasher>>;
pub type FxHashSet<K> = std::collections::HashSet<K, BuildHasherDefault<FxHasher>>;

#[cfg(test)]
mod tests {
    use super::*;

    type FxBuild = BuildHasherDefault<FxHasher>;

    #[test]
    fn nearby_chunks_spread_over_buckets() {
        let mut map: FxHashMap<(i32, i32), i32> = FxHashMap::default();
        for x in -40..40 {
            for z in -40..40 {
                map.insert((x, z), x * z);
            }
        }
        assert_eq!(map.len(), 6400);
        assert_eq!(map[&(-7, 13)], -91);
        let mut low = std::collections::HashSet::new();
        for x in 0..64 {
            low.insert(std::hash::BuildHasher::hash_one(&FxBuild::default(), (x, 0)) & 63);
        }
        assert!(low.len() > 32, "low bits vary: {}", low.len());
    }

    #[test]
    fn bedrock_production_key_shapes_stay_distinct() {
        // The shapes the live Bedrock callers actually key by: the
        // worldgen overlay's signed block triples (origin and axis
        // neighbours must not collapse onto each other), trusted
        // runtime-name strings, and `u32` entity ids in a tick set.
        let build = FxBuild::default();
        let triples = [
            (0, 0, 0),
            (1, 0, 0),
            (0, 1, 0),
            (0, 0, 1),
            (-1, 0, 0),
            (0, -1, 0),
            (0, 0, -1),
            (16, 64, -16),
            (-16, 64, 16),
        ];
        let mut seen = std::collections::HashSet::new();
        for triple in triples {
            assert!(
                seen.insert(std::hash::BuildHasher::hash_one(&build, triple)),
                "overlay triple {triple:?} collides"
            );
        }
        let mut overlay: FxHashMap<(i32, i32, i32), i32> = FxHashMap::default();
        for (index, triple) in triples.iter().enumerate() {
            overlay.insert(*triple, index as i32);
        }
        for (index, triple) in triples.iter().enumerate() {
            assert_eq!(overlay[triple], index as i32);
        }
        let mut runtime: FxHashMap<&'static str, i32> = FxHashMap::default();
        runtime.insert("minecraft:stone", 1);
        runtime.insert("minecraft:dirt", 2);
        runtime.insert("minecraft:stone_stairs", 3);
        assert_eq!(runtime["minecraft:stone"], 1);
        assert_eq!(runtime["minecraft:stone_stairs"], 3);
        // Owned-`String` maps (dimension/profile/model-layer names)
        // must be borrow-lookupable by `&str`: `String`, `&str` and
        // `str` all hash through the same `write` + terminator path.
        let mut owned: FxHashMap<String, i32> = FxHashMap::default();
        owned.insert("minecraft:overworld".to_owned(), 7);
        assert_eq!(owned.get("minecraft:overworld"), Some(&7));
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, "minecraft:overworld".to_owned()),
            std::hash::BuildHasher::hash_one(&build, "minecraft:overworld")
        );
        // Array triples (item-area/grid cells) and `i64` chunk keys
        // (tick/density maps) keep axis/sign distinctions too.
        let mut cells: FxHashMap<[i32; 3], i32> = FxHashMap::default();
        cells.insert([0, 0, 0], 0);
        cells.insert([1, 0, 0], 1);
        cells.insert([0, 0, -1], 2);
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[&[0, 0, -1]], 2);
        let mut chunks: FxHashSet<i64> = FxHashSet::default();
        for key in [0i64, 1, -1, 1 << 32, -(1 << 32)] {
            assert!(chunks.insert(key));
        }
        let mut ticked: FxHashSet<u32> = FxHashSet::default();
        for id in 0..512u32 {
            assert!(ticked.insert(id));
        }
        for id in (0..512u32).step_by(2) {
            assert!(ticked.remove(&id));
        }
        assert_eq!(ticked.len(), 256);
        assert!(ticked.contains(&511));
        assert!(!ticked.contains(&510));
    }

    #[test]
    fn zero_fields_are_not_invisible() {
        let build = FxBuild::default();
        let empty = std::hash::BuildHasher::hash_one(&build, ());
        let zero = std::hash::BuildHasher::hash_one(&build, 0u64);
        let zero_pair = std::hash::BuildHasher::hash_one(&build, (0u64, 0u64));
        assert_ne!(empty, zero);
        assert_ne!(zero, zero_pair);
        assert_ne!(zero, 0);
        // Leading zero fields must perturb the hash, not vanish.
        let bare = std::hash::BuildHasher::hash_one(&build, 5u64);
        let one_leading = std::hash::BuildHasher::hash_one(&build, (0u64, 5u64));
        let two_leading = std::hash::BuildHasher::hash_one(&build, (0u64, 0u64, 5u64));
        assert_ne!(bare, one_leading);
        assert_ne!(one_leading, two_leading);
    }

    #[test]
    fn finish_folds_high_half_into_low_bits_and_avalanches() {
        let build = FxBuild::default();
        // `finish` is the one-multiply avalanche of the state
        // (see `finish`), not the raw state and not a bare
        // xor-fold: empty input finishes the avalanched `SEED`,
        // and `0u64` finishes the avalanched `(SEED.rotate_left(5)
        // * SEED) ^ fold64(SEED) ^ SEED.rotate_left(32) ^ SEED`.
        // Any change to the recurrence -- including putting the
        // fold back in series inside the product, folding the
        // word without `prev`, or dropping `fold64`'s input fold
        // -- or dropping the finish multiply (which
        // re-rigidifies the low bucket and slot bits, see the
        // differential tests below) breaks these.
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, ()),
            0x29f7_efd9_8e1b_c2c6
        );
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, 0u64),
            0x5815_e75a_288d_afe7
        );
        // A non-zero word too: the empty/`0u64` pins above cannot
        // see a word-only term (the removed rotated word feed-back
        // was 0 there), so this pin is what makes re-adding one --
        // or any other recurrence change -- a deliberate act.
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, 1u64),
            0x428a_368e_d4de_1474
        );
        let mut raw = FxHasher::default();
        raw.write_u64(0);
        let mixed = raw.hash.wrapping_mul(0xd6e8_feb8_6659_fd93);
        assert_eq!(raw.finish(), mixed ^ (mixed >> 32));
        assert_ne!(raw.finish() >> 32, raw.hash >> 32);
        // Sequential single-integer keys must spread in both the low
        // bucket bits and the top control bits, not cluster.
        let mut low = std::collections::HashSet::new();
        let mut high = std::collections::HashSet::new();
        for x in 0..64u64 {
            let h = std::hash::BuildHasher::hash_one(&build, x);
            low.insert(h & 63);
            high.insert(h >> 58);
        }
        assert!(low.len() > 32, "low bits vary: {}", low.len());
        assert!(high.len() > 32, "high bits vary: {}", high.len());
        // A one-bit input change flips roughly half the output bits.
        let a = std::hash::BuildHasher::hash_one(&build, 0u64);
        let b = std::hash::BuildHasher::hash_one(&build, 1u64);
        let flipped = (a ^ b).count_ones();
        assert!((16..=48).contains(&flipped), "avalanche: {flipped} bits");
    }

    #[test]
    fn last_field_tag_does_not_fix_low_bucket_bits() {
        // Differential, not distribution: with the raw state as
        // `finish`, `(x, 0)` and `(x, 1)` shared their low three
        // bits and differed in bit 3 for *every* `x` (the step
        // multiply's low bits move in lockstep when only the last
        // word changes), so in a small table every tagged pair --
        // `(i32, i32, bool)` staged-cache rows, `(i32, i32, u8)`
        // structure heights -- collided in exactly the same
        // bucket, and in a larger one the pairs stayed rigidly
        // eight apart modulo 16. The high-half fold in `finish`
        // must make both statistics look random: about 1/8 of
        // pairs share a bucket modulo 8 and about half flip bit 3.
        // Bounds are many standard deviations wide; the old
        // behaviour (4096/4096 and 4096/4096) is nowhere near them.
        let build = FxBuild::default();
        let mut same_mod_8 = 0usize;
        let mut bit3_flips = 0usize;
        for x in 0..4096u64 {
            let a = std::hash::BuildHasher::hash_one(&build, (x, 0u64));
            let b = std::hash::BuildHasher::hash_one(&build, (x, 1u64));
            same_mod_8 += usize::from(a & 7 == b & 7);
            bit3_flips += usize::from((a ^ b) >> 3 & 1 == 1);
        }
        assert!(
            (384..=640).contains(&same_mod_8),
            "tagged pairs share low bucket: {same_mod_8}/4096"
        );
        assert!(
            (1792..=2304).contains(&bit3_flips),
            "bit 3 flips rigidly: {bit3_flips}/4096"
        );
        // The live tagged shape itself: only the `bool` differs.
        let mut same_mod_8 = 0usize;
        for x in -64..64i32 {
            for z in -64..64i32 {
                let a = std::hash::BuildHasher::hash_one(&build, (x, z, false));
                let b = std::hash::BuildHasher::hash_one(&build, (x, z, true));
                same_mod_8 += usize::from(a & 7 == b & 7);
            }
        }
        assert!(
            (1792..=2304).contains(&same_mod_8),
            "bool-tagged rows share low bucket: {same_mod_8}/16384"
        );
    }

    #[test]
    fn recurrence_is_not_affine() {
        // Under the old `(hash + word) * SEED` recurrence these pairs
        // collided exactly for every `a`/`b`, because the extra `+1` in
        // the first field was cancelled by `-SEED` in the second. The
        // rotate-xor step must break that closed-form family, including
        // in a longer composite key.
        let build = FxBuild::default();
        for (a, b) in [(5u64, 7u64), (0, 0), (u64::MAX, 12345), (1 << 40, 99)] {
            let plain = std::hash::BuildHasher::hash_one(&build, (a, b));
            let shifted =
                std::hash::BuildHasher::hash_one(&build, (a.wrapping_add(1), b.wrapping_sub(SEED)));
            assert_ne!(plain, shifted, "affine collision for ({a}, {b})");
            let triple = std::hash::BuildHasher::hash_one(&build, (a, b, 3u64));
            let triple_shifted = std::hash::BuildHasher::hash_one(
                &build,
                (a.wrapping_add(1), b.wrapping_sub(SEED), 3u64),
            );
            assert_ne!(triple, triple_shifted, "affine collision in triple");
        }
    }

    #[test]
    fn cancellation_word_does_not_erase_history() {
        // A word equal to `state.rotate_left(5)` used to zero the
        // state, erasing every earlier field: `(a, reset, c)` hashed
        // identically for every `a`, and a crafted 8-byte word did the
        // same inside a byte-string key (the registry's saved-states
        // map keys by `Tag`, whose `ByteArray` payload is exactly such
        // a byte string). The xor-back of the previous state must keep
        // the prefix visible in both shapes.
        let build = FxBuild::default();
        let mut seen = std::collections::HashSet::new();
        for a in [1u64, 2, 3, 12345] {
            let mut prefix = FxHasher::default();
            prefix.write_u64(a);
            let reset = prefix.hash.rotate_left(5);
            let triple = std::hash::BuildHasher::hash_one(&build, (a, reset, 7u64));
            assert!(seen.insert(triple), "prefix {a} erased by reset word");
            assert_ne!(
                triple,
                std::hash::BuildHasher::hash_one(&build, (a, 7u64)),
                "reset word deleted itself for prefix {a}"
            );
        }
        // Same attack through `write`: one prefix word, the
        // cancellation word, then a shared suffix word stepped
        // as the exact-final word. Payload words step with
        // rotation 17
        // (domain separation), so the cancellation word for this
        // path is `rotate_left(17)` of the byte-stepped prefix
        // state.
        let mut seen = std::collections::HashSet::new();
        for first in [0x1111_1111_1111_1111u64, 0x2222_2222_2222_2222] {
            let mut prefix = FxHasher::default();
            prefix.add_bytes_word(first);
            let reset = prefix.hash.rotate_left(17);
            let mut bytes = Vec::new();
            bytes.extend_from_slice(&first.to_le_bytes());
            bytes.extend_from_slice(&reset.to_le_bytes());
            bytes.extend_from_slice(&7u64.to_le_bytes());
            let mut hasher = FxHasher::default();
            hasher.write(&bytes);
            assert!(
                seen.insert(hasher.finish()),
                "byte prefix {first:#x} erased by reset word"
            );
        }
    }

    #[test]
    fn forcing_word_does_not_erase_history() {
        // `SEED` is odd, hence invertible modulo 2^64, so without a
        // non-linear word term in `add` (the fold term now; a
        // rotated word feed-back before it) one crafted word forced
        // the state onto any chosen target whatever the prefix was:
        // `(a, force, c)` hashed identically for every `a`. The word
        // computed that way must now land nowhere near the target and
        // must keep the prefixes distinct.
        let build = FxBuild::default();
        let mut inv = 1u64;
        for _ in 0..6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(SEED.wrapping_mul(inv)));
        }
        assert_eq!(SEED.wrapping_mul(inv), 1);
        let mut seen = std::collections::HashSet::new();
        for a in [1u64, 2, 3, 12345] {
            let mut prefix = FxHasher::default();
            prefix.write_u64(a);
            let state = prefix.hash;
            // The word that forced the old recurrence onto target 0.
            let force = state.rotate_left(5) ^ state.rotate_left(32).wrapping_mul(inv);
            let mut forced = prefix;
            forced.write_u64(force);
            assert_ne!(forced.hash, 0, "prefix {a} forced onto zero state");
            let triple = std::hash::BuildHasher::hash_one(&build, (a, force, 7u64));
            assert!(seen.insert(triple), "prefix {a} erased by forcing word");
        }
    }

    #[test]
    fn bit_serial_forcing_word_no_longer_collides() {
        // With the raw word inside the multiply, the forcing
        // equation was triangular bit by bit, and a ~2^27 search
        // found this word: after prefix `1` it landed exactly on
        // prefix `999`'s state, so `(1, word, 7)` hashed identically
        // to `(999, 7)` -- one crafted 8-byte word (a `Tag::ByteArray`
        // payload, a packed id field) erased the prefix. The
        // parallel fold term must keep the prefixes apart.
        let build = FxBuild::default();
        let word = 0x6df0_1e05_9caf_5112u64;
        let mut after_one = FxHasher::default();
        after_one.write_u64(1);
        after_one.write_u64(word);
        let mut after_999 = FxHasher::default();
        after_999.write_u64(999);
        assert_ne!(after_one.hash, after_999.hash);
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, (1u64, word, 7u64)),
            std::hash::BuildHasher::hash_one(&build, (999u64, 7u64))
        );
    }

    #[test]
    fn byte_strings_differ_by_trailing_zeros_and_word_boundary() {
        // `write` marker-encodes the length in the final tail word, so
        // strings differing only in trailing zero bytes -- including
        // across the 8-byte word boundary -- must not collide, and the
        // empty string must differ from a single zero byte.
        let build = FxBuild::default();
        let cases: [&[u8]; 10] = [
            b"",
            b"\0",
            b"\0\0",
            b"a",
            b"a\0",
            b"abcdefgh",
            b"abcdefghi",
            b"abcdefgh\0",
            b"\0\0\0\0\0\0\0\0",
            b"\0\0\0\0\0\0\0\0\0",
        ];
        let mut seen = std::collections::HashSet::new();
        for case in cases {
            let mut hasher = FxHasher::default();
            hasher.write(case);
            assert!(seen.insert(hasher.finish()), "collision for {case:?}");
        }
        // Field boundaries in composite string keys stay visible, and a
        // byte slice does not hash as the same text key.
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, ("ab", "c")),
            std::hash::BuildHasher::hash_one(&build, ("a", "bc"))
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, &b"ab"[..]),
            std::hash::BuildHasher::hash_one(&build, "ab")
        );
    }

    #[test]
    fn byte_writes_are_domain_separated_from_integer_words() {
        // `write` used to step its length and payload words through
        // the same `add` as integer fields, so a byte write was
        // word-for-word identical to integer fields spelling it:
        // `write(b"")` hashed exactly as `0u64`, and
        // `write(b"abcdefgh")` exactly as `(8u64, word)`. In a
        // composite key mixing a byte-string field with integer
        // fields that is an exact collision by construction. Byte
        // words now step with different rotations, so none of
        // these spellings may coincide -- including the `str` form
        // (byte write plus 0xff terminator) and the byte-slice form
        // (length prefix plus byte write) beside a trailing field.
        let build = FxBuild::default();
        let word = u64::from_le_bytes(*b"abcdefgh");
        let mut empty = FxHasher::default();
        empty.write(b"");
        assert_ne!(
            empty.finish(),
            std::hash::BuildHasher::hash_one(&build, 0u64)
        );
        let mut short = FxHasher::default();
        short.write(b"a");
        assert_ne!(
            short.finish(),
            std::hash::BuildHasher::hash_one(&build, (1u64, 97u64))
        );
        let mut full = FxHasher::default();
        full.write(b"abcdefgh");
        assert_ne!(
            full.finish(),
            std::hash::BuildHasher::hash_one(&build, (8u64, word))
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, "abcdefgh"),
            std::hash::BuildHasher::hash_one(&build, (8u64, word, 0xffu64))
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, &b"abcdefgh"[..]),
            std::hash::BuildHasher::hash_one(&build, (8u64, 8u64, word))
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, ("abcdefgh", 7u64)),
            std::hash::BuildHasher::hash_one(&build, (8u64, word, 0xffu64, 7u64))
        );
    }

    #[test]
    fn str_hash_is_marker_encoded_write_plus_terminator() {
        // `write_str` cannot be overridden on this toolchain (unstable
        // `hasher_prefixfree_extras`), so `str` hashing is the std
        // default: `write(bytes)` (length marker-encoded) followed by a
        // 0xff terminator via `write_u8`. String keys must still differ
        // from byte-slice keys and keep field boundaries in composite
        // keys.
        let build = FxBuild::default();
        let mut manual = FxHasher::default();
        manual.write(b"minecraft:stone");
        manual.write_u8(0xff);
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, "minecraft:stone"),
            manual.finish()
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, "ab"),
            std::hash::BuildHasher::hash_one(&build, &b"ab"[..])
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, ("ab", "c")),
            std::hash::BuildHasher::hash_one(&build, ("a", "bc"))
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, ""),
            std::hash::BuildHasher::hash_one(&build, "\0")
        );
    }

    #[test]
    fn integer_widths_hash_by_bit_pattern() {
        // Documented contract of the integer specialisations: a signed
        // value hashes as the zero-extended bit pattern of its unsigned
        // counterpart of the same width, and both u128 halves are fed
        // in order (swapping them changes the hash).
        let build = FxBuild::default();
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, -1i8),
            std::hash::BuildHasher::hash_one(&build, u8::MAX)
        );
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, -1i32),
            std::hash::BuildHasher::hash_one(&build, u32::MAX)
        );
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, -1i64),
            std::hash::BuildHasher::hash_one(&build, u64::MAX)
        );
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, -1i128),
            std::hash::BuildHasher::hash_one(&build, u128::MAX)
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, (1u128 << 64) | 2),
            std::hash::BuildHasher::hash_one(&build, (2u128 << 64) | 1)
        );
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, 1u128),
            std::hash::BuildHasher::hash_one(&build, 1u128 << 64)
        );
    }

    #[test]
    fn residency_and_tagged_key_shapes_stay_distinct() {
        // Remaining live key shapes: residency rows keyed by
        // `NonZeroU32` and by level UUID `(DimensionKey, [i32; 4])`
        // (a `&'static str` dimension plus four signed words), the
        // worldgen staged cache's `(i32, i32, bool)` and structure
        // heights' `(i32, i32, u8)` tagged tuples, and stack_memo's
        // direct `FxHasher` slot pick `(finish() >> 32) % 128`.
        use std::num::NonZeroU32;
        let build = FxBuild::default();
        let mut rows: FxHashMap<NonZeroU32, i32> = FxHashMap::default();
        for id in 1..=256u32 {
            rows.insert(NonZeroU32::new(id).unwrap(), id as i32);
        }
        assert_eq!(rows.len(), 256);
        assert_eq!(rows[&NonZeroU32::new(256).unwrap()], 256);
        // `NonZeroU32` hashes as its inner `u32` (std delegates), so
        // residency ids share the entity-id hash path, not a driftable
        // second one.
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, NonZeroU32::new(1).unwrap()),
            std::hash::BuildHasher::hash_one(&build, 1u32)
        );
        let uuids = [
            ("minecraft:overworld", [0, 0, 0, 0]),
            ("minecraft:the_nether", [0, 0, 0, 0]),
            ("minecraft:overworld", [1, 0, 0, 0]),
            ("minecraft:overworld", [0, 0, 0, -1]),
        ];
        let mut seen = std::collections::HashSet::new();
        let mut residents: FxHashMap<(&'static str, [i32; 4]), i32> = FxHashMap::default();
        for (index, uuid) in uuids.iter().enumerate() {
            assert!(
                seen.insert(std::hash::BuildHasher::hash_one(&build, uuid)),
                "level uuid {uuid:?} collides"
            );
            residents.insert(*uuid, index as i32);
        }
        assert_eq!(residents[&uuids[3]], 3);
        // The tag field alone must separate otherwise-identical
        // coordinates, in both its `bool` and `u8` forms.
        assert_ne!(
            std::hash::BuildHasher::hash_one(&build, (3, -4, false)),
            std::hash::BuildHasher::hash_one(&build, (3, -4, true))
        );
        let mut heights: FxHashMap<(i32, i32, u8), i32> = FxHashMap::default();
        heights.insert((3, -4, 0), 10);
        heights.insert((3, -4, 1), 11);
        heights.insert((3, -4, 255), 12);
        assert_eq!(heights.len(), 3);
        assert_eq!(heights[&(3, -4, 255)], 12);
        // stack_memo buckets on bits 32..39 of `finish()`; sequential
        // ids must spread over its 128 slots, not pile into a few.
        let mut slots = std::collections::HashSet::new();
        for id in 0..512u32 {
            slots.insert((std::hash::BuildHasher::hash_one(&build, id) >> 32) % 128);
        }
        assert!(slots.len() > 100, "slot spread: {}", slots.len());
    }

    #[test]
    fn tag_variants_separate_despite_width_conflation() {
        // The integer specialisations deliberately conflate widths:
        // the same numeric value hashes alike as any integer width
        // (and `bool`/`char` ride the `u8`/`u32` paths). That is
        // sound only because every live key type fixes its field
        // types, and enum keys -- above all the registry saved-state
        // cache's `Tag` -- feed their discriminant first, so
        // same-payload variants of different widths stay apart.
        // Pin both halves: if a future change made widths distinct
        // or dropped the discriminant separation, saved-state
        // lookups would silently split or merge.
        use crate::nbt::{Compound, JavaString, Tag};
        let build = FxBuild::default();
        let one = std::hash::BuildHasher::hash_one(&build, 1u64);
        assert_eq!(std::hash::BuildHasher::hash_one(&build, 1u8), one);
        assert_eq!(std::hash::BuildHasher::hash_one(&build, 1u16), one);
        assert_eq!(std::hash::BuildHasher::hash_one(&build, 1u32), one);
        assert_eq!(std::hash::BuildHasher::hash_one(&build, 1usize), one);
        assert_eq!(std::hash::BuildHasher::hash_one(&build, true), one);
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, 'a'),
            std::hash::BuildHasher::hash_one(&build, 97u32)
        );
        let variants = [
            Tag::Byte(1),
            Tag::Short(1),
            Tag::Int(1),
            Tag::Long(1),
            Tag::Float(1),
            Tag::Double(1),
            Tag::ByteArray(vec![1]),
            Tag::IntArray(vec![1]),
            Tag::LongArray(vec![1]),
            Tag::List(vec![Tag::Int(1)]),
        ];
        let mut seen = std::collections::HashSet::new();
        let mut saved: FxHashMap<Tag, i32> = FxHashMap::default();
        for (index, tag) in variants.iter().enumerate() {
            assert!(
                seen.insert(std::hash::BuildHasher::hash_one(&build, tag)),
                "tag variant {tag:?} collides"
            );
            saved.insert(tag.clone(), index as i32);
        }
        assert_eq!(saved.len(), variants.len());
        assert_eq!(saved[&Tag::Int(1)], 2);
        // `Compound` is a `BTreeMap`, so insertion order must not
        // change a compound tag's hash (the saved-state cache keys
        // by whole tags, compounds included).
        let mut first = Compound::new();
        first.insert(JavaString::from("a"), Tag::Int(1));
        first.insert(JavaString::from("b"), Tag::Byte(2));
        let mut second = Compound::new();
        second.insert(JavaString::from("b"), Tag::Byte(2));
        second.insert(JavaString::from("a"), Tag::Int(1));
        assert_eq!(
            std::hash::BuildHasher::hash_one(&build, Tag::Compound(first)),
            std::hash::BuildHasher::hash_one(&build, Tag::Compound(second))
        );
    }

    #[test]
    fn split_byte_writes_keep_field_boundaries() {
        // Manually hashed composite keys (e.g. stack_memo feeding a
        // name beside other fields through `FxHasher` directly) rely
        // on each `write` being self-delimiting: its final-rotation
        // marker step must keep a split across calls -- including at the 8-byte word
        // boundary -- and an intervening empty write visible, rather
        // than hashing as the concatenated bytes.
        let cases: [&[&[u8]]; 9] = [
            &[b"abcdefghi"],
            &[b"abcdefgh", b"i"],
            &[b"abcdefg", b"hi"],
            &[b"ab", b"c"],
            &[b"a", b"bc"],
            &[b"abc"],
            &[b"ab", b"", b"c"],
            &[b"", b"abc"],
            &[b"abc", b""],
        ];
        let mut seen = std::collections::HashSet::new();
        for parts in cases {
            let mut hasher = FxHasher::default();
            for part in parts {
                hasher.write(part);
            }
            assert!(seen.insert(hasher.finish()), "split {parts:?} collides");
        }
        // `finish` takes `&self`: it must neither consume nor perturb
        // the state, so finishing mid-stream and then continuing
        // equals the uninterrupted hash (stack_memo-style callers may
        // peek at a slot before feeding more fields).
        let mut peeked = FxHasher::default();
        peeked.write(b"minecraft:stone");
        assert_eq!(peeked.finish(), peeked.finish());
        peeked.write_u32(64);
        let mut direct = FxHasher::default();
        direct.write(b"minecraft:stone");
        direct.write_u32(64);
        assert_eq!(peeked.finish(), direct.finish());
    }

    #[test]
    fn strided_ids_spread_over_buckets() {
        // Power-of-two-strided ids (density-cell/palette-style ids
        // stepping by a page or a chunk row) must still spread over
        // the low bucket bits. A bare multiply-fold step clustered
        // badly here (its low bits see only the low input bits,
        // which a stride leaves constant); the parallel fold term
        // brings the varying high bits down (`>> 29`, not 32 --
        // see `fold64`). 4096 samples into
        // 1024 buckets expect ~1005 distinct buckets at random;
        // require near that, not the ~880-950 a clustered step
        // gives.
        let build = FxBuild::default();
        for stride in [16u64, 1024, 4096, 65536] {
            let mut low = std::collections::HashSet::new();
            for i in 0..4096u64 {
                low.insert(
                    std::hash::BuildHasher::hash_one(&build, i.wrapping_mul(stride)) & 1023,
                );
            }
            assert!(
                low.len() > 950,
                "stride {stride} clusters: {} distinct low buckets",
                low.len()
            );
        }
    }

    #[test]
    fn strided_byte_payloads_spread_over_buckets() {
        // The byte path (`write`, rotation 17) shares the fold
        // term with the integer path, so strided payloads -- a
        // `Tag::ByteArray`/name field whose varying bytes sit
        // above a power-of-two stride -- must spread over the
        // low bucket bits just as strided ids do. This is the
        // guard on the fold shift: at `>> 32` the finish fold
        // cancels the fold term in the low half (see `fold64`)
        // and this clusters like the integer case did.
        for stride in [16u64, 1024, 4096, 65536] {
            let mut low = std::collections::HashSet::new();
            for i in 0..4096u64 {
                let mut hasher = FxHasher::default();
                hasher.write(&i.wrapping_mul(stride).to_le_bytes());
                low.insert(hasher.finish() & 1023);
            }
            assert!(
                low.len() > 950,
                "byte stride {stride} clusters: {} distinct low buckets",
                low.len()
            );
        }
    }

    #[test]
    fn byte_write_steps_no_separate_length_word() {
        // Regression for the length-first `write`: every length
        // that is not a multiple of 8 paid a whole extra
        // `add_rotated` step (two multiplies) for a length word
        // whose information fits in the tail. The marker-encoded
        // form must step exactly the payload words plus one
        // final word -- 1 step for a short name, 2 for a 15-byte
        // name -- and non-empty exact multiples must pay no
        // bare-marker step either (their last word steps with
        // the exact-final rotation), while the final steps' own
        // rotations keep the repartition trap shut: `write(b"a")`
        // then `write(b"")` spells the same two word values as
        // the single 8-byte `write(b"a\x01\0\0\0\0\0\0")`, so
        // only the step types separate them.
        let mut short = FxHasher::default();
        short.write(b"stone");
        let mut short_manual = FxHasher::default();
        short_manual.add_bytes_final(u64::from_le_bytes(*b"stone\0\0\0") | (1u64 << 40));
        assert_eq!(short.hash, short_manual.hash);
        let mut name = FxHasher::default();
        name.write(b"minecraft:stone");
        let mut name_manual = FxHasher::default();
        name_manual.add_bytes_word(u64::from_le_bytes(*b"minecraf"));
        name_manual.add_bytes_final(u64::from_le_bytes(*b"t:stone\0") | (1u64 << 56));
        assert_eq!(name.hash, name_manual.hash);
        // The old length-first spelling must not come back.
        let mut old = FxHasher::default();
        old.add_bytes_word(15);
        old.add_bytes_word(u64::from_le_bytes(*b"minecraf"));
        old.add_bytes_word(u64::from_le_bytes(*b"t:stone\0"));
        assert_ne!(name.hash, old.hash);
        let mut split = FxHasher::default();
        split.write(b"a");
        split.write(b"");
        let mut joined = FxHasher::default();
        joined.write(b"a\x01\0\0\0\0\0\0");
        assert_ne!(split.finish(), joined.finish());
        // Exact multiples step their last word with the
        // exact-final rotation and pay no bare-marker step, so
        // an 8-byte payload is one step and a trailing zero word
        // is not invisible. The old bare-marker spelling must
        // not come back, and the marker-word traps stay shut:
        // a tail's marker word spelled as a full exact payload
        // (and the empty write's marker word likewise) is a
        // different step type, not the same write.
        let mut exact = FxHasher::default();
        exact.write(b"abcdefgh");
        let mut exact_manual = FxHasher::default();
        exact_manual.add_bytes_final_exact(u64::from_le_bytes(*b"abcdefgh"));
        assert_eq!(exact.hash, exact_manual.hash);
        let mut exact_old = FxHasher::default();
        exact_old.add_bytes_word(u64::from_le_bytes(*b"abcdefgh"));
        exact_old.add_bytes_final(1);
        assert_ne!(exact.hash, exact_old.hash);
        let mut longer = FxHasher::default();
        longer.write(b"abcdefgh\0\0\0\0\0\0\0\0");
        assert_ne!(exact.finish(), longer.finish());
        let mut tail = FxHasher::default();
        tail.write(b"a");
        let mut spelled = FxHasher::default();
        spelled.write(b"a\x01\0\0\0\0\0\0");
        assert_ne!(tail.finish(), spelled.finish());
        let mut empty = FxHasher::default();
        empty.write(b"");
        let mut empty_spelled = FxHasher::default();
        empty_spelled.write(b"\x01\0\0\0\0\0\0\0");
        assert_ne!(empty.finish(), empty_spelled.finish());
        // A 16-byte write is payload + exact-final, not two
        // 8-byte writes.
        let mut sixteen = FxHasher::default();
        sixteen.write(b"abcdefghijklmnop");
        let mut two_eights = FxHasher::default();
        two_eights.write(b"abcdefgh");
        two_eights.write(b"ijklmnop");
        assert_ne!(sixteen.finish(), two_eights.finish());
        // A 24-byte write (the top of the inline path) is two
        // payload words + exact-final, not three 8-byte writes.
        let mut twenty_four = FxHasher::default();
        twenty_four.write(b"minecraft:stone_stairs__");
        assert_eq!(b"minecraft:stone_stairs__".len(), 24);
        let mut twenty_four_manual = FxHasher::default();
        twenty_four_manual.add_bytes_word(u64::from_le_bytes(*b"minecraf"));
        twenty_four_manual.add_bytes_word(u64::from_le_bytes(*b"t:stone_"));
        twenty_four_manual.add_bytes_final_exact(u64::from_le_bytes(*b"stairs__"));
        assert_eq!(twenty_four.hash, twenty_four_manual.hash);
        let mut three_eights = FxHasher::default();
        three_eights.write(b"minecraf");
        three_eights.write(b"t:stone_");
        three_eights.write(b"stairs__");
        assert_ne!(twenty_four.finish(), three_eights.finish());
    }

    #[test]
    fn byte_write_tail_word_matches_marker_encoding_at_every_length() {
        // Regression for the overlapping-load tail construction
        // in `write`: for payloads of 9+ bytes with a remainder
        // the tail word now comes from the last 8 payload bytes
        // shifted right, instead of a variable-length copy into
        // a zeroed buffer (a `memcpy` call per write). The word
        // stepped must stay bit-for-bit the marker-encoded tail
        // at every length -- a wrong shift would silently change
        // hash values (splitting `String`/`&str` lookups from any
        // manually spelled equivalent) or smear previous-word
        // bytes into the tail. The manual form below builds the
        // tail byte by byte, independently of both constructions.
        // The range runs well past the 24-byte inline split, so
        // `write_long`'s multi-word loop, its overlapping tail
        // shift at every remainder, and its exact-multiple final
        // step (32/40/48/56/64 bytes) are pinned too, not just
        // the first long length: a long-path tail-shift slip at
        // 26+ bytes previously passed this test untouched.
        for len in 0..=64usize {
            let bytes: Vec<u8> = (0..len)
                .map(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
                .collect();
            let mut actual = FxHasher::default();
            actual.write(&bytes);
            let mut manual = FxHasher::default();
            let (words, rest) = bytes.as_chunks::<8>();
            if rest.is_empty() && !words.is_empty() {
                let (last, payload) = words.split_last().unwrap();
                for word in payload {
                    manual.add_bytes_word(u64::from_le_bytes(*word));
                }
                manual.add_bytes_final_exact(u64::from_le_bytes(*last));
            } else {
                for word in words {
                    manual.add_bytes_word(u64::from_le_bytes(*word));
                }
                let mut tail = 0u64;
                for (index, byte) in rest.iter().enumerate() {
                    tail |= u64::from(*byte) << (index * 8);
                }
                manual.add_bytes_final(tail | (1u64 << (rest.len() * 8)));
            }
            assert_eq!(actual.hash, manual.hash, "tail word at length {len}");
        }
    }

    #[test]
    fn short_byte_write_tail_word_matches_marker_encoding() {
        // Regression for the under-8-byte tail construction in
        // `write`: it used to `copy_from_slice` into a zeroed
        // buffer, which compiled to a `memcpy` call per short
        // write (the empty write included); it now matches the
        // exact length and builds the tail from fixed-size
        // loads. Each length is its own match arm, so pin every
        // one against the marker-encoded word spelled
        // independently here -- an off-by-one arm (a dropped or
        // shifted byte) would silently change hash values and
        // split short-name lookups from any manually spelled
        // equivalent. `0xff` bytes catch sign/shift slips, and
        // the trailing-zero cases catch a missing marker bit.
        let cases: [&[u8]; 10] = [
            b"",
            b"\xff",
            b"\xff\x00",
            b"abc",
            b"ab\xff\x00",
            b"stone",
            b"abcdef",
            b"abcdefg",
            b"\xff\xff\xff\xff\xff\xff\xff",
            b"a\0\0\0\0\0\0",
        ];
        let mut seen = std::collections::HashSet::new();
        for case in cases {
            assert!(case.len() < 8);
            let mut actual = FxHasher::default();
            actual.write(case);
            let mut tail = 0u64;
            for (index, byte) in case.iter().enumerate() {
                tail |= u64::from(*byte) << (index * 8);
            }
            let mut manual = FxHasher::default();
            manual.add_bytes_final(tail | (1u64 << (case.len() * 8)));
            assert_eq!(actual.hash, manual.hash, "short tail word for {case:?}");
            assert!(seen.insert(actual.finish()), "collision for {case:?}");
        }
    }

    #[test]
    fn small_byte_write_inline_path_matches_generic_steps_from_any_prefix() {
        // Regression for the <=24-byte inline path in `write`
        // (longer payloads take the cold `write_long` body): it
        // must step the identical (rotation, word) sequence as
        // the generic body from any running state, not just from
        // the default state the tail-word tests start from -- a
        // fast path that reseeded, dropped the prefix, or
        // mis-shifted its overlapping tail load would split
        // composite keys (a name beside packed ids) from their
        // manually spelled equivalents while still passing
        // from-default checks. Lengths 0..=64 straddle the
        // split, so the 24/25 boundary itself is pinned too,
        // and the cold `write_long` body is pinned from a
        // non-default prefix at every remainder and exact
        // multiple up to 64 bytes, not only at 25.
        for len in 0..=64usize {
            let bytes: Vec<u8> = (0..len)
                .map(|i| (i as u8).wrapping_mul(41).wrapping_add(7))
                .collect();
            let mut actual = FxHasher::default();
            actual.write_u64(0x1234_5678_9abc_def0);
            actual.write(&bytes);
            let mut manual = FxHasher::default();
            manual.write_u64(0x1234_5678_9abc_def0);
            let (words, rest) = bytes.as_chunks::<8>();
            if rest.is_empty() && !words.is_empty() {
                let (last, payload) = words.split_last().unwrap();
                for word in payload {
                    manual.add_bytes_word(u64::from_le_bytes(*word));
                }
                manual.add_bytes_final_exact(u64::from_le_bytes(*last));
            } else {
                for word in words {
                    manual.add_bytes_word(u64::from_le_bytes(*word));
                }
                let mut tail = 0u64;
                for (index, byte) in rest.iter().enumerate() {
                    tail |= u64::from(*byte) << (index * 8);
                }
                manual.add_bytes_final(tail | (1u64 << (rest.len() * 8)));
            }
            assert_eq!(actual.hash, manual.hash, "inline write at length {len}");
        }
    }

    #[test]
    fn write_long_contract_matches_write_above_inline_split() {
        // `write_long` is private and its sole caller routes only
        // payloads over 24 bytes to it, so the body no longer
        // carries the under-8-byte tail arms that could never
        // execute there. Pin the contract directly, not only
        // through `write`: at every length above the split --
        // every remainder and the exact multiples 32/40/48/56/64
        // -- and from a non-default prefix, stepping through
        // `write_long` must land on exactly the state `write`
        // reaches, so specializing the body cannot drift the
        // stepped (rotation, word) sequence or the tail shift.
        for len in 25..=64usize {
            let bytes: Vec<u8> = (0..len)
                .map(|i| (i as u8).wrapping_mul(53).wrapping_add(3))
                .collect();
            let mut via_long = FxHasher::default();
            via_long.write_u64(0x0bad_5eed_0bad_5eed);
            via_long.write_long(&bytes);
            let mut via_write = FxHasher::default();
            via_write.write_u64(0x0bad_5eed_0bad_5eed);
            via_write.write(&bytes);
            assert_eq!(via_long.hash, via_write.hash, "write_long at length {len}");
            assert_eq!(via_long.finish(), via_write.finish());
        }
    }

    #[test]
    fn high_bit_tag_does_not_fix_low_bucket_bits() {
        // Regression: the fold product's low bits used to see
        // only the low bits of `word ^ prev`, and `finish`'s
        // `>> 32` fold could not rescue them, so a last field
        // differing only in a high bit -- a packed id's tag bit,
        // the last byte of an exact-multiple byte write -- left
        // the low bucket bits almost fixed: `(x, 0)` and
        // `(x, 1 << 55)` shared a bucket modulo 8 for 930/1024
        // `x` (expectation 128), so such tagged pairs piled into
        // the same small-table bucket. `fold64`'s input fold
        // plus `finish`'s multiply avalanche must make every high-bit
        // tag look random. Bounds are many standard deviations
        // wide; the old behaviour (~3720/4096 at bit 55) is
        // nowhere near them.
        let build = FxBuild::default();
        for bit in [32u32, 40, 43, 46, 48, 55, 56, 63] {
            let mut same_mod_8 = 0usize;
            for x in 0..4096u64 {
                let a = std::hash::BuildHasher::hash_one(&build, (x, 0u64));
                let b = std::hash::BuildHasher::hash_one(&build, (x, 1u64 << bit));
                same_mod_8 += usize::from(a & 7 == b & 7);
            }
            assert!(
                (256..=768).contains(&same_mod_8),
                "bit {bit} tag shares low bucket: {same_mod_8}/4096"
            );
        }
        // The byte-write form: only the last byte of an 8-byte
        // payload differs (the exact-final step).
        let mut same_mod_8 = 0usize;
        for x in 0..4096u64 {
            let mut low = [0u8; 8];
            low[..7].copy_from_slice(&x.to_le_bytes()[..7]);
            let mut high = low;
            high[7] = 1;
            let mut ha = FxHasher::default();
            ha.write(&low);
            let mut hb = FxHasher::default();
            hb.write(&high);
            same_mod_8 += usize::from(ha.finish() & 7 == hb.finish() & 7);
        }
        assert!(
            (256..=768).contains(&same_mod_8),
            "last-byte tag shares low bucket: {same_mod_8}/4096"
        );
    }

    #[test]
    fn slot_bits_do_not_cluster_on_high_bit_tag() {
        // Regression for the xor-fold finish: it decorrelated
        // the low bucket bits but left the middle bits rigid,
        // and stack_memo picks its 128 slots from exactly those
        // bits, `(finish() >> 32) % 128`. A last field differing
        // only in bit 62 shared a slot for 7136/65536 prefixes
        // (expectation 512), bit 63 for 3436/65536, and bits
        // 37..=61 for almost none, so tagged pairs either piled
        // into one slot or were rigidly separated. The finish
        // multiply must put slot sharing at expectation for
        // every tag bit, low bits included. Bounds are many
        // standard deviations wide (expectation 32, sd ~5.6);
        // the old behaviour (~446 and ~215 per 4096 at bits 62
        // and 63, ~0 at bits 37..=61) is nowhere near them.
        let build = FxBuild::default();
        for bit in [0u32, 4, 12, 28, 32, 48, 55, 61, 62, 63] {
            let mut same_slot = 0usize;
            for x in 0..4096u64 {
                let a = std::hash::BuildHasher::hash_one(&build, (x, 0u64));
                let b = std::hash::BuildHasher::hash_one(&build, (x, 1u64 << bit));
                same_slot += usize::from((a >> 32) % 128 == (b >> 32) % 128);
            }
            assert!(
                (8..=72).contains(&same_slot),
                "bit {bit} tag shares slot: {same_slot}/4096"
            );
        }
        // The underlying avalanche defect in one pair: flipping
        // input bit 58 flipped output bit 35 for 98.7% of
        // prefixes under the xor-fold finish.
        let mut flips = 0usize;
        for x in 0..4096u64 {
            let v = x.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let a = std::hash::BuildHasher::hash_one(&build, v);
            let b = std::hash::BuildHasher::hash_one(&build, v ^ (1u64 << 58));
            flips += usize::from((a ^ b) >> 35 & 1 == 1);
        }
        assert!(
            (1433..=2662).contains(&flips),
            "bit 58 -> 35 flips rigidly: {flips}/4096"
        );
    }

    #[test]
    fn zeroing_word_keeps_complementary_prefixes_apart() {
        // Regression for dropping the rotated word feed-back from
        // `add_rotated` (the fold term superseded it; see there):
        // the anti-erasure property must survive on the xor-back
        // plus fold alone, at scale and in the sharpest case.
        // Complementary prefix states `p`/`!p` fed their own
        // zeroing words `rot(p)`/`rot(!p)` produce the same fold
        // input (`rot(p) ^ p == rot(!p) ^ !p`) and the same zero
        // product, so only the `prev.rotate_left(32)` xor-back
        // separates them; without it every pair below would
        // collide exactly once the suffix matched. The plain
        // zeroing word over many ordinary prefixes must likewise
        // keep every prefix distinct.
        let mut seen = std::collections::HashSet::new();
        for a in 0..4096u64 {
            let mut hasher = FxHasher::default();
            hasher.write_u64(a);
            let reset = hasher.hash.rotate_left(5);
            hasher.write_u64(reset);
            hasher.write_u64(7);
            assert!(seen.insert(hasher.finish()), "prefix {a} erased");
        }
        for p in [0u64, 1, SEED, 0x1234_5678_9abc_def0, u64::MAX - 1] {
            let mut plain = FxHasher { hash: p };
            plain.write_u64(p.rotate_left(5));
            plain.write_u64(7);
            let mut complement = FxHasher { hash: !p };
            complement.write_u64((!p).rotate_left(5));
            complement.write_u64(7);
            assert_ne!(
                plain.finish(),
                complement.finish(),
                "complementary prefixes {p:#x}/!p merged by zeroing word"
            );
        }
    }

    #[test]
    fn zero_state_is_not_absorbing() {
        // However a zero state is reached, a following zero word
        // must not leave it at zero (that made trailing zero fields
        // invisible and collapsed keys onto a shared suffix); the
        // constant xor in `add_rotated` moves it back to `SEED`,
        // and zero fields after it perturb the hash again.
        let mut hasher = FxHasher { hash: 0 };
        hasher.write_u64(0);
        assert_eq!(hasher.hash, SEED);
        let mut one_zero = FxHasher { hash: 0 };
        one_zero.write_u64(0);
        one_zero.write_u64(5);
        let mut two_zero = FxHasher { hash: 0 };
        two_zero.write_u64(0);
        two_zero.write_u64(0);
        two_zero.write_u64(5);
        assert_ne!(one_zero.finish(), two_zero.finish());
    }
}
