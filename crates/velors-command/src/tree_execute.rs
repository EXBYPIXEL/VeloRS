//! The `/execute` tree (ExecuteCommand): modifiers redirect back to
//! `execute`, `run` to the root; conditions both execute (as a test) and
//! continue the chain; `store` redirects with a result callback.
//!
//! Bedrock wiring: `src/commands.rs` (`cmd_execute`) classifies every
//! `/execute` subcommand and `if`/`unless` condition through
//! [`classify_subcommand`]/[`classify_condition`] below, which derive
//! the Java word sets from this registered tree (not a second hardcoded
//! list) and intersect them with the Bedrock-supported subset. That
//! classification decides the production error/output for Java-only
//! (`store`/`summon`/`on`, `if data|function|items|loaded|
//! slots|stopwatch`, `positioned over <heightmap>`, `on <relation>`)
//! and unknown words, and [`bedrock_subcommands`]/
//! [`bedrock_conditions`]/[`heightmaps`]/[`relations`] supply the
//! supported-word lists in usage messages. The second-level modifier
//! forms the Bedrock engine branches on — `positioned as|over`, `rotated as`, `facing entity`
//! ([`is_positioned_as`]/[`is_positioned_over`]/[`is_rotated_as`]/
//! [`is_facing_entity`]) and the `if blocks … masked` scan
//! semantics ([`is_blocks_masked`]) — are likewise classified
//! here from the tree, so the engine keeps no duplicate literal
//! comparisons (or Unicode lowercasing) for them. The second-level word
//! sets the Bedrock engine validates inside a condition —
//! `if blocks … <all|masked>` ([`is_blocks_mode`]/[`blocks_modes`])
//! and `if score … <operator>` ([`is_score_comparison`]/
//! [`is_score_matches`]/[`score_comparison_holds`]/
//! [`score_operators`]) — are likewise read from this tree, so the
//! engine keeps no duplicate mode/operator list or operator
//! match (and no catch-all arm guessing a new operator is `>=`). (`if predicate` also classifies Java-only here, but the
//! engine intercepts it first to decode the predicate through the
//! codec owner and report that more specific error.) Execution
//! contexts themselves still run in the Bedrock engine; no PASS
//! claim is made here — build/tests on a snapshot,
//! supervisor confirmation and phone verification decide that.
use super::{
    Dispatcher,
    args::{ArgType, Resource},
    vanilla::{ENTITIES, ENTITY, GAMEMASTERS},
};

/// HeightmapTypeArgument: the types kept after world generation.
const HEIGHTMAPS: &[&str] = &[
    "world_surface",
    "ocean_floor",
    "motion_blocking",
    "motion_blocking_no_leaves",
];
const RELATIONS: [&str; 8] = [
    "owner",
    "leasher",
    "target",
    "attacker",
    "vehicle",
    "controller",
    "origin",
    "passengers",
];

/// The `/execute` subcommands Bedrock 1.19.50+ actually runs; every
/// other child of the registered `execute` node (`store`, `summon`,
/// `on`) is Java-only on this server. This subset is the Bedrock
/// harmonization data; the full word set comes from the tree itself
/// (see [`classify_subcommand`]), so a tree change cannot silently
/// diverge from a second hardcoded list in the Bedrock engine.
const BEDROCK_SUBCOMMANDS: &[&str] = &[
    "align",
    "anchored",
    "as",
    "at",
    "facing",
    "if",
    "unless",
    "in",
    "positioned",
    "rotated",
    "run",
];

/// The `if`/`unless` conditions the Bedrock engine evaluates (the
/// Bedrock four plus Java `biome`/`dimension`, whose data the server
/// snapshot answers honestly). Every other child of the registered
/// `if` node (`data`, `function`, `items`, `loaded`, `predicate`,
/// `slots`, `stopwatch`) is Java-only here.
const BEDROCK_CONDITIONS: &[&str] = &[
    "entity",
    "block",
    "blocks",
    "score",
    "dimension",
    "biome",
];

/// The `if score` comparison operators whose semantics
/// [`score_comparison_holds`] knows, in registration order. The
/// index is the bit position in `TreeWords::score_comparison_mask`
/// (pinned by the tests); whether each is actually registered is
/// read from the tree, never assumed from this list.
const SCORE_COMPARISONS: [&str; 5] = ["<", "<=", "=", ">=", ">"];

/// The class bit of a packed classification entry (see
/// `TreeWords::subcommand_packed`): set iff the word is
/// [`ExecuteWord::Bedrock`], clear for `JavaOnly` (`Unknown`
/// words have no entry). [`pack_word`] stores a length of at
/// most 15 in bits 120–123, so bit 127 is always spare in a
/// packed key and can carry the class without colliding with
/// the word bytes or its length.
const PACKED_BEDROCK_BIT: u128 = 1 << 127;
/// A packed classification entry with its class bit removed:
/// the plain [`pack_word`] key, which is what the table is
/// sorted by and what `classify` searches for.
const PACKED_KEY_MASK: u128 = !PACKED_BEDROCK_BIT;

/// How a word in an `/execute` chain stands on this Bedrock server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecuteWord {
    /// In the tree and run by the Bedrock engine.
    Bedrock,
    /// In the Java tree but not run on Bedrock: an honest error,
    /// never a fake execution.
    JavaOnly,
    /// Not in the tree at all.
    Unknown,
}

/// Word sets read once from the registered tree: child literals of
/// the `execute` node, of its `if`/`unless` nodes (unioned, so a
/// condition registered under only one mode still classifies) and
/// of its `on` node, the `positioned over <heightmap>` enum
/// values, and the second-level `if blocks` scan modes and
/// `if score` operators. Deriving all of them from the tree
/// (instead of re-reading the registration constants at
/// classification time) means a tree change cannot leave the
/// Bedrock classification advertising words the tree no longer has.
struct TreeWords {
    subcommands: Vec<String>,
    conditions: Vec<String>,
    relations: Vec<String>,
    heightmaps: Vec<String>,
    blocks_modes: Vec<String>,
    score_operators: Vec<String>,
    positioned_forms: Vec<String>,
    rotated_forms: Vec<String>,
    facing_forms: Vec<String>,
    // Membership of the one specific word each second-level
    // predicate tests, precomputed from the sets above at init,
    // so re-scanning the word set on every call is never
    // repeated work; the flags keep the exact tree-derived
    // semantics (a word leaving the tree clears its flag) at
    // O(1) per call. Every predicate reader of these flags —
    // `is_blocks_masked` (once per scanned block in the
    // Bedrock engine, up to the 32768-block scan cap, per
    // context), `score_comparison_holds` (once per
    // holder/source pair), and the second-level form/`matches`/
    // comparison predicates (once per modifier/condition word)
    // — reads its flag/mask from `HOT_FLAGS` instead of a
    // field here, so none of them dereferences the `OnceLock`
    // per call; `blocks_masked` therefore has no field, and
    // the fields below are mirrored into `HOT_FLAGS` at init
    // (the tests pin the mirror, so the two cannot drift).
    positioned_as: bool,
    positioned_over: bool,
    rotated_as: bool,
    facing_entity: bool,
    score_matches: bool,
    /// Bit `i` set iff `SCORE_COMPARISONS[i]` is in
    /// `score_operators`.
    score_comparison_mask: u8,
    // The advertised Bedrock word lists (`BEDROCK_SUBCOMMANDS`/
    // `BEDROCK_CONDITIONS` intersected with the tree sets above),
    // filtered once at init. The getters used to re-run
    // `classify` for every advertised word on every call — each
    // classify linearly scans both the tree set and the Bedrock
    // list — so building one usage/error message repeated that
    // whole scan per word, although the result can never change
    // after init. The getters now clone these (one allocation,
    // as before, since the return type is `Vec`).
    bedrock_subcommands: Vec<&'static str>,
    bedrock_conditions: Vec<&'static str>,
    // Packed-key classification tables, built once at init
    // directly from the sets above and the Bedrock subset
    // constants: each word's ASCII-lowercased bytes (plus its
    // length) packed into one `u128` by [`pack_word`], sorted
    // by key, with its class in the key's spare top bit
    // ([`PACKED_BEDROCK_BIT`]). The class used to ride beside
    // the key in a `(u128, ExecuteWord)` tuple, which the
    // `u128`'s alignment pads to 32 bytes, so every scan
    // step strode over a dead half-entry and the table
    // occupied twice the cache footprint its keys need; one
    // `u128` per entry halves that stride, and the scan
    // masks the class bit off each entry it probes.
    // `classify` used to scan both the tree set and the
    // Bedrock list on every call (up to 14 + 11
    // case-insensitive comparisons per chain word, and
    // `is_bedrock_subcommand` runs on player tokens inside
    // the Bedrock engine); the packed table is contiguous
    // integers, so the input is packed once and answered
    // from the keys alone with no `String` deref at all.
    // No merged `(String, ExecuteWord)` table is
    // kept beside it: that cloned every tree word a second
    // time at init and retained the duplicates for the life of
    // the process, although only the over-long-word fallback
    // in `classify` ever read the strings — and it can read
    // the tree sets above, which keep registration order for
    // the advertised lists. A Bedrock-list word that leaves
    // the tree gets no packed entry, so it classifies
    // `Unknown` exactly as the two-scan version did instead
    // of drifting as a stale local list.
    subcommand_packed: Vec<u128>,
    condition_packed: Vec<u128>,
    // Start offset of each word-length group in the packed
    // tables above (index 16 is the table length; see
    // [`packed_len_offsets`]). The key's top nibble is the
    // word length and the table is sorted by masked key, so
    // the entries already sit grouped by length and
    // `classify` scans only the input length's group — at
    // most 5 entries today, and none for a length no tree
    // word has — instead of binary-searching all 13–14
    // entries through dependent midpoint probes per chain
    // word.
    subcommand_len_offsets: [usize; 17],
    condition_len_offsets: [usize; 17],
    // Packed keys (see above) over the remaining word sets the
    // public predicates test with a player token
    // (`is_heightmap`, `is_relation`, `is_blocks_mode`, and the
    // unknown-operator fallback of `is_score_comparison`).
    // Relation/blocks-mode/score-operator words all fit (up to
    // 10, 6 and 7 bytes); of the heightmaps, three fit (11–15
    // bytes) and only `motion_blocking_no_leaves` (25 bytes)
    // does not. That one word used to keep the whole set on a
    // length index plus a heap-`String` comparison per token,
    // although [`contains_word_packed`]'s over-long fallback
    // already answers it: a packable input cannot match it
    // (lengths differ) and an over-long input falls back to
    // the string scan, which finds it. The sets themselves
    // keep registration order for the advertised-list getters.
    heightmap_packed: Vec<u128>,
    relation_packed: Vec<u128>,
    blocks_mode_packed: Vec<u128>,
    score_operator_packed: Vec<u128>,
}

/// The flags the second-level predicates read, packed into
/// one atomic so a call is a single relaxed load instead of
/// a `OnceLock` acquire load plus a dependent dereference
/// into the heap `TreeWords` (and, with `#[inline]` on the
/// predicates, no cross-crate call at all): bit 0 is
/// `blocks_masked`, bits 1–5 are the `positioned_as`/
/// `positioned_over`/`rotated_as`/`facing_entity`/
/// `score_matches` fields, bits 8–12 are
/// `score_comparison_mask`, and bit 15 (`HOT_INIT`) marks
/// the value stored. The bits
/// are computed from the registered tree in `tree_words`'
/// initializer and stored there in one atomic store, so a
/// reader that sees `HOT_INIT` sees the final flags even if
/// the `OnceLock` itself has not finished publishing; a
/// reader that does not see it triggers `tree_words` first
/// (see [`hot_flags`]). Relaxed ordering is enough because
/// every bit travels in the same atomic value — there is no
/// second location whose visibility the flag would guard.
static HOT_FLAGS: std::sync::atomic::AtomicU16 =
    std::sync::atomic::AtomicU16::new(0);
const HOT_INIT: u16 = 1 << 15;
const HOT_BLOCKS_MASKED: u16 = 1 << 0;
const HOT_POSITIONED_AS: u16 = 1 << 1;
const HOT_POSITIONED_OVER: u16 = 1 << 2;
const HOT_ROTATED_AS: u16 = 1 << 3;
const HOT_FACING_ENTITY: u16 = 1 << 4;
const HOT_SCORE_MATCHES: u16 = 1 << 5;

/// [`HOT_FLAGS`], initializing the tree words (which store
/// the flags) on first use.
#[inline]
fn hot_flags() -> u16 {
    use std::sync::atomic::Ordering::Relaxed;
    let flags = HOT_FLAGS.load(Relaxed);
    if flags & HOT_INIT != 0 {
        flags
    } else {
        tree_words();
        HOT_FLAGS.load(Relaxed)
    }
}

fn tree_words() -> &'static TreeWords {
    static WORDS: std::sync::OnceLock<TreeWords> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        // No panic on the production path: classification runs on
        // player-supplied words, so a tree-shape change must degrade
        // to "unknown word" errors, never crash the server. The
        // shape itself is pinned by the tests below.
        let child = |d: &Dispatcher, parent: usize, name: &str| {
            d.nodes.get(parent).and_then(|node| {
                node.children
                    .iter()
                    .copied()
                    .find(|&c| d.nodes[c].name() == name)
            })
        };
        // Literal children only: an argument child of any of these
        // parents (today only the modifier nodes have one, e.g.
        // `positioned <pos>`) must never classify as an execute
        // word, or the Bedrock engine would accept the argument's
        // name (`pos`, `targets`, …) as a subcommand/condition/
        // mode/operator the tree does not actually register.
        let names = |d: &Dispatcher, parent: Option<usize>| match parent {
            Some(parent) => d.nodes[parent]
                .children
                .iter()
                .filter(|&&c| {
                    matches!(d.nodes[c].kind, super::NodeKind::Literal(_))
                })
                .map(|&c| d.nodes[c].name().to_owned())
                .collect::<Vec<_>>(),
            None => Vec::new(),
        };
        // Follow a literal/argument path from `start`; `None` (never
        // a panic) if any step is absent, as above.
        let path = |d: &Dispatcher, start: Option<usize>, steps: &[&str]| {
            let mut node = start;
            for step in steps {
                node = node.and_then(|node| child(d, node, step));
            }
            node
        };
        // Child names under the same path in both `if` and `unless`,
        // unioned first-seen like the condition set below.
        let unioned = |d: &Dispatcher, ex: Option<usize>, steps: &[&str]| {
            let mut words = Vec::new();
            for mode in ["if", "unless"] {
                let parent = path(d, ex, &[mode])
                    .and_then(|m| path(d, Some(m), steps));
                for word in names(d, parent) {
                    if !words.contains(&word) {
                        words.push(word);
                    }
                }
            }
            words
        };
        let ex = child(&d, 0, "execute");
        // `if` and `unless` register the same conditionals today,
        // but classification must not silently assume that: union
        // both modes' children (first-seen order, no duplicates),
        // so a condition added to either mode classifies instead
        // of reporting unknown while the tree accepts it.
        let mut conditions = names(&d, ex.and_then(|ex| child(&d, ex, "if")));
        for word in names(&d, ex.and_then(|ex| child(&d, ex, "unless"))) {
            if !conditions.contains(&word) {
                conditions.push(word);
            }
        }
        let on_node = ex.and_then(|ex| child(&d, ex, "on"));
        // The heightmap words live in the StrEnum argument type of
        // `positioned over <heightmap>`, not in child literals.
        let heightmaps = ex
            .and_then(|ex| child(&d, ex, "positioned"))
            .and_then(|p| child(&d, p, "over"))
            .and_then(|o| child(&d, o, "heightmap"))
            .and_then(|h| match &d.nodes[h].kind {
                super::NodeKind::Argument {
                    ty: ArgType::StrEnum(values, _),
                    ..
                } => Some(values.iter().map(|v| (*v).to_owned()).collect::<Vec<String>>()),
                _ => None,
            })
            .unwrap_or_default();
        // `if blocks <start> <end> <destination> <mode>`: the mode
        // literals hang under the destination argument.
        let blocks_modes = unioned(
            &d,
            ex,
            &["blocks", "start", "end", "destination"],
        );
        // Modifier form literals (`names` already excludes the
        // `<pos>`/`<rot>` argument children of these nodes).
        let positioned_forms =
            names(&d, ex.and_then(|ex| child(&d, ex, "positioned")));
        let rotated_forms =
            names(&d, ex.and_then(|ex| child(&d, ex, "rotated")));
        let facing_forms =
            names(&d, ex.and_then(|ex| child(&d, ex, "facing")));
        // `if score <target> <targetObjective> <operator> …`: the
        // comparison literals and `matches` hang under the
        // objective argument, in registration order.
        let score_operators =
            unioned(&d, ex, &["score", "target", "targetObjective"]);
        let mut score_comparison_mask = 0u8;
        for (bit, op) in SCORE_COMPARISONS.iter().enumerate() {
            if contains_word(&score_operators, op) {
                score_comparison_mask |= 1 << bit;
            }
        }
        // Flags before the sets move into the struct below.
        let blocks_masked = contains_word(&blocks_modes, "masked");
        let positioned_as = contains_word(&positioned_forms, "as");
        let positioned_over = contains_word(&positioned_forms, "over");
        let rotated_as = contains_word(&rotated_forms, "as");
        let facing_entity = contains_word(&facing_forms, "entity");
        let score_matches = contains_word(&score_operators, "matches");
        let subcommands = names(&d, ex);
        // A Bedrock-list word classifies `Bedrock` exactly when
        // it is still in the tree (see `classify`), so filtering
        // the constants by tree membership here is the same set
        // the getters used to recompute per call.
        let bedrock_subcommands = BEDROCK_SUBCOMMANDS
            .iter()
            .copied()
            .filter(|w| contains_word(&subcommands, w))
            .collect();
        let bedrock_conditions = BEDROCK_CONDITIONS
            .iter()
            .copied()
            .filter(|w| contains_word(&conditions, w))
            .collect();
        let subcommand_packed =
            packed_classes(&subcommands, BEDROCK_SUBCOMMANDS);
        let condition_packed =
            packed_classes(&conditions, BEDROCK_CONDITIONS);
        let subcommand_len_offsets =
            packed_len_offsets(&subcommand_packed);
        let condition_len_offsets =
            packed_len_offsets(&condition_packed);
        let relations = names(&d, on_node);
        let heightmap_packed = packed_words(&heightmaps);
        let relation_packed = packed_words(&relations);
        let blocks_mode_packed = packed_words(&blocks_modes);
        let score_operator_packed = packed_words(&score_operators);
        let words = TreeWords {
            subcommands,
            conditions,
            relations,
            heightmaps,
            blocks_modes,
            score_operators,
            positioned_forms,
            rotated_forms,
            facing_forms,
            positioned_as,
            positioned_over,
            rotated_as,
            facing_entity,
            score_matches,
            score_comparison_mask,
            bedrock_subcommands,
            bedrock_conditions,
            subcommand_packed,
            condition_packed,
            subcommand_len_offsets,
            condition_len_offsets,
            heightmap_packed,
            relation_packed,
            blocks_mode_packed,
            score_operator_packed,
        };
        // Publish the hot flags last, in one store: a reader
        // that sees `HOT_INIT` (see `hot_flags`) sees these
        // final tree-derived bits, never a half-built set.
        HOT_FLAGS.store(
            HOT_INIT
                | (blocks_masked as u16)
                | if positioned_as { HOT_POSITIONED_AS } else { 0 }
                | if positioned_over {
                    HOT_POSITIONED_OVER
                } else {
                    0
                }
                | if rotated_as { HOT_ROTATED_AS } else { 0 }
                | if facing_entity {
                    HOT_FACING_ENTITY
                } else {
                    0
                }
                | if score_matches { HOT_SCORE_MATCHES } else { 0 }
                | ((score_comparison_mask as u16) << 8),
            std::sync::atomic::Ordering::Relaxed,
        );
        words
    })
}

/// Whether `words` holds `word` as a command literal. Command
/// literals are ASCII; match ASCII-case-insensitively without
/// allocating (this runs per chain word on player input). Unicode
/// lowercasing would also fold lookalikes (e.g. 'İ') toward real
/// words, which vanilla literal matching never does.
fn contains_word(words: &[String], word: &str) -> bool {
    words.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// The class of a word already known to be in the tree:
/// `Bedrock` when the Bedrock subset also holds it, else
/// `JavaOnly`. The Bedrock subset must stay a subset of the
/// tree; a subset word absent from the tree is never asked
/// about here (the packed table holds no entry for it and
/// the fallback checks tree membership first), so it stops
/// being Bedrock-runnable instead of drifting as a stale
/// local list.
fn class_of(word: &str, bedrock: &[&str]) -> ExecuteWord {
    if bedrock.iter().any(|w| w.eq_ignore_ascii_case(word)) {
        ExecuteWord::Bedrock
    } else {
        ExecuteWord::JavaOnly
    }
}

/// Pack a word into one integer key: its ASCII-lowercased
/// bytes little-endian in the low 15 bytes, its byte length in
/// the top byte. Two words pack to the same key exactly when
/// `eq_ignore_ascii_case` holds between them (equal length,
/// bytes equal after ASCII lowercasing — non-ASCII bytes pass
/// through unchanged and must match exactly, as they do in
/// `eq_ignore_ascii_case`), so a packed-key scan answers
/// the same as comparing the strings, without dereferencing
/// them. `None` for a word over 15 bytes, which has no key;
/// callers fall back to the string scan for those, so a future
/// long tree word still classifies instead of vanishing.
#[inline]
fn pack_word(word: &str) -> Option<u128> {
    let bytes = word.as_bytes();
    if bytes.len() > 15 {
        return None;
    }
    // SWAR-lowercase both 8-byte halves at once instead of the
    // per-byte loop with a variable `u128` shift per byte this
    // used to run on every chain word. Clearing each byte's
    // high bit first (`y`) keeps the two additions from ever
    // carrying into the next byte: `y + 0x3f…` sets a byte's
    // high bit exactly when it is at least `A` (0x41), and
    // `y + 0x25…` exactly when it is past `Z` (0x5b), so the
    // AND of the first with the negation of the second — and
    // of the half itself, which excludes non-ASCII bytes
    // whose cleared form would otherwise alias a letter —
    // leaves a high bit on precisely the `A`–`Z` bytes.
    // Shifting that mask right by two gives the 0x20 case
    // offset per such byte, and adding it cannot carry
    // (`Z` + 0x20 stays in its byte). The zero padding past
    // the word is untouched, and the top byte stays zero for
    // the length below. The key is bit-for-bit the one the
    // loop built; the tests pin it against that loop over
    // every ASCII byte at every position of every packable
    // length. A word of at most 8 bytes — every subcommand
    // but `positioned`, most conditions, and most words the
    // packed predicates test — fits the low half alone, so
    // it takes an 8-byte path: no zeroing/copying a 16-byte
    // buffer, no `u128` load, and no high-half shift/or of a
    // fold that could only be zero padding. Only a 9–15-byte
    // word builds the full buffer and folds both halves.
    // The key is unchanged either way: the same low bytes,
    // zero above them, and the length in the top byte.
    let lower8 = |half: u64| {
        let y = half & 0x7f7f_7f7f_7f7f_7f7f;
        let upper = y.wrapping_add(0x3f3f_3f3f_3f3f_3f3f)
            & !y.wrapping_add(0x2525_2525_2525_2525)
            & 0x8080_8080_8080_8080
            & !half;
        half.wrapping_add(upper >> 2)
    };
    if bytes.len() <= 8 {
        let mut buf = [0u8; 8];
        buf[..bytes.len()].copy_from_slice(bytes);
        let lo = lower8(u64::from_le_bytes(buf));
        return Some((lo as u128) | ((bytes.len() as u128) << 120));
    }
    let mut buf = [0u8; 16];
    buf[..bytes.len()].copy_from_slice(bytes);
    let x = u128::from_le_bytes(buf);
    let lo = lower8(x as u64);
    let hi = lower8((x >> 64) as u64);
    Some(
        ((hi as u128) << 64)
            | (lo as u128)
            | ((bytes.len() as u128) << 120),
    )
}

/// The packed classification table for one word position:
/// one entry per packable tree word — its [`pack_word`] key
/// with [`PACKED_BEDROCK_BIT`] set iff [`class_of`] calls it
/// Bedrock — built directly from the tree set and the
/// Bedrock subset (no cloned word table in between), sorted
/// by the masked key. The sort is stable and duplicate keys
/// (tree words differing only in ASCII case) keep the first
/// in tree order, exactly the entry the old first-match
/// string scan returned; such duplicates always share a
/// class anyway, since [`class_of`] folds ASCII case the
/// same way. Dedup runs in place on the sorted table
/// instead of copying the survivors into a second
/// allocation at init.
fn packed_classes(tree: &[String], bedrock: &[&str]) -> Vec<u128> {
    let mut packed: Vec<u128> = tree
        .iter()
        .filter_map(|word| {
            pack_word(word).map(|key| {
                if class_of(word, bedrock) == ExecuteWord::Bedrock {
                    key | PACKED_BEDROCK_BIT
                } else {
                    key
                }
            })
        })
        .collect();
    packed.sort_by_key(|entry| entry & PACKED_KEY_MASK);
    packed.dedup_by_key(|entry| *entry & PACKED_KEY_MASK);
    packed
}

/// [`packed_classes`] for a plain word set: sorted unique keys
/// of its packable words.
fn packed_words(words: &[String]) -> Vec<u128> {
    let mut packed: Vec<u128> =
        words.iter().filter_map(|word| pack_word(word)).collect();
    packed.sort_unstable();
    packed.dedup();
    packed
}

/// Start offsets of the word-length groups in a packed
/// classification table: `offsets[len]` is the first entry
/// whose word has length `len` (the next longer length's
/// first entry when no word has `len`, so that group is
/// empty), and `offsets[16]` is the table length. The table
/// is sorted by masked key and the key's top nibble is the
/// length, so lengths are nondecreasing along it and each
/// length's entries form the one contiguous group
/// `classify` scans.
fn packed_len_offsets(packed: &[u128]) -> [usize; 17] {
    let mut offsets = [0usize; 17];
    for entry in packed {
        let len = ((entry & PACKED_KEY_MASK) >> 120) as usize;
        offsets[len + 1] += 1;
    }
    for len in 1..17 {
        offsets[len] += offsets[len - 1];
    }
    offsets
}

/// [`contains_word`] through [`packed_words`]: pack the input
/// once and search the contiguous keys instead of comparing
/// through the set's heap `String`s. These sets are tiny
/// (2–8 keys today: blocks modes, heightmaps, score
/// operators, relations), where a linear scan of the keys
/// beats binary search — its dependent midpoint loads cost
/// more than a few independent integer compares — so sets
/// of at most 8 keys scan linearly and only a set that
/// outgrows that binary-searches (the 13–14-entry classify
/// tables scan only the input length's group instead; see
/// [`packed_len_offsets`]). An over-long input has no key and
/// falls back to the string scan, so a future long tree
/// word is still found; a packable input cannot match an
/// unpackable (over-15-byte) set word, since
/// `eq_ignore_ascii_case` rejects unequal lengths.
#[inline]
fn contains_word_packed(
    words: &[String],
    packed: &[u128],
    word: &str,
) -> bool {
    match pack_word(word) {
        Some(key) if packed.len() <= 8 => {
            packed.iter().any(|&k| k == key)
        }
        Some(key) => packed.binary_search(&key).is_ok(),
        None => contains_word(words, word),
    }
}

#[inline]
fn classify(
    word: &str,
    tree: &[String],
    bedrock: &[&str],
    packed: &[u128],
    len_offsets: &[usize; 17],
) -> ExecuteWord {
    // Pack the input once and scan its word-length group of
    // the contiguous packed keys (see `pack_word` for why
    // key equality is `eq_ignore_ascii_case` and
    // `packed_len_offsets` for why the group is contiguous),
    // instead of chasing the tree set's heap `String`s
    // candidate by candidate or binary-searching the whole
    // 13–14-entry table through dependent midpoint probes:
    // the group holds at most 5 entries today, and a length
    // no tree word has scans none at all. Each scanned
    // entry has its class bit masked off for the comparison,
    // and a hit reads that bit back as the class. An
    // over-long input has no key and falls back to the
    // two-scan logic over the tree set itself, so a future
    // long tree word still classifies (and a Bedrock-list
    // word absent from the tree stays `Unknown`); a
    // packable input cannot match an unpackable tree word,
    // since lengths would differ. A non-ASCII word packs
    // its bytes unchanged and matches nothing, exactly as
    // the string scan answered.
    match pack_word(word) {
        Some(key) => packed
            [len_offsets[word.len()]..len_offsets[word.len() + 1]]
            .iter()
            .find(|&&entry| entry & PACKED_KEY_MASK == key)
            .map_or(ExecuteWord::Unknown, |entry| {
                if entry & PACKED_BEDROCK_BIT != 0 {
                    ExecuteWord::Bedrock
                } else {
                    ExecuteWord::JavaOnly
                }
            }),
        None if contains_word(tree, word) => class_of(word, bedrock),
        None => ExecuteWord::Unknown,
    }
}

/// Classify an `/execute` subcommand word against the registered tree.
#[inline]
pub fn classify_subcommand(word: &str) -> ExecuteWord {
    let words = tree_words();
    classify(
        word,
        &words.subcommands,
        BEDROCK_SUBCOMMANDS,
        &words.subcommand_packed,
        &words.subcommand_len_offsets,
    )
}

/// Classify an `execute if|unless <condition>` word against the tree.
#[inline]
pub fn classify_condition(word: &str) -> ExecuteWord {
    let words = tree_words();
    classify(
        word,
        &words.conditions,
        BEDROCK_CONDITIONS,
        &words.condition_packed,
        &words.condition_len_offsets,
    )
}

/// Whether `word` is an `/execute` subcommand Bedrock runs (the
/// chain-continuation test the Bedrock engine uses, e.g. to tell a
/// legacy `if score ... = <int>` end from a source holder).
#[inline]
pub fn is_bedrock_subcommand(word: &str) -> bool {
    classify_subcommand(word) == ExecuteWord::Bedrock
}

/// Whether `word` names a `positioned over <heightmap>` type in the
/// registered tree. ASCII-case-insensitive like literal matching, so
/// the Bedrock engine passes the raw player token and keeps no
/// lowercasing/contains copy of `HEIGHTMAPS` at the call site; a
/// valid word still gets the engine's Java-only error, an invalid
/// one its invalid-heightmap error listing `HEIGHTMAPS`.
#[inline]
pub fn is_heightmap(word: &str) -> bool {
    let words = tree_words();
    contains_word_packed(&words.heightmaps, &words.heightmap_packed, word)
}

/// Whether `word` names an `on <relation>` literal in the registered
/// tree; see [`is_heightmap`] for why the raw token is classified
/// here instead of at the Bedrock call site.
#[inline]
pub fn is_relation(word: &str) -> bool {
    let words = tree_words();
    contains_word_packed(&words.relations, &words.relation_packed, word)
}

/// The Bedrock subcommands that are actually in the registered tree,
/// in `BEDROCK_SUBCOMMANDS` order. The Bedrock engine's usage and
/// supported-word messages list these, not the raw constant, so a
/// word that ever leaves the tree cannot keep being advertised as
/// runnable while [`classify_subcommand`] calls it unknown. The
/// intersection is computed once at init (see `TreeWords`); this
/// only clones it, instead of reclassifying every word per call.
pub fn bedrock_subcommands() -> Vec<&'static str> {
    tree_words().bedrock_subcommands.clone()
}

/// The Bedrock conditions that are actually in the registered tree,
/// in `BEDROCK_CONDITIONS` order; see [`bedrock_subcommands`].
pub fn bedrock_conditions() -> Vec<&'static str> {
    tree_words().bedrock_conditions.clone()
}

/// The `positioned over <heightmap>` words in the registered tree,
/// in registration order. The Bedrock engine's invalid-heightmap
/// message lists these (not the raw `HEIGHTMAPS` constant), so the
/// advertised set is exactly the set [`is_heightmap`] accepts.
pub fn heightmaps() -> Vec<&'static str> {
    tree_words()
        .heightmaps
        .iter()
        .map(String::as_str)
        .collect()
}

/// The `on <relation>` words in the registered tree, in
/// registration order; see [`heightmaps`].
pub fn relations() -> Vec<&'static str> {
    tree_words()
        .relations
        .iter()
        .map(String::as_str)
        .collect()
}

/// Whether `word` names an `if blocks … <mode>` scan mode in the
/// registered tree (`all`/`masked`); see [`is_heightmap`] for why
/// the raw token is classified here instead of at the Bedrock call
/// site. Which mode does what (masked skips air) stays engine
/// semantics; only the word set is tree-owned.
#[inline]
pub fn is_blocks_mode(word: &str) -> bool {
    let words = tree_words();
    contains_word_packed(
        &words.blocks_modes,
        &words.blocks_mode_packed,
        word,
    )
}

/// The `if blocks` scan-mode words in the registered tree, in
/// registration order; see [`heightmaps`].
pub fn blocks_modes() -> Vec<&'static str> {
    tree_words()
        .blocks_modes
        .iter()
        .map(String::as_str)
        .collect()
}

/// Whether `word` equals the lowercase ASCII literal `lower`,
/// ASCII-case-insensitively — the fixed-word test behind the
/// second-level predicates below, `is_blocks_masked` included
/// (which the Bedrock engine calls once per scanned block, up
/// to the 32768-block scan cap, per context).
/// `eq_ignore_ascii_case` answers the same question but walks
/// the bytes one by one even when the target is a compile-time
/// literal, so the hot predicates paid a per-byte loop (with
/// its case-fold branch per byte) on every call. This packs
/// the input into one `u64` and folds case with a single OR:
/// for a lowercase letter `l` (bit 5 set), `b | 0x20 == l`
/// holds exactly for `b == l` and `b == l - 0x20` (the
/// uppercase letter), since every other bit of `b` must
/// already match `l` — so no non-letter byte can fold onto a
/// letter, and the answer is identical to
/// `eq_ignore_ascii_case`. The zero padding past `N` folds to
/// `0x20` on both sides. `lower` must be at most 8 lowercase
/// ASCII letters; every call site passes such a literal, and
/// the tests pin each one against `eq_ignore_ascii_case` over
/// every single-byte substitution.
#[inline]
fn eq_lower_ascii_word<const N: usize>(word: &str, lower: &[u8; N]) -> bool {
    debug_assert!(N <= 8 && lower.iter().all(u8::is_ascii_lowercase));
    let bytes = word.as_bytes();
    if bytes.len() != N {
        return false;
    }
    let mut buf = [0u8; 8];
    buf[..N].copy_from_slice(bytes);
    let got = u64::from_le_bytes(buf);
    let mut target = [0u8; 8];
    target[..N].copy_from_slice(lower);
    let want = u64::from_le_bytes(target);
    (got | 0x2020_2020_2020_2020) == (want | 0x2020_2020_2020_2020)
}

/// Whether `word` is the `positioned as <targets>` form literal
/// in the registered tree; see [`is_heightmap`] for why the raw
/// token is classified here instead of at the Bedrock call site.
/// Tree-derived: if the form ever leaves the tree this stops
/// matching instead of drifting as a stale engine literal, and
/// the `<pos>` argument child never classifies as a form.
#[inline]
pub fn is_positioned_as(word: &str) -> bool {
    // Word test first, so a non-matching token never even
    // loads `HOT_FLAGS` (or triggers tree init); a matching
    // one reads the mirrored flag, not the `OnceLock`.
    eq_lower_ascii_word(word, b"as")
        && hot_flags() & HOT_POSITIONED_AS != 0
}

/// Whether `word` is the `positioned over <heightmap>` form
/// literal in the registered tree; see [`is_positioned_as`].
#[inline]
pub fn is_positioned_over(word: &str) -> bool {
    eq_lower_ascii_word(word, b"over")
        && hot_flags() & HOT_POSITIONED_OVER != 0
}

/// Whether `word` is the `rotated as <targets>` form literal in
/// the registered tree; see [`is_positioned_as`].
#[inline]
pub fn is_rotated_as(word: &str) -> bool {
    eq_lower_ascii_word(word, b"as")
        && hot_flags() & HOT_ROTATED_AS != 0
}

/// Whether `word` is the `facing entity <targets> <anchor>` form
/// literal in the registered tree; see [`is_positioned_as`]. The
/// `<pos>` argument child never classifies as a form.
#[inline]
pub fn is_facing_entity(word: &str) -> bool {
    eq_lower_ascii_word(word, b"entity")
        && hot_flags() & HOT_FACING_ENTITY != 0
}

/// Whether `word` is the `if blocks … masked` scan mode in the
/// registered tree — the mode whose semantics skip air in the
/// source area. ASCII-case-insensitive and tree-derived like
/// [`is_blocks_mode`], so the Bedrock engine's scan keeps no
/// duplicate `masked` literal comparison (and no lowercasing of
/// the raw token before it).
#[inline]
pub fn is_blocks_masked(word: &str) -> bool {
    // The engine calls this per scanned block, so it reads
    // the precomputed flag from `HOT_FLAGS` (one relaxed
    // load, inlined into the scan loop) instead of
    // re-scanning `blocks_modes` through `is_blocks_mode` —
    // or dereferencing the `TreeWords` `OnceLock` — on
    // every block.
    eq_lower_ascii_word(word, b"masked")
        && hot_flags() & HOT_BLOCKS_MASKED != 0
}

/// Whether `word` is an `if score … <operator>` comparison literal
/// in the registered tree (`<`, `<=`, `=`, `>=`, `>`) — every
/// operator except `matches`, whose range form the Bedrock engine
/// handles as its own branch. Derived as tree-operators-minus-
/// `matches`, so a comparison added to the tree validates in the
/// engine without a second hardcoded operator list there.
#[inline]
pub fn is_score_comparison(word: &str) -> bool {
    let bit = match word {
        "<" => 0,
        "<=" => 1,
        "=" => 2,
        ">=" => 3,
        ">" => 4,
        // A comparison the tree registers later (one with no
        // semantics here yet) still validates through the word
        // set, so the engine reports it instead of guessing;
        // `matches` and unknown words never do.
        _ => {
            let words = tree_words();
            return !eq_lower_ascii_word(word, b"matches")
                && contains_word_packed(
                    &words.score_operators,
                    &words.score_operator_packed,
                    word,
                );
        }
    };
    hot_flags() & (1u16 << (8 + bit)) != 0
}

/// Whether `word` is the `if score … matches <range>` operator in
/// the registered tree. ASCII-case-insensitive like every other
/// execute word the Bedrock engine classifies (subcommand,
/// condition, blocks mode, heightmap, relation all fold case), so
/// `MATCHES` takes the range branch instead of falling through to
/// the unknown-operator error while `IF SCORE` around it parsed.
/// Tree-derived: if `matches` ever leaves the tree this stops
/// matching instead of drifting as a stale engine literal.
#[inline]
pub fn is_score_matches(word: &str) -> bool {
    eq_lower_ascii_word(word, b"matches")
        && hot_flags() & HOT_SCORE_MATCHES != 0
}

/// Evaluate an `if score` comparison operator from the registered
/// tree: `Some(current <op> source)` for a tree comparison, `None`
/// for `matches`/unknown words. The operator semantics live here,
/// with the tree that registers the operator set, so the Bedrock
/// engine keeps no second operator match — in particular no
/// catch-all arm that would silently evaluate a comparison the
/// tree later adds (admitted by [`is_score_comparison`]) as `>=`.
#[inline]
pub fn score_comparison_holds(
    operator: &str,
    current: i32,
    source: i32,
) -> Option<bool> {
    // Semantics first, tree membership second: this runs per
    // holder/source pair, so the known operators answer from
    // the precomputed mask in `HOT_FLAGS` (one relaxed load,
    // inlined into the pair loop) instead of re-scanning the
    // operator set through `is_score_comparison` — or
    // dereferencing the `TreeWords` `OnceLock` — on every
    // pair.
    let (bit, holds) = match operator {
        "<" => (0, current < source),
        "<=" => (1, current <= source),
        "=" => (2, current == source),
        ">=" => (3, current >= source),
        ">" => (4, current > source),
        // `matches`, unknown words, and a tree comparison with
        // no semantics here yet: refuse (the engine reports it)
        // instead of guessing `>=`.
        _ => return None,
    };
    (hot_flags() & (1u16 << (8 + bit)) != 0).then_some(holds)
}

/// The `if score` operator words in the registered tree
/// (comparisons and `matches`), in registration order; the
/// Bedrock engine's unknown-operator message lists these.
pub fn score_operators() -> Vec<&'static str> {
    tree_words()
        .score_operators
        .iter()
        .map(String::as_str)
        .collect()
}

/// A conditional's end: it runs as a test and continues the chain.
fn conditional(d: &mut Dispatcher, node: usize, ex: usize) {
    d.executes(node, "execute");
    d.redirect(node, ex);
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    let ex = d.literal(root, "execute");
    d.requires(ex, GAMEMASTERS);
    // Registration order is vanilla's (ExecuteCommand's builder
    // chain): run, if, unless, as, at, store, positioned, rotated,
    // facing, align, anchored, in, summon, on. Child order is
    // observable — completion suggestions and smart usage list a
    // node's children in registration order — so registering the
    // modifiers first and `store`/`if`/`unless` last (as this tree
    // used to) offered the subcommands in an order vanilla never
    // shows, even though every form parsed.
    let run = d.literal(ex, "run");
    d.redirect(run, root);
    for mode in ["if", "unless"] {
        let m = d.literal(ex, mode);
        conditionals(d, m, ex);
    }
    for name in ["as", "at"] {
        let l = d.literal(ex, name);
        let t = d.argument(l, "targets", ENTITIES);
        d.redirect(t, ex);
    }
    store(d, ex);
    let positioned = d.literal(ex, "positioned");
    let pos = d.argument(positioned, "pos", ArgType::Vec3 { center: true });
    d.redirect(pos, ex);
    let as_ = d.literal(positioned, "as");
    let t = d.argument(as_, "targets", ENTITIES);
    d.redirect(t, ex);
    let over = d.literal(positioned, "over");
    let hm = d.argument(
        over,
        "heightmap",
        ArgType::StrEnum(HEIGHTMAPS, "argument.enum.invalid"),
    );
    d.redirect(hm, ex);
    let rotated = d.literal(ex, "rotated");
    let rot = d.argument(rotated, "rot", ArgType::Rotation);
    d.redirect(rot, ex);
    let as_ = d.literal(rotated, "as");
    let t = d.argument(as_, "targets", ENTITIES);
    d.redirect(t, ex);
    let facing = d.literal(ex, "facing");
    // Vanilla registers the `entity` literal before the `<pos>`
    // argument (the generated vanilla_order table records
    // `execute facing` children as [entity, pos], unlike
    // `positioned`/`rotated`, whose argument comes first). Child
    // order is suggestion/smart-usage order, so registering
    // `<pos>` first offered the forms in an order vanilla never
    // shows, even though both parsed.
    let entity = d.literal(facing, "entity");
    // Vanilla form is `facing entity <targets> <anchor>`: the
    // targets argument is plural (EntityArgument.entities()) and
    // forks the chain once per matched entity, like
    // `as`/`at`/`positioned as`/`rotated as`, and the anchor
    // (`eyes`/`feet`) is required, not optional. The Bedrock
    // engine already forks over every matched entity and demands
    // the anchor token; registering a single-entity argument
    // with an optional anchor here made parse/suggestion output
    // reject vanilla `execute facing entity @e eyes …` while
    // accepting the anchor-less form vanilla (and the engine)
    // reject.
    let t = d.argument(entity, "targets", ENTITIES);
    let anchor = d.argument(t, "anchor", ArgType::Anchor);
    d.redirect(anchor, ex);
    let pos = d.argument(facing, "pos", ArgType::Vec3 { center: true });
    d.redirect(pos, ex);
    let align = d.literal(ex, "align");
    let axes = d.argument(align, "axes", ArgType::Swizzle);
    d.redirect(axes, ex);
    let anchored = d.literal(ex, "anchored");
    let anchor = d.argument(anchored, "anchor", ArgType::Anchor);
    d.redirect(anchor, ex);
    let in_ = d.literal(ex, "in");
    let dim = d.argument(in_, "dimension", ArgType::Dimension);
    d.redirect(dim, ex);
    let summon = d.literal(ex, "summon");
    let e = d.argument(summon, "entity", ArgType::Resource(Resource::EntityType));
    d.suggests(e, super::Suggests::SummonableEntities);
    d.redirect(e, ex);
    let on = d.literal(ex, "on");
    for r in RELATIONS {
        let l = d.literal(on, r);
        d.redirect(l, ex);
    }
}

fn store(d: &mut Dispatcher, ex: usize) {
    let store = d.literal(ex, "store");
    for kind in ["result", "success"] {
        let k = d.literal(store, kind);
        let score = d.literal(k, "score");
        let targets = d.argument(score, "targets", ArgType::ScoreHolder { multiple: true });
        let objective = d.argument(targets, "objective", ArgType::Objective);
        d.redirect(objective, ex);
        let bossbar = d.literal(k, "bossbar");
        let id = d.argument(bossbar, "id", ArgType::Id("bossbars"));
        for what in ["value", "max"] {
            let w = d.literal(id, what);
            d.redirect(w, ex);
        }
        for provider in ["entity", "block", "storage"] {
            let p = d.literal(k, provider);
            let a = match provider {
                "entity" => d.argument(p, "target", ENTITY),
                // 26.3 ArgProvider: the block form is `target`, like the
                // entity/storage forms (was `targetPos` pre-26.3).
                "block" => d.argument(p, "target", ArgType::BlockPos),
                _ => d.argument(p, "target", ArgType::Id("storages")),
            };
            let path = d.argument(a, "path", ArgType::NbtPath);
            for ty in ["int", "float", "short", "long", "double", "byte"] {
                let t = d.literal(path, ty);
                let scale = d.argument(
                    t,
                    "scale",
                    ArgType::Double {
                        min: f64::MIN,
                        max: f64::MAX,
                    },
                );
                d.redirect(scale, ex);
            }
        }
    }
}

fn conditionals(d: &mut Dispatcher, m: usize, ex: usize) {
    let block = d.literal(m, "block");
    let pos = d.argument(block, "pos", ArgType::BlockPos);
    let predicate = d.argument(pos, "block", ArgType::BlockPredicate);
    conditional(d, predicate, ex);

    let biome = d.literal(m, "biome");
    let pos = d.argument(biome, "pos", ArgType::BlockPos);
    let b = d.argument(pos, "biome", ArgType::ResOrTag("minecraft:worldgen/biome"));
    conditional(d, b, ex);

    let loaded = d.literal(m, "loaded");
    let pos = d.argument(loaded, "pos", ArgType::BlockPos);
    conditional(d, pos, ex);

    let dimension = d.literal(m, "dimension");
    let dim = d.argument(dimension, "dimension", ArgType::Dimension);
    conditional(d, dim, ex);

    let score = d.literal(m, "score");
    let target = d.argument(score, "target", ArgType::ScoreHolder { multiple: false });
    let objective = d.argument(target, "targetObjective", ArgType::Objective);
    // Registration order is the vanilla/Bedrock comparison
    // order (<, <=, =, >=, >): child order is suggestion order
    // here and, via `score_operators`, the order of the Bedrock
    // engine's unknown-operator message — registering `=` first
    // (as this tree used to) offered the operators in an order
    // neither edition shows, even though every form parsed.
    for op in ["<", "<=", "=", ">=", ">"] {
        let o = d.literal(objective, op);
        let source = d.argument(o, "source", ArgType::ScoreHolder { multiple: false });
        let so = d.argument(source, "sourceObjective", ArgType::Objective);
        conditional(d, so, ex);
    }
    let matches = d.literal(objective, "matches");
    let range = d.argument(matches, "range", ArgType::IntRange);
    conditional(d, range, ex);

    let blocks = d.literal(m, "blocks");
    let start = d.argument(blocks, "start", ArgType::BlockPos);
    let end = d.argument(start, "end", ArgType::BlockPos);
    let dest = d.argument(end, "destination", ArgType::BlockPos);
    for mode in ["all", "masked"] {
        let l = d.literal(dest, mode);
        conditional(d, l, ex);
    }

    let entity = d.literal(m, "entity");
    let targets = d.argument(entity, "entities", ENTITIES);
    conditional(d, targets, ex);

    let predicate = d.literal(m, "predicate");
    let p = d.argument(
        predicate,
        "predicate",
        ArgType::ResourceOrId("minecraft:predicate"),
    );
    conditional(d, p, ex);

    // Vanilla conditional order (the generated vanilla_order
    // table): block, biome, loaded, dimension, score, blocks,
    // entity, predicate, function, stopwatch, data, items,
    // slots. `function` registers before `stopwatch` even though
    // stopwatch is the newer condition; registering stopwatch
    // first offered the conditions in an order vanilla never
    // shows (child order is suggestion/smart-usage order), and
    // the tree-derived condition set inherited the wrong order.
    let function = d.literal(m, "function");
    let name = d.argument(function, "name", ArgType::Function);
    d.suggests(name, super::Suggests::Functions);
    // ExecuteIfFunctionCustomModifier: a fork only (not a test command).
    d.redirect(name, ex);

    let stopwatch = d.literal(m, "stopwatch");
    let id = d.argument(stopwatch, "id", ArgType::Id("stopwatches"));
    let range = d.argument(id, "range", ArgType::FloatRange);
    conditional(d, range, ex);

    let data = d.literal(m, "data");
    for provider in ["entity", "block", "storage"] {
        let p = d.literal(data, provider);
        let a = match provider {
            "entity" => d.argument(p, "source", ENTITY),
            // 26.3 ArgProvider: the block form is `source`, like the
            // entity/storage forms (was `sourcePos` pre-26.3).
            "block" => d.argument(p, "source", ArgType::BlockPos),
            _ => d.argument(p, "source", ArgType::Id("storages")),
        };
        // The path is required: vanilla `if data <source> <path>`
        // has no bare-source form (unlike `data get`, whose path
        // is optional), so only the path node is a conditional
        // end. Making the source node one too accepted
        // `execute if data entity @s` and chains continuing
        // straight from the source, which the registered tree
        // must reject.
        let path = d.argument(a, "path", ArgType::NbtPath);
        conditional(d, path, ex);
    }

    // items (entity|block) <source> <slots> <item_predicate>;
    // slots (entity|block) <source> <slots> (no predicate: it
    // tests that the selected slots exist, not their contents).
    for kind in ["items", "slots"] {
        let k = d.literal(m, kind);
        for provider in ["entity", "block"] {
            let p = d.literal(k, provider);
            let a = if provider == "entity" {
                // EntityArgument.entities(): the source is every
                // matched entity, and the condition counts matching
                // items/slots across all of them — registering a
                // single-entity argument here refused vanilla
                // `execute if items entity @a hotbar.* …` at parse
                // time. (Unlike `if data entity <source>`, which is
                // one entity.) The argument name stays `source` for
                // both providers in 26.3 (`if items|slots entity
                // <source> …`, renamed from pre-26.3 `<entities>`
                // for `items`); it is not `targets` like the
                // forking `as`/`at` forms.
                d.argument(p, "source", ENTITIES)
            } else {
                // 26.3: `if items|slots block <source>` (the
                // `items` block form was `<pos>` pre-26.3; `slots`
                // itself is new in 26.3).
                d.argument(p, "source", ArgType::BlockPos)
            };
            let slots = d.argument(a, "slots", ArgType::SlotSource);
            if kind == "items" {
                // The predicate is required: the bare slots node
                // is not a conditional end, so
                // `if items entity @s hotbar.*` does not parse.
                let item =
                    d.argument(slots, "item_predicate", ArgType::ItemPredicate);
                conditional(d, item, ex);
            } else {
                // `slots` has no predicate node at all:
                // `if slots entity @s hotbar.* minecraft:stone`
                // does not parse (the extra token is not a
                // subcommand either).
                conditional(d, slots, ex);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Registries;

    fn tree() -> Dispatcher {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    }

    fn walk(d: &Dispatcher, start: usize, path: &[&str]) -> usize {
        let mut node = start;
        for name in path {
            node = d.nodes[node]
                .children
                .iter()
                .copied()
                .find(|&c| d.nodes[c].name() == *name)
                .unwrap_or_else(|| panic!("no child {name:?} under {:?}", d.nodes[node].name()));
        }
        node
    }

    fn child_names(d: &Dispatcher, node: usize) -> Vec<&str> {
        let mut names: Vec<&str> = d.nodes[node]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        names.sort_unstable();
        names
    }

    /// A conditional end both executes as the `execute` test and
    /// redirects back to the `execute` node to continue the chain.
    fn assert_conditional(d: &Dispatcher, node: usize, ex: usize) {
        assert_eq!(d.nodes[node].command, Some("execute"));
        assert_eq!(d.nodes[node].redirect, Some(ex));
    }

    /// A plain modifier end only redirects back to `execute`; it is not
    /// itself an executable command.
    fn assert_modifier(d: &Dispatcher, node: usize, ex: usize) {
        assert_eq!(d.nodes[node].command, None);
        assert_eq!(d.nodes[node].redirect, Some(ex));
    }

    #[test]
    fn registers_only_execute_as_gamemasters_with_all_modifier_forms() {
        let d = tree();
        assert_eq!(child_names(&d, 0), ["execute"]);
        let ex = walk(&d, 0, &["execute"]);
        assert_eq!(d.nodes[ex].permission, GAMEMASTERS);
        assert_eq!(d.nodes[ex].command, None);
        assert_eq!(
            child_names(&d, ex),
            [
                "align",
                "anchored",
                "as",
                "at",
                "facing",
                "if",
                "in",
                "on",
                "positioned",
                "rotated",
                "run",
                "store",
                "summon",
                "unless",
            ]
        );
        // `run` is the one form that leaves the chain for the root.
        let run = walk(&d, ex, &["run"]);
        assert_eq!(d.nodes[run].command, None);
        assert_eq!(d.nodes[run].redirect, Some(0));
    }

    #[test]
    fn heightmaps_and_relations_are_the_vanilla_sets() {
        assert_eq!(
            HEIGHTMAPS,
            [
                "world_surface",
                "ocean_floor",
                "motion_blocking",
                "motion_blocking_no_leaves",
            ]
        );
        assert_eq!(
            RELATIONS,
            [
                "owner",
                "leasher",
                "target",
                "attacker",
                "vehicle",
                "controller",
                "origin",
                "passengers",
            ]
        );
    }

    #[test]
    fn every_modifier_form_redirects_back_to_execute() {
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        for path in [
            &["as", "targets"][..],
            &["at", "targets"][..],
            &["positioned", "pos"][..],
            &["positioned", "as", "targets"][..],
            &["positioned", "over", "heightmap"][..],
            &["rotated", "rot"][..],
            &["rotated", "as", "targets"][..],
            &["facing", "pos"][..],
            // Anchor required: only the anchored form is a
            // modifier end (asserted non-redirecting below).
            &["facing", "entity", "targets", "anchor"][..],
            &["align", "axes"][..],
            &["anchored", "anchor"][..],
            &["in", "dimension"][..],
            &["summon", "entity"][..],
        ] {
            assert_modifier(&d, walk(&d, ex, path), ex);
        }
        // `summon` completes from the summonable-entity provider.
        let summon = walk(&d, ex, &["summon", "entity"]);
        assert_eq!(
            d.nodes[summon].suggests,
            Some(crate::Suggests::SummonableEntities)
        );
        // Every `on <relation>` literal is its own redirecting form.
        let on = walk(&d, ex, &["on"]);
        let mut relations = RELATIONS.to_vec();
        relations.sort_unstable();
        assert_eq!(child_names(&d, on), relations);
        for relation in RELATIONS {
            assert_modifier(&d, walk(&d, on, &[relation]), ex);
        }
    }

    #[test]
    fn store_forms_cover_score_bossbar_and_typed_providers() {
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        for kind in ["result", "success"] {
            let k = walk(&d, ex, &["store", kind]);
            assert_eq!(
                child_names(&d, k),
                ["block", "bossbar", "entity", "score", "storage"]
            );
            assert_modifier(
                &d,
                walk(&d, k, &["score", "targets", "objective"]),
                ex,
            );
            for what in ["value", "max"] {
                assert_modifier(&d, walk(&d, k, &["bossbar", "id", what]), ex);
            }
            // 26.3 names the provider argument `target` for all three
            // providers (not the pre-26.3 `targetPos` for block).
            for provider in ["entity", "block", "storage"] {
                let path = walk(&d, k, &[provider, "target", "path"]);
                assert_eq!(
                    child_names(&d, path),
                    ["byte", "double", "float", "int", "long", "short"]
                );
                for ty in ["int", "float", "short", "long", "double", "byte"] {
                    assert_modifier(&d, walk(&d, path, &[ty, "scale"]), ex);
                }
            }
        }
    }

    #[test]
    fn if_and_unless_share_every_conditional_form() {
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        for mode in ["if", "unless"] {
            let m = walk(&d, ex, &[mode]);
            assert_eq!(
                child_names(&d, m),
                [
                    "biome",
                    "block",
                    "blocks",
                    "data",
                    "dimension",
                    "entity",
                    "function",
                    "items",
                    "loaded",
                    "predicate",
                    "score",
                    "slots",
                    "stopwatch",
                ]
            );
            for path in [
                &["block", "pos", "block"][..],
                &["biome", "pos", "biome"][..],
                &["loaded", "pos"][..],
                &["dimension", "dimension"][..],
                &["blocks", "start", "end", "destination", "all"][..],
                &["blocks", "start", "end", "destination", "masked"][..],
                &["entity", "entities"][..],
                &["predicate", "predicate"][..],
                &["stopwatch", "id", "range"][..],
                &["score", "target", "targetObjective", "matches", "range"][..],
            ] {
                assert_conditional(&d, walk(&d, m, path), ex);
            }
            // Every score comparison operator ends the same way.
            for op in ["=", "<", "<=", ">", ">="] {
                let end = walk(
                    &d,
                    m,
                    &[
                        "score",
                        "target",
                        "targetObjective",
                        op,
                        "source",
                        "sourceObjective",
                    ],
                );
                assert_conditional(&d, end, ex);
            }
            // 26.3 names the provider argument `source` for all three
            // data providers (not the pre-26.3 `sourcePos` for block).
            // The path is required: the bare source node neither
            // executes nor redirects, only the path node is a
            // conditional end.
            for provider in ["entity", "block", "storage"] {
                let source = walk(&d, m, &["data", provider, "source"]);
                assert_eq!(d.nodes[source].command, None);
                assert_eq!(d.nodes[source].redirect, None);
                let end = walk(&d, m, &["data", provider, "source", "path"]);
                assert_conditional(&d, end, ex);
            }
            // `items` requires its item predicate: only the
            // predicate node is a conditional end, the bare slots
            // node neither executes nor redirects. `slots` has
            // no predicate node: its slots node is the end.
            for provider in ["entity", "block"] {
                let slots = walk(&d, m, &["items", provider, "source", "slots"]);
                assert_eq!(d.nodes[slots].command, None);
                assert_eq!(d.nodes[slots].redirect, None);
                let item = walk(
                    &d,
                    m,
                    &["items", provider, "source", "slots", "item_predicate"],
                );
                assert_conditional(&d, item, ex);
                let slots = walk(&d, m, &["slots", provider, "source", "slots"]);
                assert_conditional(&d, slots, ex);
                assert!(d.nodes[slots].children.is_empty());
            }
            // `function` is a fork only: it redirects and suggests
            // functions, but does not execute as a test command.
            let function = walk(&d, m, &["function", "name"]);
            assert_modifier(&d, function, ex);
            assert_eq!(
                d.nodes[function].suggests,
                Some(crate::Suggests::Functions)
            );
        }
    }

    #[test]
    fn conditional_ends_parse_and_bare_modifiers_do_not() {
        let d = tree();
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        for line in [
            "execute if loaded ~ ~ ~",
            "execute unless loaded 0 0 0",
            "execute align xyz if loaded ~ ~ ~",
            // `if data` with its required path, predicate-ful
            // `if items` and predicate-less `if slots`.
            "execute if data entity @s Health",
            "execute unless data block ~ ~ ~ Items",
            "execute if data storage a:b x",
            "execute if items entity @s hotbar.* minecraft:stone",
            "execute unless slots entity @s hotbar.*",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        for line in [
            "execute",
            "execute run",
            "execute on vehicle",
            "execute on nobody if loaded ~ ~ ~",
            "execute positioned over nothing if loaded ~ ~ ~",
            "execute if loaded ~ ~",
            "execute store result score @s",
            // `if data` without its required path (no
            // bare-source form, unlike `data get`), `items`
            // without its required predicate, and `slots` with
            // a predicate it does not take.
            "execute if data entity @s",
            "execute unless data block ~ ~ ~",
            "execute if data storage a:b",
            "execute if items entity @s hotbar.*",
            "execute unless items block ~ ~ ~ hotbar.*",
            "execute unless slots entity @s hotbar.* minecraft:stone",
            "execute if slots block ~ ~ ~ hotbar.* minecraft:stone",
        ] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn if_data_path_is_required_for_every_provider() {
        let d = tree();
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        // Vanilla `if|unless data <source> <path>`: the path is
        // required for every provider (unlike `data get`), so a
        // bare source neither ends the chain nor continues it,
        // while the same form with a path is a conditional end.
        for line in [
            "execute if data entity @s Health",
            "execute unless data block ~ ~ ~ Items",
            "execute if data storage a:b x",
            "execute if data entity @s Health if loaded ~ ~ ~",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        for line in [
            "execute if data entity @s",
            "execute unless data entity @s",
            "execute if data block ~ ~ ~",
            "execute unless data storage a:b",
            // No continuation straight from the bare source
            // either: `if` here is only a path name, and what
            // follows it is not a subcommand.
            "execute if data entity @s if loaded ~ ~ ~",
        ] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn items_and_slots_entity_source_takes_every_matched_entity() {
        let d = tree();
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        // The entity source is plural (EntityArgument.entities(),
        // 26.3 `if items|slots entity <source> …`): single and
        // many-entity selectors both parse for both kinds, and the
        // condition counts across every matched entity.
        for line in [
            "execute if items entity @s hotbar.* minecraft:stone",
            "execute unless slots entity @s hotbar.*",
            "execute if items entity @e[limit=1] weapon.mainhand minecraft:stone",
            "execute if items entity @a hotbar.* minecraft:stone",
            "execute unless slots entity @e hotbar.*",
            "execute if slots entity @a[limit=2] hotbar.*",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        // The forking forms still accept many-entity selectors.
        for line in [
            "execute as @a if loaded ~ ~ ~",
            "execute if entity @e",
            "execute positioned as @e if loaded ~ ~ ~",
            "execute rotated as @e if loaded ~ ~ ~",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn items_and_slots_source_argument_is_named_source_for_both_providers() {
        // 26.3 argument names: `if|unless items|slots entity
        // <source> …` and `… block <source> …` — the entity form
        // is not `<targets>` (that name belongs to the forking
        // `as`/`at`/`positioned as` forms) and not the pre-26.3
        // `<entities>`. The name is observable in smart usage, so
        // pin it (and the plural entity type behind it) instead
        // of only walking through it.
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        for mode in ["if", "unless"] {
            let m = walk(&d, ex, &[mode]);
            for kind in ["items", "slots"] {
                for provider in ["entity", "block"] {
                    let p = walk(&d, m, &[kind, provider]);
                    assert_eq!(
                        child_names(&d, p),
                        ["source"],
                        "{mode} {kind} {provider}"
                    );
                    let source = walk(&d, p, &["source"]);
                    match &d.nodes[source].kind {
                        crate::NodeKind::Argument { name, ty } => {
                            assert_eq!(name, "source");
                            if provider == "entity" {
                                assert!(
                                    matches!(
                                        ty,
                                        ArgType::Entity {
                                            single: false,
                                            players: false
                                        }
                                    ),
                                    "{mode} {kind} entity source must stay plural"
                                );
                            } else {
                                assert!(matches!(ty, ArgType::BlockPos));
                            }
                        }
                        other => panic!("source is not an argument: {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn facing_entity_targets_fork_and_anchor_is_required() {
        let d = tree();
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        // Vanilla `facing entity <targets> <anchor>`: a
        // many-entity selector parses (the chain forks once per
        // matched entity, like `as`/`at`), as do single targets.
        for line in [
            "execute facing entity @s eyes if loaded ~ ~ ~",
            "execute facing entity @e eyes if loaded ~ ~ ~",
            "execute facing entity @a feet if loaded ~ ~ ~",
            "execute facing entity @e[limit=2] eyes if loaded ~ ~ ~",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        // The anchor is required: the bare targets node is not a
        // modifier end, so anchor-less chains and bogus anchors
        // do not parse.
        let ex = walk(&d, 0, &["execute"]);
        let targets = walk(&d, ex, &["facing", "entity", "targets"]);
        assert_eq!(d.nodes[targets].command, None);
        assert_eq!(d.nodes[targets].redirect, None);
        for line in [
            "execute facing entity @s",
            "execute facing entity @s if loaded ~ ~ ~",
            "execute facing entity @e unless loaded 0 0 0",
            "execute facing entity @s bogus if loaded ~ ~ ~",
        ] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn bedrock_classification_comes_from_the_registered_tree() {
        // Every Bedrock subcommand/condition is a real tree child and
        // classifies Bedrock (case-insensitively, as the engine
        // lowercases chain words).
        for word in BEDROCK_SUBCOMMANDS {
            assert_eq!(classify_subcommand(word), ExecuteWord::Bedrock, "{word}");
            assert!(is_bedrock_subcommand(&word.to_uppercase()), "{word}");
        }
        for word in BEDROCK_CONDITIONS {
            assert_eq!(classify_condition(word), ExecuteWord::Bedrock, "{word}");
        }
        // The remaining tree children are Java-only, not unknown:
        // this is what the Bedrock engine's honest errors key on.
        for word in ["store", "summon", "on"] {
            assert_eq!(classify_subcommand(word), ExecuteWord::JavaOnly, "{word}");
            assert!(!is_bedrock_subcommand(word), "{word}");
        }
        for word in [
            "data",
            "function",
            "items",
            "loaded",
            "predicate",
            "slots",
            "stopwatch",
        ] {
            assert_eq!(classify_condition(word), ExecuteWord::JavaOnly, "{word}");
        }
        // Words outside the tree are unknown in both positions, and
        // a condition word is not a subcommand (or vice versa).
        assert_eq!(classify_subcommand("frobnicate"), ExecuteWord::Unknown);
        assert_eq!(classify_condition("frobnicate"), ExecuteWord::Unknown);
        // ASCII case folds; empty, padded and non-ASCII lookalike
        // words never classify as a real literal.
        assert_eq!(classify_subcommand("RUN"), ExecuteWord::Bedrock);
        assert_eq!(classify_condition("Entity"), ExecuteWord::Bedrock);
        assert_eq!(classify_subcommand(""), ExecuteWord::Unknown);
        assert_eq!(classify_subcommand(" run"), ExecuteWord::Unknown);
        assert_eq!(classify_subcommand("İf"), ExecuteWord::Unknown);
        assert!(!is_bedrock_subcommand("run "));
        assert_eq!(classify_subcommand("entity"), ExecuteWord::Unknown);
        assert_eq!(classify_condition("run"), ExecuteWord::Unknown);
        // Tree and Bedrock subset partition the execute children:
        // no tree child is left unclassified.
        let words = tree_words();
        assert_eq!(words.subcommands.len(), BEDROCK_SUBCOMMANDS.len() + 3);
        assert_eq!(words.conditions.len(), BEDROCK_CONDITIONS.len() + 7);
        // Conditions are the deduplicated union of the `if` and
        // `unless` children: today both modes register the same
        // set, so the union is exactly that set, once each.
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        let mut union = words.conditions.iter().map(String::as_str).collect::<Vec<_>>();
        union.sort_unstable();
        assert_eq!(union, child_names(&d, walk(&d, ex, &["if"])));
        assert_eq!(union, child_names(&d, walk(&d, ex, &["unless"])));
        // Heightmap/relation classification is tree-derived too:
        // the derived sets are exactly the registered constants.
        assert_eq!(words.heightmaps, HEIGHTMAPS);
        // Not named `relations`: that would shadow the
        // `relations()` getter asserted below and the test
        // would not compile.
        let mut sorted_relations = words.relations.clone();
        sorted_relations.sort_unstable();
        let mut expected = RELATIONS.to_vec();
        expected.sort_unstable();
        assert_eq!(sorted_relations, expected);
        // The advertised supported-word lists are the Bedrock subset
        // intersected with the tree (today: the whole subset), so
        // usage messages can never offer a word classification
        // rejects.
        assert_eq!(bedrock_subcommands(), BEDROCK_SUBCOMMANDS);
        assert_eq!(bedrock_conditions(), BEDROCK_CONDITIONS);
        for word in bedrock_subcommands() {
            assert_eq!(classify_subcommand(word), ExecuteWord::Bedrock);
        }
        for word in bedrock_conditions() {
            assert_eq!(classify_condition(word), ExecuteWord::Bedrock);
        }
        // The advertised heightmap/relation lists are read from the
        // tree in registration order and every advertised word is
        // one the classifiers accept (no stale constant drift).
        assert_eq!(heightmaps(), HEIGHTMAPS);
        assert_eq!(relations(), RELATIONS);
        for word in heightmaps() {
            assert!(is_heightmap(word), "{word}");
        }
        for word in relations() {
            assert!(is_relation(word), "{word}");
        }
    }

    #[test]
    fn heightmap_and_relation_words_classify_from_the_tree_sets() {
        // Every registered heightmap/relation word classifies, in any
        // ASCII case (the engine passes the raw player token)...
        for word in HEIGHTMAPS {
            assert!(is_heightmap(word), "{word}");
            assert!(is_heightmap(&word.to_uppercase()), "{word}");
            assert!(!is_relation(word), "{word}");
        }
        for word in RELATIONS {
            assert!(is_relation(word), "{word}");
            assert!(is_relation(&word.to_uppercase()), "{word}");
            assert!(!is_heightmap(word), "{word}");
        }
        // ...and nothing else does: no padding, no lookalikes, no
        // cross-position words.
        for word in ["", " world_surface", "world_surface ", "surface", "İ"] {
            assert!(!is_heightmap(word), "{word:?}");
        }
        for word in ["", " owner", "owner ", "owners", "self", "İ"] {
            assert!(!is_relation(word), "{word:?}");
        }
    }

    #[test]
    fn blocks_modes_and_score_operators_come_from_the_tree() {
        // Registration order under `if blocks … <destination>` and
        // `if score <target> <targetObjective>`, unioned over
        // `if`/`unless` without duplicates. The score operators
        // register in vanilla/Bedrock comparison order
        // (<, <=, =, >=, >), then `matches`.
        assert_eq!(blocks_modes(), ["all", "masked"]);
        assert_eq!(
            score_operators(),
            ["<", "<=", "=", ">=", ">", "matches"]
        );
        for word in blocks_modes() {
            assert!(is_blocks_mode(word), "{word}");
            assert!(is_blocks_mode(&word.to_uppercase()), "{word}");
        }
        for word in ["", " all", "mask", "masked ", "İ"] {
            assert!(!is_blocks_mode(word), "{word:?}");
        }
        // `masked` (any ASCII case) is the air-skipping mode;
        // `all` and non-modes are not.
        for word in ["masked", "MASKED", "Masked"] {
            assert!(is_blocks_masked(word), "{word}");
        }
        for word in ["all", "ALL", "", " masked", "masked ", "mask"] {
            assert!(!is_blocks_masked(word), "{word:?}");
        }
        // Comparisons validate; `matches` is an operator but not a
        // comparison (the engine's range branch owns it), and
        // nothing outside the tree validates.
        for word in ["=", "<", "<=", ">", ">="] {
            assert!(is_score_comparison(word), "{word}");
        }
        for word in ["matches", "MATCHES", "!=", "==", "", " <", "equals"] {
            assert!(!is_score_comparison(word), "{word:?}");
        }
        // Every advertised operator is one the tree registered:
        // comparisons plus `matches` partition the set.
        for word in score_operators() {
            assert!(
                is_score_comparison(word) || word == "matches",
                "{word}"
            );
        }
        // `matches` folds ASCII case like the other execute words
        // the engine classifies; nothing else is the range form.
        for word in ["matches", "MATCHES", "Matches"] {
            assert!(is_score_matches(word), "{word}");
            assert!(!is_score_comparison(word), "{word}");
        }
        for word in ["", " matches", "matches ", "match", "=", "İ"] {
            assert!(!is_score_matches(word), "{word:?}");
        }
        // Comparison semantics are the tree operators', exactly:
        // each evaluates as itself, and `matches`/unknown words
        // refuse instead of falling into a catch-all `>=`.
        assert_eq!(score_comparison_holds("=", 3, 3), Some(true));
        assert_eq!(score_comparison_holds("=", 3, 4), Some(false));
        assert_eq!(score_comparison_holds("<", 3, 4), Some(true));
        assert_eq!(score_comparison_holds("<", 4, 4), Some(false));
        assert_eq!(score_comparison_holds("<=", 4, 4), Some(true));
        assert_eq!(score_comparison_holds(">", 4, 3), Some(true));
        assert_eq!(score_comparison_holds(">", 3, 3), Some(false));
        assert_eq!(score_comparison_holds(">=", 3, 3), Some(true));
        assert_eq!(score_comparison_holds(">=", 2, 3), Some(false));
        for word in ["matches", "MATCHES", "!=", "==", "", " <", "equals"] {
            assert_eq!(score_comparison_holds(word, 3, 3), None, "{word:?}");
        }
    }

    #[test]
    fn second_level_modifier_forms_come_from_the_tree() {
        // The literal form sets exclude the `<pos>`/`<rot>`
        // argument children of the same modifier nodes.
        let words = tree_words();
        assert_eq!(words.positioned_forms, ["as", "over"]);
        assert_eq!(words.rotated_forms, ["as"]);
        assert_eq!(words.facing_forms, ["entity"]);
        // Each form classifies in any ASCII case, in its own
        // position only.
        for word in ["as", "AS", "As"] {
            assert!(is_positioned_as(word), "{word}");
            assert!(is_rotated_as(word), "{word}");
            assert!(!is_positioned_over(word), "{word}");
            assert!(!is_facing_entity(word), "{word}");
        }
        for word in ["over", "OVER"] {
            assert!(is_positioned_over(word), "{word}");
            assert!(!is_positioned_as(word), "{word}");
        }
        for word in ["entity", "ENTITY"] {
            assert!(is_facing_entity(word), "{word}");
            assert!(!is_positioned_as(word), "{word}");
            assert!(!is_rotated_as(word), "{word}");
        }
        // Argument-child names, padding and lookalikes never
        // classify as a form.
        for word in ["pos", "rot", "", " as", "as ", "over ", "entities", "İ"] {
            assert!(!is_positioned_as(word), "{word:?}");
            assert!(!is_positioned_over(word), "{word:?}");
            assert!(!is_rotated_as(word), "{word:?}");
            assert!(!is_facing_entity(word), "{word:?}");
        }
    }

    #[test]
    fn argument_names_never_classify_as_execute_words() {
        // Word sets are literal children only: argument names from
        // elsewhere in the tree are unknown in every word position,
        // never a subcommand/condition/mode/operator/relation.
        for word in ["pos", "rot", "targets", "heightmap", "anchor", "axes"] {
            assert_eq!(classify_subcommand(word), ExecuteWord::Unknown, "{word}");
        }
        for word in ["pos", "source", "path", "range", "name", "id"] {
            assert_eq!(classify_condition(word), ExecuteWord::Unknown, "{word}");
        }
        for word in ["start", "end", "destination"] {
            assert!(!is_blocks_mode(word), "{word}");
        }
        for word in ["source", "sourceObjective", "range", "target"] {
            assert!(!is_score_comparison(word), "{word}");
            assert!(!is_score_matches(word), "{word}");
        }
        assert!(!is_relation("relation"));
        assert!(!is_heightmap("heightmap"));
    }

    #[test]
    fn modifier_and_store_forms_parse_to_a_conditional_end() {
        let d = tree();
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        // Every modifier/store form continues the chain: each of
        // these reaches the `if loaded` conditional end. (In the
        // full tree the same forms continue to `run <command>`.)
        for line in [
            "execute on vehicle if loaded ~ ~ ~",
            "execute on passengers as @s if loaded ~ ~ ~",
            "execute summon minecraft:pig if loaded ~ ~ ~",
            "execute positioned over world_surface if loaded ~ ~ ~",
            "execute rotated as @s facing entity @s eyes align xyz anchored feet in minecraft:overworld if loaded ~ ~ ~",
            "execute store result score @s x if loaded ~ ~ ~",
            "execute store success bossbar minecraft:b value if loaded ~ ~ ~",
            "execute store result storage a:b out int 1.5 if loaded ~ ~ ~",
            "execute store result entity @s Air short 1 if loaded ~ ~ ~",
            "execute store success block ~ ~ ~ Items byte 1 if loaded ~ ~ ~",
            "execute if biome ~ ~ ~ minecraft:plains",
            "execute if dimension minecraft:overworld",
            "execute if predicate a:b",
            "execute if stopwatch a:b ..5",
            "execute if blocks 0 0 0 1 1 1 5 5 5 all",
            "execute unless score @s a >= @s b",
        ] {
            assert!(d.parse(line, &reg).is_valid(), "{line}");
        }
        // The same forms without a chain end, or with a bogus
        // second-level word, do not parse.
        for line in [
            "execute summon minecraft:pig",
            "execute store success bossbar minecraft:b",
            "execute store result storage a:b out int",
            "execute if stopwatch a:b",
            "execute if blocks 0 0 0 1 1 1 5 5 5 some",
        ] {
            assert!(!d.parse(line, &reg).is_valid(), "{line}");
        }
    }

    #[test]
    fn execute_children_register_in_vanilla_order() {
        // Child order is suggestion/usage order, so it is pinned
        // unsorted (the other tests sort): vanilla registers
        // run, if, unless, as, at, store, then the remaining
        // modifiers — not modifiers first with store/if/unless
        // trailing.
        let d = tree();
        let ex = walk(&d, 0, &["execute"]);
        let order: Vec<&str> = d.nodes[ex]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        assert_eq!(
            order,
            [
                "run",
                "if",
                "unless",
                "as",
                "at",
                "store",
                "positioned",
                "rotated",
                "facing",
                "align",
                "anchored",
                "in",
                "summon",
                "on",
            ]
        );
        // The tree-derived subcommand set follows the same order.
        assert_eq!(tree_words().subcommands, order);
        // Same for the conditional children of both modes:
        // vanilla registers `function` before `stopwatch`
        // (vanilla_order "execute if"/"execute unless"), not the
        // other way round, and the tree-derived condition set
        // follows that order.
        let conditions = [
            "block",
            "biome",
            "loaded",
            "dimension",
            "score",
            "blocks",
            "entity",
            "predicate",
            "function",
            "stopwatch",
            "data",
            "items",
            "slots",
        ];
        for mode in ["if", "unless"] {
            let m = walk(&d, ex, &[mode]);
            let order: Vec<&str> = d.nodes[m]
                .children
                .iter()
                .map(|&c| d.nodes[c].name())
                .collect();
            assert_eq!(order, conditions, "{mode}");
        }
        assert_eq!(tree_words().conditions, conditions);
        // And `facing` registers its `entity` literal before the
        // `<pos>` argument (vanilla_order "execute facing"),
        // unlike `positioned`/`rotated`, whose argument is first.
        let facing = walk(&d, ex, &["facing"]);
        let order: Vec<&str> = d.nodes[facing]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        assert_eq!(order, ["entity", "pos"]);
        for (modifier, expected) in [
            ("positioned", ["pos", "as", "over"].as_slice()),
            ("rotated", ["rot", "as"].as_slice()),
        ] {
            let node = walk(&d, ex, &[modifier]);
            let order: Vec<&str> = d.nodes[node]
                .children
                .iter()
                .map(|&c| d.nodes[c].name())
                .collect();
            assert_eq!(order, expected, "{modifier}");
        }
    }

    #[test]
    fn precomputed_form_flags_match_the_tree_word_sets() {
        // The O(1) flags/mask the hot predicates read are exactly
        // the membership of their word in the tree-derived set:
        // no flag can claim a word the set does not hold (or
        // miss one it does), and the mask bit order is
        // `SCORE_COMPARISONS` order.
        let words = tree_words();
        assert_eq!(
            hot_flags() & HOT_BLOCKS_MASKED != 0,
            contains_word(&words.blocks_modes, "masked")
        );
        assert_eq!(
            words.positioned_as,
            contains_word(&words.positioned_forms, "as")
        );
        assert_eq!(
            words.positioned_over,
            contains_word(&words.positioned_forms, "over")
        );
        assert_eq!(
            words.rotated_as,
            contains_word(&words.rotated_forms, "as")
        );
        assert_eq!(
            words.facing_entity,
            contains_word(&words.facing_forms, "entity")
        );
        assert_eq!(
            words.score_matches,
            contains_word(&words.score_operators, "matches")
        );
        for (bit, op) in SCORE_COMPARISONS.iter().enumerate() {
            assert_eq!(
                words.score_comparison_mask & (1 << bit) != 0,
                contains_word(&words.score_operators, op),
                "{op}"
            );
            // Every known comparison is registered today, so it
            // validates and evaluates; an operator outside the
            // known five and the tree still refuses both ways.
            assert!(is_score_comparison(op), "{op}");
            assert!(score_comparison_holds(op, 1, 1).is_some(), "{op}");
        }
        assert_eq!(words.score_comparison_mask, 0b1_1111);
        for word in ["!=", "==", "equals", ""] {
            assert!(!is_score_comparison(word), "{word:?}");
            assert_eq!(score_comparison_holds(word, 1, 1), None, "{word:?}");
        }
    }

    #[test]
    fn hot_flags_mirror_the_tree_derived_flag_and_mask() {
        // Regression: `is_blocks_masked` (per scanned block),
        // `score_comparison_holds` (per holder/source pair),
        // and the second-level form/`matches`/comparison
        // predicates (per modifier/condition word) read
        // `HOT_FLAGS` — one relaxed atomic load, inlined
        // across the crate boundary — instead of
        // dereferencing the `TreeWords` `OnceLock` on every
        // call. The packed bits must stay exactly the
        // tree-derived flags/mask they mirror: init bit set,
        // bit 0 is `masked` membership in the blocks-mode
        // set, bits 1–5 are the form/`matches` fields (each
        // itself the membership of its word in its tree set),
        // and bits 8–12 are `score_comparison_mask`. No other
        // bit may be set, so a future flag cannot alias one
        // of these by reusing its position.
        let words = tree_words();
        let hot = hot_flags();
        assert!(hot & HOT_INIT != 0);
        assert_eq!(
            hot & HOT_BLOCKS_MASKED != 0,
            contains_word(&words.blocks_modes, "masked")
        );
        for (bit, field, set, word) in [
            (
                HOT_POSITIONED_AS,
                words.positioned_as,
                &words.positioned_forms,
                "as",
            ),
            (
                HOT_POSITIONED_OVER,
                words.positioned_over,
                &words.positioned_forms,
                "over",
            ),
            (
                HOT_ROTATED_AS,
                words.rotated_as,
                &words.rotated_forms,
                "as",
            ),
            (
                HOT_FACING_ENTITY,
                words.facing_entity,
                &words.facing_forms,
                "entity",
            ),
            (
                HOT_SCORE_MATCHES,
                words.score_matches,
                &words.score_operators,
                "matches",
            ),
        ] {
            assert_eq!(hot & bit != 0, field, "{word}");
            assert_eq!(field, contains_word(set, word), "{word}");
        }
        assert_eq!(
            (hot >> 8) as u8 & 0b1_1111,
            words.score_comparison_mask
        );
        assert_eq!(
            hot & !(HOT_INIT
                | HOT_BLOCKS_MASKED
                | HOT_POSITIONED_AS
                | HOT_POSITIONED_OVER
                | HOT_ROTATED_AS
                | HOT_FACING_ENTITY
                | HOT_SCORE_MATCHES
                | (0b1_1111 << 8)),
            0,
            "no unassigned HOT_FLAGS bit may be set: {hot:#06x}"
        );
        // The predicates answer from the hot copy: `masked`
        // classifies exactly when the tree set holds it, each
        // form/`matches` predicate classifies its word (in
        // any ASCII case) exactly when its field is set and
        // never a near-miss, and each known comparison
        // validates/evaluates exactly when its mask bit is
        // set.
        assert_eq!(
            is_blocks_masked("masked"),
            contains_word(&words.blocks_modes, "masked")
        );
        for (predicate, word, field) in [
            (
                is_positioned_as as fn(&str) -> bool,
                "as",
                words.positioned_as,
            ),
            (is_positioned_over, "over", words.positioned_over),
            (is_rotated_as, "as", words.rotated_as),
            (is_facing_entity, "entity", words.facing_entity),
            (is_score_matches, "matches", words.score_matches),
        ] {
            assert_eq!(predicate(word), field, "{word}");
            assert_eq!(
                predicate(&word.to_uppercase()),
                field,
                "{word}"
            );
            assert!(!predicate(&format!("{word}x")), "{word}");
            assert!(!predicate(""), "{word}");
        }
        for (bit, op) in SCORE_COMPARISONS.iter().enumerate() {
            assert_eq!(
                is_score_comparison(op),
                words.score_comparison_mask & (1 << bit) != 0,
                "{op}"
            );
            assert_eq!(
                score_comparison_holds(op, 1, 1).is_some(),
                words.score_comparison_mask & (1 << bit) != 0,
                "{op}"
            );
        }
    }

    #[test]
    fn advertised_bedrock_lists_are_the_precomputed_tree_intersection() {
        // The getters clone lists filtered once at init instead
        // of reclassifying every word per call; the clone must
        // stay exactly the per-call recomputation it replaced:
        // the Bedrock constants, in constant order, keeping
        // only the words that classify `Bedrock`.
        let words = tree_words();
        let recomputed_subcommands: Vec<&str> = BEDROCK_SUBCOMMANDS
            .iter()
            .copied()
            .filter(|w| classify_subcommand(w) == ExecuteWord::Bedrock)
            .collect();
        let recomputed_conditions: Vec<&str> = BEDROCK_CONDITIONS
            .iter()
            .copied()
            .filter(|w| classify_condition(w) == ExecuteWord::Bedrock)
            .collect();
        assert_eq!(words.bedrock_subcommands, recomputed_subcommands);
        assert_eq!(words.bedrock_conditions, recomputed_conditions);
        assert_eq!(bedrock_subcommands(), recomputed_subcommands);
        assert_eq!(bedrock_conditions(), recomputed_conditions);
        // Each call hands out its own clone: mutating a returned
        // list cannot corrupt the precomputed one for the next
        // usage/error message.
        let mut subcommands = bedrock_subcommands();
        subcommands.clear();
        let mut conditions = bedrock_conditions();
        conditions.clear();
        assert_eq!(bedrock_subcommands(), recomputed_subcommands);
        assert_eq!(bedrock_conditions(), recomputed_conditions);
    }

    #[test]
    fn packed_classification_matches_the_two_scan_logic_it_replaced() {
        // `classify` answers from the precomputed packed table
        // instead of scanning the tree set and the Bedrock list
        // per call; the packed answer must stay exactly the
        // two-scan result: Bedrock-list word in the tree ->
        // Bedrock, tree word outside the list -> JavaOnly,
        // anything else (including a Bedrock-list word with no
        // tree entry) -> Unknown.
        fn two_scan(
            word: &str,
            tree: &[String],
            bedrock: &[&str],
        ) -> ExecuteWord {
            let in_tree = contains_word(tree, word);
            if bedrock.iter().any(|w| w.eq_ignore_ascii_case(word)) {
                if in_tree {
                    ExecuteWord::Bedrock
                } else {
                    ExecuteWord::Unknown
                }
            } else if in_tree {
                ExecuteWord::JavaOnly
            } else {
                ExecuteWord::Unknown
            }
        }
        let words = tree_words();
        // One packed entry per tree word (every word fits a
        // key today), no stale Bedrock-list entries; the
        // Bedrock entries are exactly the advertised lists.
        for (packed, tree, bedrock, advertised, len_offsets) in [
            (
                &words.subcommand_packed,
                &words.subcommands,
                BEDROCK_SUBCOMMANDS,
                bedrock_subcommands(),
                &words.subcommand_len_offsets,
            ),
            (
                &words.condition_packed,
                &words.conditions,
                BEDROCK_CONDITIONS,
                bedrock_conditions(),
                &words.condition_len_offsets,
            ),
        ] {
            assert_eq!(packed.len(), tree.len());
            assert_eq!(
                packed
                    .iter()
                    .filter(|entry| **entry & PACKED_BEDROCK_BIT != 0)
                    .count(),
                advertised.len()
            );
            // Every tree word, every Bedrock-list word, case
            // variants and non-words classify identically
            // through the packed table and the old two-scan
            // logic.
            let probes = tree
                .iter()
                .map(String::as_str)
                .chain(bedrock.iter().copied())
                .chain(["", " run", "run ", "frobnicate", "İf"]);
            for word in probes {
                for variant in [word.to_owned(), word.to_uppercase()] {
                    assert_eq!(
                        classify(&variant, tree, bedrock, packed, len_offsets),
                        two_scan(&variant, tree, bedrock),
                        "{variant:?}"
                    );
                }
            }
        }
        // The public classifiers read these packed tables.
        for word in &words.subcommands {
            assert_eq!(
                classify_subcommand(word),
                two_scan(word, &words.subcommands, BEDROCK_SUBCOMMANDS),
                "{word}"
            );
        }
        for word in &words.conditions {
            assert_eq!(
                classify_condition(word),
                two_scan(word, &words.conditions, BEDROCK_CONDITIONS),
                "{word}"
            );
        }
    }

    #[test]
    fn packed_keys_classify_exactly_like_the_full_scan() {
        // Regression: `classify` packs the input into one
        // `u128` key and scans its word-length group of the
        // packed table instead of chasing the tree set's heap
        // `String`s candidate by candidate per chain word. The packed
        // table must hold exactly the tree words as sorted
        // unique keys (every word fits today), and the packed
        // answer must equal the old full two-scan for tree
        // words, case variants, empty and over-long words,
        // and non-ASCII words whose bytes pack without
        // matching (`İf` is 3 bytes, the `run` length).
        fn full_scan(
            word: &str,
            tree: &[String],
            bedrock: &[&str],
        ) -> ExecuteWord {
            if !contains_word(tree, word) {
                ExecuteWord::Unknown
            } else if bedrock.iter().any(|w| w.eq_ignore_ascii_case(word))
            {
                ExecuteWord::Bedrock
            } else {
                ExecuteWord::JavaOnly
            }
        }
        let words = tree_words();
        for (tree, bedrock, packed, len_offsets) in [
            (
                &words.subcommands,
                BEDROCK_SUBCOMMANDS,
                &words.subcommand_packed,
                &words.subcommand_len_offsets,
            ),
            (
                &words.conditions,
                BEDROCK_CONDITIONS,
                &words.condition_packed,
                &words.condition_len_offsets,
            ),
        ] {
            assert_eq!(packed.len(), tree.len());
            assert!(
                packed.windows(2).all(|w| {
                    w[0] & PACKED_KEY_MASK < w[1] & PACKED_KEY_MASK
                }),
                "masked packed keys must stay sorted and unique"
            );
            // Every entry is its word's packed form with its
            // class in the spare top bit: no stale or
            // invented entries.
            for word in tree {
                let key = pack_word(word).expect("tree word fits a key");
                let entry = if full_scan(word, tree, bedrock)
                    == ExecuteWord::Bedrock
                {
                    key | PACKED_BEDROCK_BIT
                } else {
                    key
                };
                assert!(packed.contains(&entry), "{word}");
            }
            let probes = tree.iter().map(String::as_str).chain([
                "",
                "x",
                "İf",
                "rūn",
                " run",
                "run ",
                "frobnicate",
                "positionedx",
                "a-very-long-non-word-token",
            ]);
            for word in probes {
                for variant in [word.to_owned(), word.to_uppercase()] {
                    assert_eq!(
                        classify(&variant, tree, bedrock, packed, len_offsets),
                        full_scan(&variant, tree, bedrock),
                        "{variant:?}"
                    );
                }
            }
        }
        // An over-15-byte tree word has no key and must still
        // classify through the string-scan fallback, in any
        // ASCII case, without shadowing packable words; tree
        // words differing only in case collapse to one packed
        // entry with their shared class; and a Bedrock-list
        // word with no tree entry stays `Unknown` instead of
        // drifting as a stale local list.
        let long_tree: Vec<String> = vec![
            "a-very-long-word-x".to_owned(),
            "run".to_owned(),
            "RUN".to_owned(),
        ];
        let long_bedrock: &[&str] = &["run", "a-very-long-bedrock-word"];
        let long_packed = packed_classes(&long_tree, long_bedrock);
        assert_eq!(long_packed.len(), 1);
        for word in [
            "a-very-long-word-x",
            "A-VERY-LONG-WORD-X",
            "run",
            "RUN",
            "a-very-long-word-y",
            "a-very-long-bedrock-word",
            "frobnicate",
        ] {
            assert_eq!(
                classify(
                    word,
                    &long_tree,
                    long_bedrock,
                    &long_packed,
                    &packed_len_offsets(&long_packed),
                ),
                full_scan(word, &long_tree, long_bedrock),
                "{word:?}"
            );
        }
        assert_eq!(
            classify(
                "a-very-long-bedrock-word",
                &long_tree,
                long_bedrock,
                &long_packed,
                &packed_len_offsets(&long_packed),
            ),
            ExecuteWord::Unknown
        );
        assert!(pack_word("123456789012345").is_some());
        assert_eq!(pack_word("1234567890123456"), None);
        // The public classifiers read the packed tables.
        assert_eq!(classify_subcommand("RUN"), ExecuteWord::Bedrock);
        assert_eq!(classify_subcommand("İf"), ExecuteWord::Unknown);
        assert_eq!(classify_condition("Entity"), ExecuteWord::Bedrock);
        assert_eq!(classify_condition(""), ExecuteWord::Unknown);
    }

    #[test]
    fn packed_classification_needs_no_duplicate_word_table() {
        // Regression: the packed tables are built directly
        // from the tree sets and the Bedrock subsets; the
        // merged `(String, ExecuteWord)` tables that used to
        // clone every tree word a second time (and retain the
        // duplicates for the life of the process) are gone.
        // The only reader of those strings was the
        // over-15-byte fallback, so pin it against the tree
        // set itself: a long Bedrock word in the tree, a long
        // Java-only word, case variants of both, and a long
        // Bedrock-list word absent from the tree.
        let tree: Vec<String> = vec![
            "a-very-long-bedrock-word".to_owned(),
            "a-very-long-java-word-x".to_owned(),
            "run".to_owned(),
        ];
        let bedrock: &[&str] =
            &["a-very-long-bedrock-word", "run", "not-in-the-tree-word"];
        let packed = packed_classes(&tree, bedrock);
        // Only the packable word gets a key.
        assert_eq!(packed.len(), 1);
        for (word, class) in [
            ("a-very-long-bedrock-word", ExecuteWord::Bedrock),
            ("A-VERY-LONG-BEDROCK-WORD", ExecuteWord::Bedrock),
            ("a-very-long-java-word-x", ExecuteWord::JavaOnly),
            ("A-Very-Long-Java-Word-X", ExecuteWord::JavaOnly),
            ("not-in-the-tree-word", ExecuteWord::Unknown),
            ("NOT-IN-THE-TREE-WORD", ExecuteWord::Unknown),
            ("run", ExecuteWord::Bedrock),
            ("RUN", ExecuteWord::Bedrock),
        ] {
            assert_eq!(
                classify(
                    word,
                    &tree,
                    bedrock,
                    &packed,
                    &packed_len_offsets(&packed),
                ),
                class,
                "{word:?}"
            );
        }
        // The real tables hold one packed entry per tree word
        // and nothing else: no cloned word table beside them.
        let words = tree_words();
        assert_eq!(words.subcommand_packed.len(), words.subcommands.len());
        assert_eq!(words.condition_packed.len(), words.conditions.len());
    }

    #[test]
    fn pack_word_swar_key_matches_the_per_byte_loop_it_replaced() {
        // Regression: `pack_word` SWAR-lowercases 8-byte
        // halves at once instead of looping per byte with a
        // variable `u128` shift, and a word of at most 8
        // bytes takes an 8-byte path that never builds the
        // 16-byte buffer or folds a zero high half. The mask
        // arithmetic is exact only if no addition carries
        // between bytes and no non-ASCII byte aliases a
        // letter, and the short path is exact only if its
        // key keeps zero above the low half, so pin the key
        // against the old loop for every ASCII byte at every
        // position of every packable length (empty through
        // the 15-byte maximum, both sides of the 8-byte path
        // split included), plus multi-byte words whose bytes
        // must pass through unchanged.
        fn per_byte(word: &str) -> Option<u128> {
            let bytes = word.as_bytes();
            if bytes.len() > 15 {
                return None;
            }
            let mut key = (bytes.len() as u128) << 120;
            for (i, byte) in bytes.iter().enumerate() {
                key |= (byte.to_ascii_lowercase() as u128) << (8 * i);
            }
            Some(key)
        }
        for len in 0..=15usize {
            for pos in 0..len.max(1) {
                for byte in 0..=u8::MAX {
                    if !byte.is_ascii() {
                        continue;
                    }
                    let mut bytes = vec![b'Z'; len];
                    if len > 0 {
                        bytes[pos] = byte;
                    }
                    let word = String::from_utf8(bytes).unwrap();
                    assert_eq!(
                        pack_word(&word),
                        per_byte(&word),
                        "len {len} pos {pos} byte {byte:#04x}"
                    );
                }
            }
        }
        for word in [
            "İf",
            "rūn",
            "éééééééé",
            "ＡＢＣ",
            "Ωμέγα",
            "POSITIONED",
            "Positioned",
            "1234567890123456",
        ] {
            assert_eq!(pack_word(word), per_byte(word), "{word:?}");
        }
    }

    #[test]
    fn packed_word_sets_match_the_full_scan_they_replaced() {
        // Regression: `is_heightmap`/`is_relation`/
        // `is_blocks_mode` and the unknown-operator fallback
        // of `is_score_comparison` answer through packed keys
        // instead of scanning their word set's heap `String`s
        // per player token. The heightmap set used to stay on
        // a length index plus a string comparison because one
        // word (`motion_blocking_no_leaves`, 25 bytes) has no
        // packed key, although the other three fit and the
        // over-long fallback already answers that one word.
        // Each packed set must hold exactly its packable
        // words' sorted unique keys, and the packed answer
        // must equal the old `contains_word` scan for every
        // word, case variant, same-length non-word,
        // empty/over-long token, and non-ASCII word.
        let words = tree_words();
        // Exactly one heightmap is unpackable today, so its
        // packed set is one key short and that word is
        // answered only by the fallback below.
        let unpackable: Vec<&str> = words
            .heightmaps
            .iter()
            .map(String::as_str)
            .filter(|w| pack_word(w).is_none())
            .collect();
        assert_eq!(unpackable, ["motion_blocking_no_leaves"]);
        assert_eq!(
            words.heightmap_packed.len(),
            words.heightmaps.len() - 1
        );
        for (set, packed) in [
            (&words.heightmaps, &words.heightmap_packed),
            (&words.relations, &words.relation_packed),
            (&words.blocks_modes, &words.blocks_mode_packed),
            (&words.score_operators, &words.score_operator_packed),
        ] {
            assert_eq!(
                packed.len(),
                set.iter()
                    .filter(|w| pack_word(w).is_some())
                    .count()
            );
            assert!(
                packed.windows(2).all(|w| w[0] < w[1]),
                "packed keys must stay sorted and unique"
            );
            for word in set {
                if let Some(key) = pack_word(word) {
                    assert!(packed.contains(&key), "{word}");
                }
            }
        }
        let probes = [
            "",
            "x",
            "all",
            "owner",
            "masked",
            "matches",
            "!=",
            "İ",
            "rūn",
            " owner",
            "owner ",
            "world_surface",
            "world_surfacf",
            "motion_blocking",
            "motion_blocking_no_leaves",
            "motion_blocking_no_leavex",
            "a-very-long-non-word-token",
        ];
        for (set, packed) in [
            (&words.heightmaps, &words.heightmap_packed),
            (&words.relations, &words.relation_packed),
            (&words.blocks_modes, &words.blocks_mode_packed),
            (&words.score_operators, &words.score_operator_packed),
        ] {
            for word in set.iter().map(String::as_str).chain(probes) {
                for variant in [word.to_owned(), word.to_uppercase()] {
                    assert_eq!(
                        contains_word_packed(set, packed, &variant),
                        contains_word(set, &variant),
                        "{variant:?}"
                    );
                }
            }
        }
        // An over-15-byte set word has no key and must still
        // be found through the string-scan fallback.
        let long_set: Vec<String> = vec![
            "a-very-long-word-x".to_owned(),
            "owner".to_owned(),
        ];
        let long_packed = packed_words(&long_set);
        assert_eq!(long_packed.len(), 1);
        for word in ["a-very-long-word-x", "A-VERY-LONG-WORD-X", "owner", "x"] {
            assert_eq!(
                contains_word_packed(&long_set, &long_packed, word),
                contains_word(&long_set, word),
                "{word:?}"
            );
        }
        // The public predicates read the packed sets,
        // including the unpackable heightmap through the
        // fallback and its same-length near-miss.
        assert!(is_heightmap("WORLD_SURFACE"));
        assert!(!is_heightmap("world_surfacf"));
        assert!(is_heightmap("MOTION_BLOCKING_NO_LEAVES"));
        assert!(!is_heightmap("motion_blocking_no_leavex"));
        assert!(is_relation("Passengers"));
        assert!(!is_relation("passengerx"));
        assert!(is_blocks_mode("MASKED"));
        assert!(!is_blocks_mode("maskee"));
        assert!(!is_score_comparison("!="));
        assert!(!is_score_comparison("MATCHES"));
    }

    #[test]
    fn packed_fixed_word_test_matches_eq_ignore_ascii_case() {
        // Regression: the second-level predicates (and
        // `is_blocks_masked`, called per scanned block) test
        // their fixed word through `eq_lower_ascii_word`'s
        // one-OR SWAR fold instead of `eq_ignore_ascii_case`'s
        // per-byte loop. The fold is exact only because each
        // target is lowercase ASCII letters, so pin every
        // target the predicates use against
        // `eq_ignore_ascii_case`: every case combination,
        // every single-byte substitution that stays valid
        // UTF-8 (a non-letter byte must never fold onto a
        // letter), and length variants.
        fn check<const N: usize>(lower: &[u8; N]) {
            let target = std::str::from_utf8(lower).unwrap();
            for mask in 0..(1u32 << N) {
                let variant: String = target
                    .chars()
                    .enumerate()
                    .map(|(i, c)| {
                        if mask & (1 << i) != 0 {
                            c.to_ascii_uppercase()
                        } else {
                            c
                        }
                    })
                    .collect();
                assert!(eq_lower_ascii_word(&variant, lower), "{variant:?}");
                assert_eq!(
                    eq_lower_ascii_word(&variant, lower),
                    variant.eq_ignore_ascii_case(target),
                    "{variant:?}"
                );
            }
            for pos in 0..N {
                for byte in 0..=u8::MAX {
                    let mut bytes = lower.to_vec();
                    bytes[pos] = byte;
                    let Ok(variant) = String::from_utf8(bytes) else {
                        continue;
                    };
                    assert_eq!(
                        eq_lower_ascii_word(&variant, lower),
                        variant.eq_ignore_ascii_case(target),
                        "{variant:?} vs {target:?}"
                    );
                }
            }
            for variant in [
                "",
                &target[..N - 1],
                &format!("{target}x"),
                &format!(" {target}"),
                &format!("{target} "),
                "İ",
            ] {
                assert_eq!(
                    eq_lower_ascii_word(variant, lower),
                    variant.eq_ignore_ascii_case(target),
                    "{variant:?} vs {target:?}"
                );
            }
        }
        check(b"as");
        check(b"over");
        check(b"entity");
        check(b"masked");
        check(b"matches");
        // The public predicates read the packed test: case
        // variants still classify, near-misses still do not.
        assert!(is_blocks_masked("mAsKeD"));
        assert!(!is_blocks_masked("maskee"));
        assert!(is_score_matches("MATCHES"));
        assert!(!is_score_comparison("MATCHES"));
        assert!(is_positioned_as("AS"));
        assert!(is_positioned_over("Over"));
        assert!(is_facing_entity("ENTITY"));
    }

    #[test]
    fn small_packed_sets_scan_like_the_binary_search_they_replaced() {
        // Regression: `contains_word_packed` scans its keys
        // linearly at 8 keys or fewer (every set it serves
        // today) instead of binary-searching them, and
        // binary-searches only a larger set. Both sides of
        // that boundary must answer exactly the string scan:
        // members in any ASCII case, same-length near-misses,
        // and non-members.
        for size in [0usize, 1, 2, 8, 9, 14] {
            let set: Vec<String> = (0..size)
                .map(|i| format!("word{i}"))
                .collect();
            let packed = packed_words(&set);
            assert_eq!(packed.len(), size);
            for probe in [
                "word0",
                "WORD0",
                "word7",
                "Word8",
                "word13",
                "wordx",
                "word",
                "",
                "a-very-long-non-word-token",
            ] {
                assert_eq!(
                    contains_word_packed(&set, &packed, probe),
                    contains_word(&set, probe),
                    "size {size} {probe:?}"
                );
            }
        }
        // The public predicates read the small sets through
        // the linear scan.
        assert!(is_blocks_mode("MASKED"));
        assert!(is_relation("Passengers"));
        assert!(is_heightmap("WORLD_SURFACE"));
        assert!(!is_relation("passengerx"));
    }

    #[test]
    fn packed_class_bit_rides_in_the_spare_top_bit() {
        // Regression: a packed classification entry is one
        // `u128` with its class in the spare top bit, not a
        // `(u128, ExecuteWord)` tuple padded to twice the
        // key's size, so the group scan strides over
        // 16-byte entries. That is exact only while
        // `pack_word` never sets the top nibble itself (its
        // length is at most 15, in bits 120–123) and while
        // the table stays sorted by the masked key, so pin
        // both, plus the bit's meaning, on the real tables
        // and on a synthetic set with case duplicates.
        assert!(
            std::mem::size_of::<u128>()
                < std::mem::size_of::<(u128, ExecuteWord)>()
        );
        for word in ["", "run", "positioned", "123456789012345"] {
            let key = pack_word(word).expect("word fits a key");
            assert_eq!(key >> 124, 0, "{word:?}");
            assert_eq!(key & PACKED_BEDROCK_BIT, 0, "{word:?}");
        }
        let words = tree_words();
        for (tree, bedrock, packed) in [
            (
                &words.subcommands,
                BEDROCK_SUBCOMMANDS,
                &words.subcommand_packed,
            ),
            (
                &words.conditions,
                BEDROCK_CONDITIONS,
                &words.condition_packed,
            ),
        ] {
            assert!(
                packed.windows(2).all(|w| {
                    w[0] & PACKED_KEY_MASK < w[1] & PACKED_KEY_MASK
                }),
                "masked packed keys must stay sorted and unique"
            );
            for entry in packed {
                // Bits 124–126 stay zero: only the length
                // nibble and the class bit live up top.
                assert_eq!(entry & (0b111 << 124), 0, "{entry:#034x}");
            }
            for word in tree {
                let key = pack_word(word).expect("tree word fits a key");
                let entry = packed
                    .iter()
                    .find(|entry| **entry & PACKED_KEY_MASK == key)
                    .unwrap_or_else(|| panic!("no entry for {word}"));
                assert_eq!(
                    entry & PACKED_BEDROCK_BIT != 0,
                    class_of(word, bedrock) == ExecuteWord::Bedrock,
                    "{word}"
                );
            }
        }
        // Case duplicates collapse to one entry each (the
        // in-place dedup keeps the first), with the Bedrock
        // duplicate's bit set and the Java-only one's clear,
        // and both still classify in any ASCII case.
        let tree: Vec<String> = vec![
            "run".to_owned(),
            "RUN".to_owned(),
            "store".to_owned(),
            "STORE".to_owned(),
        ];
        let bedrock: &[&str] = &["run"];
        let packed = packed_classes(&tree, bedrock);
        assert_eq!(packed.len(), 2);
        assert!(packed.contains(
            &(pack_word("run").unwrap() | PACKED_BEDROCK_BIT)
        ));
        assert!(packed.contains(&pack_word("store").unwrap()));
        for (word, class) in [
            ("run", ExecuteWord::Bedrock),
            ("RUN", ExecuteWord::Bedrock),
            ("store", ExecuteWord::JavaOnly),
            ("STORE", ExecuteWord::JavaOnly),
            ("summon", ExecuteWord::Unknown),
        ] {
            assert_eq!(
                classify(
                    word,
                    &tree,
                    bedrock,
                    &packed,
                    &packed_len_offsets(&packed),
                ),
                class,
                "{word:?}"
            );
        }
    }

    #[test]
    fn packed_len_offsets_partition_the_tables_by_word_length() {
        // Regression: `classify` scans only the input
        // length's group of the packed table (through the
        // precomputed `packed_len_offsets`) instead of
        // binary-searching all 13–14 entries per chain word.
        // That is exact only while the offsets partition
        // each table by word length: group `len` holds
        // exactly the entries whose key length is `len`, the
        // groups cover the table in order, and a length no
        // tree word has is an empty group (so a token of
        // that length scans nothing and stays `Unknown`).
        let words = tree_words();
        for (tree, packed, len_offsets) in [
            (
                &words.subcommands,
                &words.subcommand_packed,
                &words.subcommand_len_offsets,
            ),
            (
                &words.conditions,
                &words.condition_packed,
                &words.condition_len_offsets,
            ),
        ] {
            assert_eq!(len_offsets[0], 0);
            assert_eq!(len_offsets[16], packed.len());
            // The stored offsets are exactly the ones the
            // table itself derives.
            assert_eq!(*len_offsets, packed_len_offsets(packed));
            for len in 0..16 {
                let group = &packed[len_offsets[len]..len_offsets[len + 1]];
                // Every entry in the group has this length,
                // and the group is exactly the tree words of
                // this length (every tree word fits a key
                // today, so none is missing from the table).
                for entry in group {
                    assert_eq!(
                        ((entry & PACKED_KEY_MASK) >> 120) as usize,
                        len
                    );
                }
                assert_eq!(
                    group.len(),
                    tree.iter().filter(|w| w.len() == len).count(),
                    "length {len}"
                );
                // No group outgrows the scan the binary
                // search used to replace.
                assert!(group.len() <= 5, "length {len}");
            }
        }
        // Lengths with no subcommand (0, 1, 4, 9, 11–15) and
        // no condition (0–3, 7, 10–15) scan an empty group:
        // tokens of those lengths are unknown in that
        // position even when they spell a word of the other
        // position (`data`/`entity` cross-checks included).
        for word in ["", "x", "data", "abcdefghi", "abcdefghijk"] {
            assert_eq!(
                classify_subcommand(word),
                ExecuteWord::Unknown,
                "{word:?}"
            );
        }
        for word in ["", "run", "entityx", "abcdefghij"] {
            assert_eq!(
                classify_condition(word),
                ExecuteWord::Unknown,
                "{word:?}"
            );
        }
        // A synthetic table with a length gap partitions the
        // same way: the gap length's group is empty and its
        // tokens classify `Unknown` without shadowing the
        // lengths on either side.
        let tree: Vec<String> =
            vec!["run".to_owned(), "positioned".to_owned()];
        let bedrock: &[&str] = &["run"];
        let packed = packed_classes(&tree, bedrock);
        let len_offsets = packed_len_offsets(&packed);
        assert_eq!(len_offsets[3], 0);
        assert_eq!(len_offsets[4], 1);
        assert_eq!(len_offsets[10], 1);
        assert_eq!(len_offsets[11], 2);
        assert_eq!(len_offsets[16], 2);
        for (word, class) in [
            ("run", ExecuteWord::Bedrock),
            ("RUN", ExecuteWord::Bedrock),
            ("positioned", ExecuteWord::JavaOnly),
            ("abcd", ExecuteWord::Unknown),
            ("abcdefghi", ExecuteWord::Unknown),
        ] {
            assert_eq!(
                classify(word, &tree, bedrock, &packed, &len_offsets),
                class,
                "{word:?}"
            );
        }
    }

    #[test]
    fn registering_twice_merges_instead_of_duplicating() {
        let mut d = tree();
        let nodes = d.nodes.len();
        let roots = d.nodes[0].children.len();
        register(&mut d, 0);
        assert_eq!(d.nodes.len(), nodes);
        assert_eq!(d.nodes[0].children.len(), roots);
    }
}
