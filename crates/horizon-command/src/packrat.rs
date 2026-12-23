//! A port of vanilla's packrat parsing library (`net.minecraft.util.parsing.packrat`):
//! terms, named rules with per-position memoisation, scopes with frames,
//! cuts, and the "longest only" error collector whose entries become both
//! the parse error and the completion suggestions.
//!
//! Bedrock status: production-wired through
//! [`parse_bedrock_hasitem`], which `src/commands.rs`'s
//! `hasitem_matches` (reached from `selector_filter` for every
//! candidate entity) calls for every Bedrock selector `hasitem=`
//! value; the parsed groups decide whether the entity matches the
//! selector and is targeted by the command. The Java-shaped
//! item/component argument grammars in this crate also run on it.
//! No PASS/phone claim is made here; that is the supervisor's and
//! EXBY's phone test to give.
//! Compile-enforced surface: only [`parse_bedrock_hasitem`] is
//! `pub` (its sole caller is `src/commands.rs`); the grammar
//! machinery is `pub(crate)` where `item`/`snbt` production code
//! uses it, private where only this module uses it (e.g. `Rule`).
//! `Atom`/`RuleId`/`Scope` are never named outside this module
//! but stay `pub(crate)` because they appear in `pub(crate)`
//! signatures (`Term` variants, `Grammar::top`/`id`,
//! `Scope::get`, `State::scope`). `parse_for_commands` is
//! `pub(crate)` only for `snbt` tests (production use is this
//! module's hasitem grammar; `item` uses the `_with` form) and
//! `parse_for_suggestions` is `#[cfg(test)]` (no production
//! caller; `item` uses `parse_for_suggestions_with`).
use super::{CmdResult, CommandError, Reader, SuggestionsBuilder, args};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

pub(crate) type Atom = &'static str;
pub(crate) type RuleId = usize;

/// A value a rule produces (an element of `Scope`).
pub(crate) trait Value: Clone {
    fn list(items: Vec<Self>) -> Self;
}

/// Why a term failed (DelayedException or a ready exception).
#[derive(Clone, Debug)]
pub(crate) enum Reason {
    /// A translatable exception created at the error cursor.
    Delayed(&'static str, Vec<String>),
    /// An exception with its own cursor.
    Error(CommandError),
}

/// SuggestionSupplier.
#[derive(Clone, Debug)]
pub(crate) enum Sugg {
    Empty,
    Values(Rc<Vec<String>>),
    /// ResourceSuggestion: ids completed with suggestResource.
    Resources(Rc<Vec<String>>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    Frame(usize),
    Atom(Atom),
}

/// Scope: a stack of frames of atom values.
pub(crate) struct Scope<V> {
    stack: Vec<(Key, Option<V>)>,
    top_entry: usize,
    top_marker: usize,
    /// Atoms written while a custom rule executes, with the frame
    /// marker each write landed in. A custom rule has no frame of
    /// its own, so its writes are part of its result: memoising
    /// only the returned value would make a cache hit after a
    /// backtrack lose writes a re-execution would redo. The parse
    /// state turns this log into the cache entry's scope delta.
    writes: Vec<(usize, Atom)>,
    /// Frame markers of the writing custom rules enclosing the
    /// current write, innermost last. Only a write landing
    /// directly in one of those frames is logged: a write in a
    /// deeper term/split frame is popped with that frame (or
    /// merged into it), so the delta builder's marker filter
    /// would discard it anyway — logging every `Marker`/`Named`/
    /// repeated-list write a custom rule's nested term rules make
    /// only grew this log, and the delta scan that walks it,
    /// with entries that could never enter any delta.
    tracking: Vec<usize>,
    /// How many scope reads (`get`/`get_any`/`has`) have happened.
    /// A custom rule has no frame of its own, so it can read atoms
    /// its caller set (a `Marker` in the enclosing alternative);
    /// its result then depends on that context, not only on the
    /// input position the memo cache is keyed by, so an execution
    /// that read the scope must not be memoised — a cache hit
    /// under a different marker would return the stale value a
    /// re-execution would not. Monotonic: backtracking restores
    /// values, never the count, so a read in a failed branch still
    /// poisons the enclosing custom rule. Reads by a nested term
    /// rule's action (its own frame) count too; that only costs
    /// the enclosing custom rule its memo entry, never correctness.
    reads: Cell<usize>,
}
impl<V: Clone> Scope<V> {
    fn new() -> Self {
        Self {
            stack: vec![(Key::Frame(0), None)],
            top_entry: 0,
            top_marker: 0,
            writes: Vec::new(),
            tracking: Vec::new(),
            reads: Cell::new(0),
        }
    }
    fn set(&mut self, i: usize, key: Key, value: Option<V>) {
        while self.stack.len() <= i {
            self.stack.push((Key::Frame(0), None));
        }
        self.stack[i] = (key, value);
    }
    fn value_index(&self, atoms: &[Atom]) -> Option<usize> {
        let mut i = self.top_entry;
        while i > self.top_marker {
            if let Key::Atom(a) = self.stack[i].0
                && atoms.contains(&a)
            {
                return Some(i);
            }
            i -= 1;
        }
        None
    }
    fn setup_new_frame(&mut self) {
        self.top_entry += 1;
        let prev = self.top_marker;
        self.set(self.top_entry, Key::Frame(prev), None);
        self.top_marker = self.top_entry;
    }
    fn previous_marker(&self, marker: usize) -> usize {
        match self.stack[marker].0 {
            Key::Frame(p) => p,
            Key::Atom(_) => 0,
        }
    }
    fn push_frame(&mut self) {
        self.setup_new_frame();
    }
    fn pop_frame(&mut self) {
        let marker = self.top_marker;
        if marker == 0 {
            // Root frame: an unbalanced pop is a no-op, not an underflow.
            return;
        }
        self.top_entry = marker - 1;
        self.top_marker = self.previous_marker(marker);
    }
    fn split_frame(&mut self) {
        let current = self.top_marker;
        let n = self.top_entry - self.top_marker;
        self.setup_new_frame();
        let mut target = self.top_entry;
        for source in current + 1..current + 1 + n {
            target += 1;
            let key = self.stack[source].0;
            self.set(target, key, None);
        }
        self.top_entry = target;
    }
    /// Snapshot of the live stack prefix, for backtracking terms
    /// (Opt/Look/Alt) to undo scope writes exactly as they undo the
    /// cursor. Entries past `top_entry` are stale scratch that `set`
    /// overwrites, so they need not be saved.
    fn snapshot(&self) -> (Vec<(Key, Option<V>)>, usize, usize, usize) {
        let live = (self.top_entry + 1).min(self.stack.len());
        (
            self.stack[..live].to_vec(),
            self.top_entry,
            self.top_marker,
            self.writes.len(),
        )
    }
    fn restore(
        &mut self,
        snapshot: (Vec<(Key, Option<V>)>, usize, usize, usize),
    ) {
        let writes_len = snapshot.3;
        (self.stack, self.top_entry, self.top_marker, _) = snapshot;
        // Writes the restore undid must not enter a memoised
        // delta: replaying one would resurrect a value the rule
        // itself backtracked away (or restore a stale pre-write
        // value over the caller's newer one).
        self.writes.truncate(writes_len.min(self.writes.len()));
    }
    /// Restore point for a frame `split_frame` just made, for
    /// `Alt` to undo a failed alternative. Unlike `snapshot`
    /// this clones nothing: the split frame's entries are the
    /// parent frame's keys with `None` values, and an
    /// alternative's writes land in the split frame or deeper
    /// (a nested split merges back into it, a term rule's frame
    /// pops, a custom rule's delta replays into it), never in
    /// the parent prefix — so the split state is rebuildable
    /// from the parent keys alone. `snapshot` instead cloned
    /// the whole live stack, ancestor frames' values included,
    /// on every writing `Alt` even when its first alternative
    /// succeeded, and `Alt` cloned that snapshot again per
    /// failed alternative.
    fn split_restore_point(&self) -> (usize, usize, usize) {
        (self.top_entry, self.top_marker, self.writes.len())
    }
    fn restore_split(&mut self, point: (usize, usize, usize)) {
        let (top_entry, marker, writes_len) = point;
        let parent = self.previous_marker(marker);
        for j in 1..=top_entry - marker {
            let key = self.stack[parent + j].0;
            self.stack[marker + j] = (key, None);
        }
        self.top_entry = top_entry;
        self.top_marker = marker;
        // As in `restore`: writes the failed alternative made
        // must not enter a memoised delta.
        self.writes.truncate(writes_len.min(self.writes.len()));
    }
    fn merge_frame(&mut self) {
        let previous_marker = self.previous_marker(self.top_marker);
        let mut previous = previous_marker;
        let mut current = self.top_marker;
        while current < self.top_entry {
            previous += 1;
            current += 1;
            if previous == current {
                // Merging a frame into itself is the identity;
                // the move below would destroy the entry.
                continue;
            }
            // Move, not clone: the split entry is stale scratch
            // past `top_entry` once merged, so cloning its value
            // (a list/string value per atom) was pure waste.
            let (new_key, new_value) = std::mem::replace(
                &mut self.stack[current],
                (Key::Frame(0), None),
            );
            let old_key = self.stack.get(previous).map(|e| e.0);
            if old_key != Some(new_key) {
                self.set(previous, new_key, new_value);
            } else if new_value.is_some() {
                self.stack[previous].1 = new_value;
            }
        }
        self.top_entry = previous;
        self.top_marker = previous_marker;
    }
    fn put(&mut self, atom: Atom, value: V) {
        self.set_entry(atom, Some(Some(value)));
    }
    /// The current frame's entry for `atom`: `None` when absent,
    /// `Some(None)` for a null entry, `Some(Some(v))` for a value.
    fn frame_entry(&self, atom: Atom) -> Option<Option<V>> {
        self.value_index(&[atom]).map(|i| self.stack[i].1.clone())
    }
    /// Log a write to `atom` in the current frame for the
    /// enclosing writing custom rules' deltas, but only when
    /// this frame is one of theirs (see `tracking`): a deeper
    /// term/split frame's writes never reach a delta. The
    /// innermost marker is checked first, as direct writes
    /// land in the innermost custom rule's frame.
    fn log_write(&mut self, atom: Atom) {
        if self.tracking.iter().rev().any(|m| *m == self.top_marker) {
            self.writes.push((self.top_marker, atom));
        }
    }
    /// Set the current frame's entry for `atom` to `entry` (same
    /// encoding as [`Scope::frame_entry`]), logging the write
    /// while a custom rule executes so a memoised rule can replay
    /// it on a cache hit.
    fn set_entry(&mut self, atom: Atom, entry: Option<Option<V>>) {
        self.log_write(atom);
        match (self.value_index(&[atom]), entry) {
            (Some(i), Some(value)) => self.stack[i].1 = value,
            (Some(i), None) => {
                // Tombstone, not removal: `merge_frame` merges a
                // split frame into its parent positionally (the
                // vanilla algorithm), so shifting later entries
                // down would make the merge overwrite a sibling
                // atom with the next entry and resurrect the
                // deleted atom's slot as that sibling. A frame
                // key is invisible to `value_index`, so the atom
                // reads absent while positions stay aligned.
                self.stack[i] = (Key::Frame(0), None);
            }
            (None, Some(value)) => {
                self.top_entry += 1;
                self.set(self.top_entry, Key::Atom(atom), value);
            }
            (None, None) => {}
        }
    }
    pub(crate) fn get(&self, atom: Atom) -> Option<V> {
        self.reads.set(self.reads.get() + 1);
        self.value_index(&[atom])
            .and_then(|i| self.stack[i].1.clone())
    }
    /// Scope.getAny: the newest of several atoms.
    pub(crate) fn get_any(&self, atoms: &[Atom]) -> Option<V> {
        self.reads.set(self.reads.get() + 1);
        self.value_index(atoms)
            .and_then(|i| self.stack[i].1.clone())
    }
    /// Whether the atom has an entry (even a null one).
    fn has(&self, atom: Atom) -> bool {
        self.reads.set(self.reads.get() + 1);
        self.value_index(&[atom]).is_some()
    }
    /// Move the current frame's value for `atom` out, leaving
    /// the same tombstone `set_entry(atom, None)` leaves (so a
    /// split-frame take merged back deletes the parent entry
    /// positionally, exactly as that deletion does, and the
    /// write is logged for a memoised custom rule's delta).
    /// For a term rule's action, whose frame pops right after:
    /// `get` there deep-cloned the value (the hasitem grammar's
    /// pair list, then the whole group list again at the top)
    /// only for the frame to discard the original. Counts as
    /// a read like `get`: the value moved out depends on what
    /// the caller left in the frame, so a custom rule taking
    /// one must not be memoised by position alone.
    fn take(&mut self, atom: Atom) -> Option<V> {
        self.reads.set(self.reads.get() + 1);
        let i = self.value_index(&[atom])?;
        self.log_write(atom);
        let (_, value) =
            std::mem::replace(&mut self.stack[i], (Key::Frame(0), None));
        value
    }
}

/// A rule: a term with an action, or hand-written parsing.
/// The custom flag is whether it can write the scope (see
/// [`Grammar::put_custom_pure`]).
enum Rule<V> {
    Term(Term<V>, Rc<dyn Fn(&mut State<V>) -> Option<V>>),
    Custom(Rc<dyn Fn(&mut State<V>) -> Option<V>>, bool),
}

pub(crate) enum Term<V> {
    Seq(Vec<Term<V>>),
    Alt(Vec<Term<V>>),
    Opt(Box<Term<V>>),
    Repeated {
        rule: RuleId,
        list: Atom,
        min: usize,
    },
    RepeatedSep {
        rule: RuleId,
        list: Atom,
        sep: Box<Term<V>>,
        min: usize,
        trailing: bool,
    },
    Look(Box<Term<V>>, bool),
    Marker(Atom, V),
    Cut,
    Empty,
    Fail(Reason),
    Named {
        rule: RuleId,
        store: Atom,
    },
    /// StringReaderTerms.TerminalCharacters: one of `values` (or `accept`).
    Chars {
        values: Vec<char>,
        accept: Option<fn(char) -> bool>,
    },
    /// StringReaderTerms.TerminalWord.
    Word(String),
}

pub(crate) fn seq<V>(t: Vec<Term<V>>) -> Term<V> {
    Term::Seq(t)
}
pub(crate) fn alt<V>(t: Vec<Term<V>>) -> Term<V> {
    Term::Alt(t)
}
pub(crate) fn opt<V>(t: Term<V>) -> Term<V> {
    Term::Opt(Box::new(t))
}
pub(crate) fn ch<V>(c: char) -> Term<V> {
    Term::Chars {
        values: vec![c],
        accept: None,
    }
}

/// Dictionary: named rules, with forward references.
pub(crate) struct Grammar<V> {
    names: Vec<Atom>,
    rules: Vec<Option<Rule<V>>>,
    pub(crate) top: RuleId,
}
impl<V: Value> Grammar<V> {
    pub(crate) fn new() -> Self {
        Self {
            names: Vec::new(),
            rules: Vec::new(),
            top: 0,
        }
    }
    /// Dictionary.forward / getOrCreateEntry.
    pub(crate) fn id(&mut self, name: Atom) -> RuleId {
        if let Some(i) = self.names.iter().position(|n| *n == name) {
            return i;
        }
        self.names.push(name);
        self.rules.push(None);
        self.names.len() - 1
    }
    fn put(&mut self, name: Atom, rule: Rule<V>) -> RuleId {
        let id = self.id(name);
        assert!(self.rules[id].is_none(), "Trying to override rule: {name}");
        self.rules[id] = Some(rule);
        id
    }
    pub(crate) fn put_term(
        &mut self,
        name: Atom,
        term: Term<V>,
        action: impl Fn(&mut State<V>) -> Option<V> + 'static,
    ) -> RuleId {
        self.put(name, Rule::Term(term, Rc::new(action)))
    }
    pub(crate) fn put_custom(
        &mut self,
        name: Atom,
        f: impl Fn(&mut State<V>) -> Option<V> + 'static,
    ) -> RuleId {
        self.put(name, Rule::Custom(Rc::new(f), true))
    }
    /// A custom rule that never writes the scope — directly or
    /// through a rule it parses — and leaves the frame stack
    /// balanced (the hasitem key/val/junk scans: input and
    /// cursor only). `parse_with` otherwise clones the whole
    /// live scope stack before every custom execution so a
    /// failure can undo its writes, and logs writes for the
    /// memoised delta; for a pure rule both are the identity
    /// (a failure restores exactly what was there, the delta
    /// is empty), so it skips the clone and the logging. It
    /// may still read the scope: the read check that keeps a
    /// scope-reading custom rule unmemoised applies as usual.
    fn put_custom_pure(
        &mut self,
        name: Atom,
        f: impl Fn(&mut State<V>) -> Option<V> + 'static,
    ) -> RuleId {
        self.put(name, Rule::Custom(Rc::new(f), false))
    }
    /// Dictionary.named: parse the rule and store it under its own name.
    pub(crate) fn named(&mut self, name: Atom) -> Term<V> {
        let rule = self.id(name);
        Term::Named { rule, store: name }
    }
    /// Dictionary.namedWithAlias.
    fn named_as(&mut self, name: Atom, store: Atom) -> Term<V> {
        let rule = self.id(name);
        Term::Named { rule, store }
    }

    /// Grammar.parseForCommands: parse at the reader's cursor; on failure
    /// the first error stored at the furthest position.
    pub(crate) fn parse_for_commands(&self, reader: &mut Reader) -> CmdResult<V> {
        self.parse_for_commands_with(reader, None)
    }
    /// parse_for_commands with a context value the rules can read (`ctx`).
    pub(crate) fn parse_for_commands_with(
        &self,
        reader: &mut Reader,
        ctx: Option<&dyn std::any::Any>,
    ) -> CmdResult<V> {
        let mut state = State::new(self, reader.string, reader.cursor);
        state.ctx = ctx;
        let result = state.parse_top();
        // A custom rule may leave the cursor past the input or
        // mid-character; hand the caller back a cursor it can
        // slice with, never one that panics its next read.
        reader.cursor = floor_boundary(reader.string, state.cursor);
        match result {
            Some(v) => Ok(v),
            None => Err(state.first_error()),
        }
    }
    /// Grammar.parseForSuggestions. No production caller
    /// (`item` uses `parse_for_suggestions_with`); test-only.
    #[cfg(test)]
    pub(crate) fn parse_for_suggestions(&self, builder: &mut SuggestionsBuilder) {
        self.parse_for_suggestions_with(builder, None)
    }
    pub(crate) fn parse_for_suggestions_with(
        &self,
        builder: &mut SuggestionsBuilder,
        ctx: Option<&dyn std::any::Any>,
    ) {
        let mut state = State::new(self, builder.input, builder.start);
        state.collect_suggestions = true;
        state.ctx = ctx;
        state.parse_top();
        if state.errors.is_empty() {
            return;
        }
        let mut offset = builder.offset(state.last_cursor.max(0) as usize);
        for (sugg, _) in &state.errors {
            match sugg {
                Sugg::Empty => {}
                Sugg::Values(v) => offset.suggest_matching(v.iter().map(String::as_str)),
                Sugg::Resources(ids) => args::suggest_resources(&mut offset, ids.iter(), ""),
            }
        }
        builder.add(offset);
    }
}

/// CachedParseState over a string (StringReaderParserState) with a
/// LongestOnly error collector.
pub(crate) struct State<'g, V> {
    grammar: &'g Grammar<V>,
    input: &'g str,
    pub(crate) cursor: usize,
    /// Memoised rule results per position, with whether executing
    /// the rule fired a cut and the scope entries a custom rule
    /// left in the caller's frame. A cache hit must replay both,
    /// or an enclosing alternative would backtrack past a cut the
    /// first execution committed to, and a hit after a backtrack
    /// would lose scope writes a re-execution would redo.
    cache: HashMap<(usize, RuleId), CacheEntry<V>, FxBuildHasher>,
    pub(crate) scope: Scope<V>,
    controls: Vec<bool>,
    /// The alternative control currently in force, inherited by rules a
    /// custom rule or action parses through `parse`.
    active_control: usize,
    /// How many silent (lookahead) parses enclose the current one.
    /// Errors stored while this is non-zero are dropped: a lookahead is
    /// speculative, so its failures are neither the parse error nor
    /// completion suggestions.
    silent_depth: usize,
    /// Cuts fired against each live alternative control (parallel
    /// to `controls`), plus cuts fired with no alternative in
    /// force. A rule's memo entry records only cuts against the
    /// control it was entered under: a cut inside an alternative
    /// nested in the rule commits that alternative alone, so
    /// replaying it into the caller's alternative on a cache hit
    /// would stop backtracking a re-execution would allow.
    control_cuts: Vec<usize>,
    unbound_cuts: usize,
    errors: Vec<(Sugg, Reason)>,
    /// Whether stored errors' suggestions will be read. Only
    /// `parse_for_suggestions_with` reads them; a command parse
    /// reports the first error's reason alone, so building the
    /// terminals' suggestion lists there (a `Vec<String>` plus
    /// `Rc` per failed speculative terminal — every `ch('{')`
    /// a bare hasitem group backtracks over) is pure allocation.
    collect_suggestions: bool,
    last_cursor: isize,
    /// Current rule-recursion depth, bounded by `MAX_DEPTH` so a crafted
    /// deeply nested value (SNBT compound/list or a JSON text component's
    /// `extra` chain) fails to parse instead of overflowing the stack.
    depth: usize,
    /// How many times the depth bound has cut a parse short. A
    /// result whose execution overlapped a cut may be a failure
    /// only because of the bound, so it must not be memoised: a
    /// later, shallower parse of the same rule at the same
    /// position could succeed. Counting cuts (rather than a
    /// sticky flag) keeps memoisation alive for rules executed
    /// after a recovered deep branch: one crafted deeply nested
    /// value must not disable the cache for the rest of the
    /// parse, re-executing every later rule (and re-storing its
    /// errors) at each alternative that reaches it.
    depth_cuts: usize,
    /// Where the depth bound first cut the parse. The bound stores
    /// no collector error (a speculative deep branch must not clear
    /// shallower suggestions), so `first_error` falls back to this
    /// position instead of reporting an unpositioned failure.
    depth_cut_at: Option<usize>,
    /// Furthest cursor a failed rule reached before being rewound
    /// to its mark (a failed rule consumes nothing, as a memoised
    /// failure leaves the cursor at the mark). `first_error`'s
    /// no-collector fallback reports this position, so rewinding
    /// does not lose where the parse actually got to.
    failure_cursor: Option<usize>,
    /// Context for the rules (e.g. the registries a lookup checks).
    pub(crate) ctx: Option<&'g dyn std::any::Any>,
}
/// The deepest rule nesting the parser accepts. A level of SNBT nesting costs
/// about four rules: 256 takes 63 nested compounds, 36 levels of a text
/// component's `extra` list, or 13 containers in an item in a container. It
/// stays under the stack overflow of a 2 MiB thread (the server thread's,
/// Rust's default) in a debug build, where frames are largest: 384 overflows.
const MAX_DEPTH: usize = 256;
const UNBOUND: usize = usize::MAX;

/// One memoised rule result: the value and end cursor (or the
/// failure), whether executing it fired a cut, and the scope
/// delta to replay on a hit — `(atom, entry)` pairs in
/// [`Scope::frame_entry`]'s encoding, empty for term rules
/// (whose frame pops) and failures (whose writes are undone).
type CacheEntry<V> = (Option<(V, usize)>, bool, Vec<(Atom, Option<Option<V>>)>);

/// FxHash-style hasher for the memo cache. Every `parse_with`
/// (each named/repeated/top rule, per candidate entity on the
/// hasitem path and per node on the item/SNBT paths) hashes its
/// `(cursor, rule)` key for the lookup and again for the insert;
/// the default SipHash is built to resist attacker-chosen keys,
/// but these keys are internal — a byte offset into the input
/// and a grammar rule index, neither chosen to collide — so its
/// per-lookup cost bought nothing here. A rotate-multiply mix
/// spreads the sequential offsets/rule ids the parser actually
/// produces just as evenly for this table.
#[derive(Default)]
struct FxHasher {
    hash: usize,
}
impl FxHasher {
    #[inline]
    fn add(&mut self, word: usize) {
        // The FxHash constant (a large odd number, golden-ratio
        // derived on 64-bit; truncated on 32-bit).
        const K: usize = 0x517c_c1b7_2722_0a95_u64 as usize;
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(K);
    }
}
impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash as u64
    }
    fn write(&mut self, bytes: &[u8]) {
        // The cache key hashes through `write_usize` (a tuple of
        // two `usize`s); this byte path only keeps the hasher
        // correct for any other key shape, chunking like FxHash.
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(
                chunk.try_into().expect("8-byte chunk"),
            ) as usize);
        }
        for &byte in chunks.remainder() {
            self.add(byte as usize);
        }
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n);
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n as usize);
        // Keep the high half in the mix on 32-bit targets.
        #[cfg(target_pointer_width = "32")]
        self.add((n >> 32) as usize);
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(n as usize);
    }
}
type FxBuildHasher = BuildHasherDefault<FxHasher>;

/// Clamp a cursor into `input` on a char boundary. Callers and
/// custom rules can hand in a cursor past the end or inside a
/// multi-byte character; every slice/peek downstream assumes a
/// boundary, so an unclamped cursor panics the server thread
/// instead of failing the parse.
fn floor_boundary(input: &str, cursor: usize) -> usize {
    let mut cursor = cursor.min(input.len());
    while cursor > 0 && !input.is_char_boundary(cursor) {
        cursor -= 1;
    }
    cursor
}

/// End of the unquoted token at `mark` when it is decidable
/// from ASCII bytes alone, for the `Word` terminal's fast
/// path: the byte at `mark` is ASCII non-whitespace (so the
/// whitespace skip is the identity and `mark` is a boundary),
/// or `mark` is exactly the end of input (the token is
/// empty), and the token's ASCII run — alphanumerics plus
/// `_-.+`, exactly `Reader::is_allowed_in_unquoted` restricted
/// to ASCII, where Java's letter-or-digit is `[A-Za-z0-9]` —
/// is terminated by ASCII or the end of input. A non-ASCII
/// terminator returns `None`: it may itself be a Java
/// letter/digit extending the token (`goé`), so only the
/// reader path can decide where that token ends. Whitespace,
/// a non-ASCII first byte, and a cursor past the end also
/// return `None` for the unchanged slow path.
fn ascii_unquoted_token_end(input: &str, mark: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    if mark == bytes.len() {
        return Some(mark);
    }
    let &b = bytes.get(mark)?;
    if b >= 0x80 || matches!(b, 0x09..=0x0d | 0x1c..=0x20) {
        return None;
    }
    let mut end = mark;
    while let Some(&b) = bytes.get(end) {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+') {
            end += 1;
        } else {
            break;
        }
    }
    bytes.get(end).is_none_or(|b| *b < 0x80).then_some(end)
}

/// Whether executing `term` can write an atom into the current
/// frame: a `Marker`/`Named` store or a repeated term's list,
/// possibly nested in a sequence/alternative/optional (a
/// lookahead restores its writes itself, so it never leaks).
/// Terminals, cuts and failures write nothing, and a rule parsed
/// through `Named` is already counted by its store (a failed
/// custom rule's own writes are undone by `parse_with`). Lets
/// `RepeatedSep` skip its per-iteration scope snapshot for the
/// common write-free separator (`ch(',')`).
fn term_writes_scope<V>(term: &Term<V>) -> bool {
    match term {
        Term::Seq(items) | Term::Alt(items) => items.iter().any(term_writes_scope),
        Term::Opt(t) => term_writes_scope(t),
        Term::Look(..) => false,
        Term::Repeated { .. }
        | Term::RepeatedSep { .. }
        | Term::Marker(..)
        | Term::Named { .. } => true,
        Term::Cut
        | Term::Empty
        | Term::Fail(_)
        | Term::Chars { .. }
        | Term::Word(_) => false,
    }
}
impl<'g, V: Value> State<'g, V> {
    fn new(grammar: &'g Grammar<V>, input: &'g str, cursor: usize) -> Self {
        Self {
            grammar,
            input,
            cursor: floor_boundary(input, cursor),
            cache: HashMap::default(),
            scope: Scope::new(),
            controls: Vec::new(),
            active_control: UNBOUND,
            silent_depth: 0,
            control_cuts: Vec::new(),
            unbound_cuts: 0,
            errors: Vec::new(),
            collect_suggestions: false,
            last_cursor: -1,
            depth: 0,
            depth_cuts: 0,
            depth_cut_at: None,
            failure_cursor: None,
            ctx: None,
        }
    }
    pub(crate) fn reader(&self) -> Reader<'g> {
        Reader {
            string: self.input,
            // `cursor` is public, so a custom rule may have left
            // it past the end or mid-character; never hand out a
            // reader whose next slice panics.
            cursor: floor_boundary(self.input, self.cursor),
        }
    }
    pub(crate) fn set_reader(&mut self, r: &Reader) {
        self.cursor = floor_boundary(self.input, r.cursor);
    }
    fn discard_shorter(&mut self, cursor: usize) {
        // Error/suggestion positions are sliced with downstream;
        // keep them on a char boundary inside the input even when
        // a custom rule stored or moved to an invalid cursor.
        let cursor = floor_boundary(self.input, cursor);
        if cursor as isize > self.last_cursor {
            self.last_cursor = cursor as isize;
            self.errors.clear();
        }
    }
    /// ErrorCollector.store.
    pub(crate) fn store(&mut self, cursor: usize, sugg: Sugg, reason: Reason) {
        if self.silent_depth > 0 {
            return;
        }
        // Compare the floored position `discard_shorter` recorded,
        // not the raw one: a store past the end or mid-character
        // otherwise advanced `last_cursor` (clearing earlier
        // errors) and then dropped its own entry as unequal.
        let cursor = floor_boundary(self.input, cursor);
        self.discard_shorter(cursor);
        if cursor as isize == self.last_cursor {
            self.errors.push((sugg, reason));
        }
    }
    fn store_at_mark(&mut self, reason: Reason) {
        self.store(self.cursor, Sugg::Empty, reason);
    }
    /// Whether `store` would keep an entry filed at `cursor`:
    /// not silent, and not shallower than the furthest error
    /// already filed (an entry at exactly that position is
    /// kept beside it). Mirrors `store` exactly, so callers
    /// that must allocate the suggestion list / reason (the
    /// terminals' joined literal, a cloned word or reason, a
    /// formatted unknown-rule message) can skip building one
    /// the longest-only collector would drop on arrival —
    /// the common case for an alternative that fails
    /// shallower than a branch already tried.
    fn store_would_keep(&self, cursor: usize) -> bool {
        self.silent_depth == 0
            && floor_boundary(self.input, cursor) as isize >= self.last_cursor
    }
    fn cut_count(&self, control: usize) -> usize {
        if control == UNBOUND {
            self.unbound_cuts
        } else {
            self.control_cuts.get(control).copied().unwrap_or(0)
        }
    }
    /// A cut fired against `control`: commit that alternative
    /// (if any) and count it against that control alone, so an
    /// enclosing rule's memo entry records it only when the rule
    /// was entered under the same control. Silent (lookahead)
    /// cuts commit their alternative but are not counted: they
    /// must not mark a rule started outside the lookahead.
    fn fire_cut(&mut self, control: usize, count: bool) {
        if count {
            if control == UNBOUND {
                self.unbound_cuts += 1;
            } else if let Some(n) = self.control_cuts.get_mut(control) {
                *n += 1;
            }
        }
        if let Some(committed) = self.controls.get_mut(control) {
            *committed = true;
        }
    }
    fn parse_top(&mut self) -> Option<V> {
        // The only callers (`parse_for_commands_with`,
        // `parse_for_suggestions_with`) build a fresh `State`,
        // call this once, and drop it keeping only the result
        // or the errors, so memoising the top result cloned
        // it whole (for hasitem, every group/pair string; for
        // a writing custom top rule, its scope delta too)
        // into a cache entry no later parse in this `State`
        // can hit. Rules nested inside it memoise as usual:
        // they are the ones alternatives revisit.
        let r = self.parse_with(
            self.grammar.top,
            self.active_control,
            self.silent_depth > 0,
            false,
        );
        if r.is_some() {
            self.discard_shorter(self.cursor);
        }
        r
    }
    fn first_error(&self) -> CommandError {
        if let Some((_, reason)) = self.errors.first() {
            return match reason {
                Reason::Delayed(key, args) => {
                    let args: Vec<&dyn std::fmt::Display> =
                        args.iter().map(|a| a as &dyn std::fmt::Display).collect();
                    let mut error = CommandError::tr_at(
                        key,
                        &args,
                        &Reader {
                            string: self.input,
                            cursor: self.last_cursor.max(0) as usize,
                        },
                    );
                    // The Chars/Word terminals file Brigadier's
                    // `BuiltInExceptions.literalIncorrect`; type
                    // identity, not just the key, is what vanilla
                    // callers (and the chat UI's summary) compare,
                    // as the literal-node and SNBT paths already
                    // preserve. Dropping it here made a packrat
                    // terminal failure a different exception type
                    // from every other literal failure.
                    error.literal_incorrect = *key == "argument.literal.incorrect";
                    error
                }
                Reason::Error(e) => e.clone(),
            };
        }
        // No collector entry: an action returned None without
        // storing an error, or the depth bound cut the parse
        // before any terminal failed. Still report a positioned
        // error (input + cursor), or the command layer shows a
        // context-free failure at position 0 for a value typed
        // deep into the command.
        let (message, cursor) = match self.depth_cut_at {
            Some(at) => ("Failed to parse: nesting too deep", at),
            // A failed rule is rewound to its mark, so the cursor
            // alone no longer says how far the parse got; the
            // recorded failure position does.
            None => (
                "Failed to parse",
                floor_boundary(
                    self.input,
                    self.failure_cursor.unwrap_or(self.cursor),
                ),
            ),
        };
        CommandError::at(
            horizon_client_core::text::Text::literal(message),
            &Reader {
                string: self.input,
                cursor,
            },
        )
    }
    /// CachedParseState.parse: a named rule, memoised per position.
    /// Inherits the enclosing alternative's control and silence, so a
    /// cut or a lookahead reaches rules a custom rule parses itself.
    pub(crate) fn parse(&mut self, rule: RuleId) -> Option<V> {
        let control = self.active_control;
        let silent = self.silent_depth > 0;
        self.parse_with(rule, control, silent, true)
    }
    fn parse_with(
        &mut self,
        rule: RuleId,
        control: usize,
        silent: bool,
        cache_result: bool,
    ) -> Option<V> {
        // A custom rule/action may have assigned the public cursor
        // directly; memoise and slice only from a valid position.
        self.cursor = floor_boundary(self.input, self.cursor);
        let mark = self.cursor;
        // Borrow the entry instead of cloning it whole: the
        // clone allocated a fresh delta `Vec` (and cloned the
        // value into it) on every hit, only to move the delta
        // entries into the scope and drop the vector. The scope
        // and the cache are disjoint fields, so the delta can
        // replay by reference — each entry still clones its own
        // value into the scope, leaving the stored delta intact
        // for the next hit — and only the returned value clones.
        if let Some((entry, cut, delta)) = self.cache.get(&(mark, rule)) {
            let cut = *cut;
            let hit = match entry {
                None => None,
                Some((v, after)) => {
                    let hit = (v.clone(), *after);
                    for (atom, entry) in delta {
                        self.scope.set_entry(*atom, entry.clone());
                    }
                    Some(hit)
                }
            };
            if cut {
                // Commit the enclosing alternative, silent or not:
                // a bound control under a lookahead is an alternative
                // inside that lookahead (`Term::Look` resets the
                // control to UNBOUND, so an outside alternative is
                // never reachable here), and a direct execution's
                // `Term::Cut` commits it — a cache hit must not
                // backtrack where executing would not. Count the
                // replayed cut only when not silent, mirroring
                // `Term::Cut`: an enclosing rule that fails through
                // this hit is itself memoised, and without the count
                // its entry would record no cut, so a later
                // alternative hitting that entry would backtrack
                // past a cut already committed to; but a speculative
                // lookahead cut must not mark a rule started outside
                // the lookahead as cut.
                self.fire_cut(control, !silent && self.silent_depth == 0);
            }
            // The delta replay above put the custom rule's
            // scope writes back into this caller's frame, as
            // re-executing it would; a backtrack since the
            // first execution may have undone them.
            return match hit {
                None => None,
                Some((v, after)) => {
                    self.cursor = floor_boundary(self.input, after);
                    Some(v)
                }
            };
        }
        if self.depth >= MAX_DEPTH {
            self.depth_cuts += 1;
            // A speculative (lookahead) cut is not the parse's
            // failure position.
            if self.depth_cut_at.is_none() && !silent && self.silent_depth == 0 {
                self.depth_cut_at = Some(mark);
            }
            return None;
        }
        let was_silent = silent || self.silent_depth > 0;
        if silent {
            self.silent_depth += 1;
        }
        // An unbound or out-of-range rule id (a forward reference never
        // defined, or a fabricated `RuleId`) fails the parse instead of
        // panicking the server thread. The error is positioned at the
        // mark like every other failure: `first_error` returns a stored
        // `Reason::Error` as-is, so an unpositioned one would lose the
        // input and cursor `store_at_mark` filed it under.
        let Some(rule_def) = self.grammar.rules.get(rule) else {
            if self.store_would_keep(mark) {
                self.store_at_mark(Reason::Error(CommandError::at(
                    horizon_client_core::text::Text::literal(format!(
                        "Unknown rule id {rule}"
                    )),
                    &Reader {
                        string: self.input,
                        cursor: mark,
                    },
                )));
            }
            if silent {
                self.silent_depth -= 1;
            }
            return None;
        };
        let cuts_before = self.cut_count(control);
        let depth_cuts_before = self.depth_cuts;
        let reads_before = self.scope.reads.get();
        let prev_control = self.active_control;
        self.active_control = control;
        // A custom rule has no frame of its own: its scope writes
        // land in the caller's frame, so a failed one must undo
        // them exactly as the backtracking terms do, or a caller
        // continuing after `parse` reads atoms from a rule that
        // never matched. (A term rule's frame pop already
        // discards its writes.) A pure custom rule writes
        // nothing, so its snapshot restore would be the identity
        // and is skipped — the hasitem key/val/junk scans run
        // per pair and cloned the live stack each time.
        let is_custom = matches!(rule_def, Some(Rule::Custom(..)));
        let custom_writes = matches!(rule_def, Some(Rule::Custom(_, true)));
        let custom_scope = custom_writes.then(|| self.scope.snapshot());
        // Log scope writes for the memoised delta (writing
        // custom rules only: a term rule's frame pops, so it
        // leaves no writes in the caller's frame to replay, and
        // a pure custom rule's delta is empty by construction).
        let scope_mark = self.scope.top_marker;
        let writes_mark = self.scope.writes.len();
        if custom_writes {
            self.scope.tracking.push(scope_mark);
        }
        self.depth += 1;
        let result = match rule_def.as_ref() {
            // No `Rc` clone per execution: `term`/`action`/`f`
            // are borrowed from the grammar for `'g`, outliving
            // this `&mut self` borrow, and an action or custom
            // rule re-entering `parse` still only ever holds
            // the grammar by shared reference, so nothing it
            // does can invalidate the borrow mid-call.
            Some(Rule::Term(term, action)) => {
                self.scope.push_frame();
                let ok = self.term(term, control, silent);
                let r = if ok { (**action)(self) } else { None };
                self.scope.pop_frame();
                r
            }
            Some(Rule::Custom(f, _)) => (**f)(self),
            None => {
                if self.store_would_keep(mark) {
                    let name = self.grammar.names[rule];
                    self.store_at_mark(Reason::Error(CommandError::at(
                        horizon_client_core::text::Text::literal(format!(
                            "Unbound rule {name}"
                        )),
                        &Reader {
                            string: self.input,
                            cursor: mark,
                        },
                    )));
                }
                None
            }
        };
        self.depth -= 1;
        // Clamp before memoising/returning, so neither the cache
        // entry nor the caller's next term inherits an invalid
        // cursor a custom rule or action assigned.
        self.cursor = floor_boundary(self.input, self.cursor);
        if result.is_none() {
            // A failed rule consumes nothing: a memoised failure
            // leaves the cursor at the mark, so a first execution
            // that kept its progress (a term sequence that matched
            // a prefix, a custom rule that advanced, an action
            // returning None after its term matched) would make
            // the same parse order-dependent for any caller not
            // wrapped in Seq/Alt/Opt backtracking — the terminals'
            // rule, one level up. The reached position is kept
            // for `first_error`'s fallback.
            if !was_silent
                && self.failure_cursor.is_none_or(|at| self.cursor > at)
            {
                self.failure_cursor = Some(self.cursor);
            }
            self.cursor = mark;
            if let Some(scope) = custom_scope {
                self.scope.restore(scope);
            }
        }
        self.active_control = prev_control;
        if silent {
            self.silent_depth -= 1;
        }
        // Whether this execution memoises at all, decided
        // before the scope delta below is built: the delta is
        // only ever read by a cache hit, so building it for an
        // execution that stays uncached (silent, depth-cut, or
        // scope-reading, per the next comment) cloned every
        // written entry out of the frame only to drop the
        // vector with the entry that was never inserted.
        let will_cache = cache_result
            && self.depth_cuts == depth_cuts_before
            && !was_silent
            && (!is_custom || self.scope.reads.get() == reads_before);
        // The scope delta a cache hit replays: every atom this
        // custom rule wrote in the caller's frame, at the entry
        // it finally left there (writes backtracked away inside
        // the rule were truncated from the log by `restore`, so
        // they cannot resurrect). A rule that left the frame
        // unbalanced has no caller frame to describe, so it
        // memoises no delta.
        let mut delta = Vec::new();
        if custom_writes {
            self.scope.tracking.pop();
            if will_cache
                && result.is_some()
                && self.scope.top_marker == scope_mark
            {
                for (marker, atom) in &self.scope.writes[writes_mark..] {
                    if *marker == scope_mark
                        && !delta.iter().any(|(a, _)| a == atom)
                    {
                        delta.push((*atom, self.scope.frame_entry(*atom)));
                    }
                }
            }
            if self.scope.tracking.is_empty() {
                self.scope.writes.clear();
            }
        }
        // A silent execution stored no errors, so memoising it would
        // make a later non-silent parse at this position lose its
        // error and suggestions; leave it uncached to re-run. The
        // same holds for an execution a depth cut overlapped, but
        // only that execution: rules run after the deep branch
        // recovered memoise normally. A custom rule that read the
        // scope likewise stays uncached: it has no frame of its
        // own, so the atoms it read were its caller's (a `Marker`
        // in the enclosing alternative), and a hit at this position
        // under a different marker would return the value the
        // first context produced. (A term rule's action reads only
        // its own fresh frame, set deterministically by its term,
        // so term rules memoise as before; a scope-reading custom
        // nested in one re-runs whenever the term itself does, and
        // the term's result is a function of position alone.)
        // `cache_result` is false only for `parse_top` (see
        // there): its entry could never be hit, so cloning
        // the result into it was pure allocation.
        if will_cache {
            let entry = result.clone().map(|v| (v, self.cursor));
            let cut = self.cut_count(control) > cuts_before;
            self.cache.insert((mark, rule), (entry, cut, delta));
        }
        result
    }
    fn skip_whitespace(&mut self) {
        // Identity fast path: an ASCII non-whitespace byte at
        // the cursor is a char boundary `Reader::skip_whitespace`
        // returns on immediately, so building the floored reader
        // (and re-flooring the cursor) buys nothing. The byte
        // ranges are exactly that reader's ASCII whitespace set;
        // anything else (whitespace, a multi-byte lead or
        // continuation byte, past the end) takes the reader path,
        // which also clamps an invalid cursor as before.
        if let Some(&b) = self.input.as_bytes().get(self.cursor)
            && b < 0x80
            && !matches!(b, 0x09..=0x0d | 0x1c..=0x20)
        {
            return;
        }
        let mut r = self.reader();
        r.skip_whitespace();
        self.cursor = r.cursor;
    }
    /// File a `Chars` terminal's literal-incorrect failure at
    /// `cursor` (the caller has checked silence and
    /// `store_would_keep`): the joined `a|b|c` reason in one
    /// allocation instead of a String per char plus a Vec to
    /// join them, and the suggestion list only when a
    /// suggestions parse will read it. One owner for the fast
    /// and slow terminal paths, so their stores cannot drift.
    fn store_chars_failure(&mut self, cursor: usize, values: &[char]) {
        let mut joined = String::with_capacity(values.len() * 2);
        for (i, c) in values.iter().enumerate() {
            if i > 0 {
                joined.push('|');
            }
            joined.push(*c);
        }
        let sugg = if self.collect_suggestions {
            Sugg::Values(Rc::new(values.iter().map(char::to_string).collect()))
        } else {
            Sugg::Empty
        };
        self.store(
            cursor,
            sugg,
            Reason::Delayed("argument.literal.incorrect", vec![joined]),
        );
    }
    /// File a `Word` terminal's literal-incorrect failure at
    /// `cursor` (the caller has checked silence and
    /// `store_would_keep`): the suggestion list only when a
    /// suggestions parse will read it, as in
    /// `store_chars_failure`. One owner for the fast and slow
    /// terminal paths, so their stores cannot drift.
    fn store_word_failure(&mut self, cursor: usize, word: &str) {
        let sugg = if self.collect_suggestions {
            Sugg::Values(Rc::new(vec![word.to_owned()]))
        } else {
            Sugg::Empty
        };
        self.store(
            cursor,
            sugg,
            Reason::Delayed("argument.literal.incorrect", vec![word.to_owned()]),
        );
    }
    // The term borrow is only for this call, not `'g` (the
    // grammar/input lifetime): tying it to `'g` made a direct
    // `term(&ch('a'), ..)` on a temporary term fail to compile
    // (E0716) whenever the state was used afterwards, which is
    // exactly how the terminal/collector tests drive it.
    fn term(&mut self, term: &Term<V>, control: usize, silent: bool) -> bool {
        match term {
            Term::Seq(items) => {
                let mark = self.cursor;
                for t in items {
                    if !self.term(t, control, silent) {
                        self.cursor = mark;
                        return false;
                    }
                }
                true
            }
            Term::Alt(items) => {
                self.controls.push(false);
                self.control_cuts.push(0);
                let ctl = self.controls.len() - 1;
                let mark = self.cursor;
                // A write-free alternative (terminals/cuts/looks
                // only: no Marker/Named/Repeated, so nothing can
                // read or write the scope — a lookahead restores
                // its own writes) needs no split frame, snapshot
                // clone of the live scope stack, or merge: those
                // are the identity when nothing was written, and
                // cloning the stack per speculative alternative
                // is pure waste. The cut control below still
                // commits exactly as in the writing path.
                let writes = items.iter().any(term_writes_scope);
                if writes {
                    self.scope.split_frame();
                }
                // Restore point for a failed alternative: clearing values
                // alone left its newly added atoms in the split frame,
                // so `has` saw them and merge_frame copied them (as
                // None) into the parent frame. The point is three
                // integers, not a cloned stack (see
                // `Scope::split_restore_point`).
                let split = writes.then(|| self.scope.split_restore_point());
                let mut ok = false;
                for t in items {
                    if self.term(t, ctl, silent) {
                        if writes {
                            self.scope.merge_frame();
                        }
                        ok = true;
                        break;
                    }
                    if let Some(split) = split {
                        self.scope.restore_split(split);
                    }
                    self.cursor = mark;
                    if self.controls[ctl] {
                        break;
                    }
                }
                if !ok && writes {
                    self.scope.pop_frame();
                }
                self.controls.pop();
                self.control_cuts.pop();
                ok
            }
            Term::Opt(t) => {
                let mark = self.cursor;
                // As in Alt: a write-free term cannot leak scope
                // writes, so it needs no snapshot clone to undo.
                let before = term_writes_scope(t).then(|| self.scope.snapshot());
                if !self.term(t, control, silent) {
                    // Backtrack the scope with the cursor: writes from
                    // the failed attempt (Marker/Named/Repeated) must
                    // not leak into the enclosing rule's action.
                    if let Some(before) = before {
                        self.scope.restore(before);
                    }
                    self.cursor = mark;
                }
                true
            }
            Term::Repeated { rule, list, min } => {
                let mark = self.cursor;
                // Only the below-`min` failure needs a restore
                // point (it must undo successful iterations'
                // writes); with `min == 0` that failure cannot
                // happen, so cloning the scope stack up front
                // would be pure waste on every list parse. A
                // failed iteration needs no snapshot either:
                // `parse_with` already leaves the cursor at the
                // iteration's entry and undoes the failed rule's
                // scope writes (a custom rule's snapshot restore,
                // a term rule's frame pop), while earlier
                // iterations' writes stay.
                let start_scope = (*min > 0).then(|| self.scope.snapshot());
                let mut items = Vec::new();
                loop {
                    let entry = self.cursor;
                    match self.parse_with(*rule, control, silent, true) {
                        Some(v) => {
                            items.push(v);
                            if self.cursor <= entry {
                                // Empty or backward match: repeating
                                // it would loop forever collecting
                                // unbounded items (a memoised rule
                                // can cycle the cursor between two
                                // positions it already visited).
                                break;
                            }
                        }
                        None => {
                            self.cursor = entry;
                            break;
                        }
                    }
                }
                if items.len() < *min {
                    if let Some(start_scope) = start_scope {
                        self.scope.restore(start_scope);
                    }
                    self.cursor = mark;
                    return false;
                }
                self.scope.put(list, V::list(items));
                true
            }
            Term::RepeatedSep {
                rule,
                list,
                sep,
                min,
                trailing,
            } => {
                let list_mark = self.cursor;
                // Same scope backtracking as Repeated, but only
                // where a restore can actually run: the start
                // snapshot serves the below-`min` and
                // non-trailing failures, so a `min == 0`
                // trailing list (the hasitem pair/group shape,
                // re-parsed per candidate entity) clones nothing
                // up front. The separator term writes into this
                // frame directly, so a failed separator must not
                // leak its atoms — but only a separator that can
                // write scope needs the per-iteration snapshot;
                // the common `ch(',')` cannot. A failed item
                // needs no snapshot at all, as in Repeated:
                // `parse_with` undoes its writes and cursor,
                // keeping the separator's.
                let start_scope =
                    (*min > 0 || !*trailing).then(|| self.scope.snapshot());
                let sep_writes = term_writes_scope(sep);
                let mut items = Vec::new();
                let mut first = true;
                loop {
                    let before = self.cursor;
                    let iter_scope =
                        (!first && sep_writes).then(|| self.scope.snapshot());
                    if !first && !self.term(sep, control, silent) {
                        if let Some(iter_scope) = iter_scope {
                            self.scope.restore(iter_scope);
                        }
                        self.cursor = before;
                        break;
                    }
                    let after = self.cursor;
                    match self.parse_with(*rule, control, silent, true) {
                        Some(v) => {
                            items.push(v);
                            if self.cursor <= before {
                                // Separator + rule made no net
                                // progress (or moved backward):
                                // another round would loop forever.
                                break;
                            }
                        }
                        None => {
                            if !first && !*trailing {
                                if let Some(start_scope) = start_scope {
                                    self.scope.restore(start_scope);
                                }
                                self.cursor = list_mark;
                                return false;
                            }
                            // First item failed, or a trailing
                            // separator stays consumed (with its
                            // writes): `parse_with` has already
                            // undone only the failed item attempt.
                            self.cursor = after;
                            break;
                        }
                    }
                    first = false;
                }
                if items.len() < *min {
                    if let Some(start_scope) = start_scope {
                        self.scope.restore(start_scope);
                    }
                    self.cursor = list_mark;
                    return false;
                }
                self.scope.put(list, V::list(items));
                true
            }
            Term::Look(t, positive) => {
                let mark = self.cursor;
                // A write-free lookahead (the common terminal
                // peek) writes nothing to undo, so it needs no
                // snapshot clone of the live scope stack.
                let before = term_writes_scope(t).then(|| self.scope.snapshot());
                // Speculative: silent, a cut inside must not commit
                // the enclosing alternative, and its scope writes are
                // undone whether it matched or not.
                let r = self.term(t, UNBOUND, true);
                if let Some(before) = before {
                    self.scope.restore(before);
                }
                self.cursor = mark;
                *positive == r
            }
            Term::Marker(atom, v) => {
                self.scope.put(atom, v.clone());
                true
            }
            Term::Cut => {
                self.fire_cut(control, !silent);
                true
            }
            Term::Empty => true,
            Term::Fail(reason) => {
                if !silent && self.store_would_keep(self.cursor) {
                    self.store(self.cursor, Sugg::Empty, reason.clone());
                }
                false
            }
            Term::Named { rule, store } => {
                match self.parse_with(*rule, control, silent, true) {
                    Some(v) => {
                        self.scope.put(store, v);
                        true
                    }
                    None => false,
                }
            }
            Term::Chars { values, accept } => {
                // Fast success/failure for the common terminal shape
                // (`ch('{')`, `ch(',')`, ... in every grammar):
                // an ASCII non-whitespace byte at the cursor is
                // a boundary the whitespace skip leaves alone
                // and the reader returns as that byte's char, so
                // a hit in `values` advances one byte exactly as
                // the slow path below does, without building two
                // floored readers per speculative terminal, and
                // a miss files the same failure store (below). A
                // whitespace byte is excluded even when it is in
                // `values`: the slow path skips it and reads the
                // next char, so `ch(' ')` must not match here.
                // Every other case (mismatch, whitespace,
                // multi-byte, past the end, an `accept` predicate
                // that must not be called twice) falls through
                // to the unchanged slow path, error store and
                // cursor reset included.
                if accept.is_none()
                    && let Some(&b) = self.input.as_bytes().get(self.cursor)
                    && b < 0x80
                    && !matches!(b, 0x09..=0x0d | 0x1c..=0x20)
                {
                    if values.contains(&char::from(b)) {
                        self.cursor += 1;
                        return true;
                    }
                    // Fast failure, the speculative-terminal
                    // common case (`ch('[')` on `{`, `ch(',')`
                    // on `}`): the slow path below skips no
                    // whitespace (the byte is none), reads this
                    // same char, stores the failure at this same
                    // cursor, and resets the cursor to the mark
                    // it started from — this cursor. Filing the
                    // identical store here and returning with
                    // the cursor untouched is indistinguishable,
                    // without building the floored reader or
                    // re-flooring in `skip_whitespace`. The byte
                    // is ASCII, so the cursor is a char boundary
                    // inside the input, as the store expects.
                    if !silent && self.store_would_keep(self.cursor) {
                        self.store_chars_failure(self.cursor, values);
                    }
                    return false;
                }
                if self.cursor == self.input.len() {
                    // End of input: the slow path skips no
                    // whitespace, reads nothing (an `accept`
                    // predicate is not called either), stores
                    // the failure at the end, and resets to the
                    // mark — this same cursor.
                    if !silent && self.store_would_keep(self.cursor) {
                        self.store_chars_failure(self.cursor, values);
                    }
                    return false;
                }
                let mark = self.cursor;
                self.skip_whitespace();
                let cursor = self.cursor;
                let mut r = self.reader();
                if r.can_read() {
                    let c = r.read();
                    self.cursor = r.cursor;
                    let ok = match accept {
                        Some(f) => f(c),
                        None => values.contains(&c),
                    };
                    if ok {
                        return true;
                    }
                }
                if !silent && self.store_would_keep(cursor) {
                    self.store_chars_failure(cursor, values);
                }
                // A failed terminal consumes nothing, whitespace
                // included: a memoised failure leaves the cursor at
                // the rule's mark, so a first execution that kept
                // the wrong character (or the skipped whitespace)
                // would make the same parse order-dependent for any
                // caller not wrapped in Seq/Alt/Opt backtracking.
                self.cursor = mark;
                false
            }
            Term::Word(word) => {
                let mark = self.cursor;
                // Fast path, as for Chars above: when the token
                // at the cursor is decidable from ASCII bytes
                // alone (see `ascii_unquoted_token_end`), the
                // whitespace skip is the identity, the token is
                // exactly `input[mark..end]`, and success
                // advances to `end` while failure files the
                // identical store at `mark` and consumes
                // nothing — without building the floored
                // readers or decoding each char through the
                // Java letter-or-digit check
                // `read_unquoted_string` runs per char. Every
                // other case (leading whitespace, a non-ASCII
                // token or terminator, a cursor past the end)
                // falls through to the unchanged slow path.
                if let Some(end) = ascii_unquoted_token_end(self.input, mark) {
                    if &self.input[mark..end] == word.as_str() {
                        self.cursor = end;
                        return true;
                    }
                    if !silent && self.store_would_keep(mark) {
                        self.store_word_failure(mark, word);
                    }
                    return false;
                }
                self.skip_whitespace();
                let cursor = self.cursor;
                let mut r = self.reader();
                let value = r.read_unquoted_string();
                self.cursor = r.cursor;
                if value != word {
                    if !silent && self.store_would_keep(cursor) {
                        self.store_word_failure(cursor, word);
                    }
                    // As Chars above: failure consumes nothing.
                    self.cursor = mark;
                    return false;
                }
                true
            }
        }
    }
}

/// Whether a `quantity=`/`slot=` value is an integer range:
/// upstream `ArgType::IntRange` through `args::bedrock_int_range`,
/// plus a reversed range (`5..2`), which the caller reads as an
/// empty range matching nothing rather than a syntax error.
fn bedrock_hasitem_range(value: &str) -> bool {
    args::bedrock_int_range(value).is_some()
        || value.trim().split_once("..").is_some_and(|(lo, hi)| {
            matches!(
                (
                    args::bedrock_int(lo.trim(), i32::MIN, i32::MAX),
                    args::bedrock_int(hi.trim(), i32::MIN, i32::MAX),
                ),
                (Some(lo), Some(hi)) if lo > hi
            )
        })
}

/// ASCII-lowercase without allocating when the value already is:
/// this runs for every candidate entity a `hasitem=` selector
/// tests, and the common written form is already lower-case.
/// `to_ascii_lowercase` changes only `A-Z`, so borrowing when no
/// such byte is present is exactly equivalent.
fn ascii_lowercase(value: &str) -> Cow<'_, str> {
    if value.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(value.to_ascii_lowercase())
    } else {
        Cow::Borrowed(value)
    }
}

/// Whether a `hasitem=` field value is syntactically its field's
/// type. Semantic checks (does the item exist, does the caller
/// track that location) stay with the caller; this only refuses
/// values no field of that name can hold, which the caller would
/// otherwise read as a dropped filter or an unmatched item.
fn bedrock_hasitem_value(key: &str, value: &str) -> bool {
    match key {
        // An identifier with a non-empty path, in any case (the
        // caller lower-cases): `sto ne`, `stone=foo` and
        // `minecraft:` name no item, and beside `quantity=0` an
        // unmatched item matches everyone. The borrowed split
        // is exactly the validation `parse_identifier` ran
        // before building its canonical string (an empty or
        // absent namespace already defaults to `minecraft`
        // there, so the old split of that string could only
        // re-find a non-empty namespace and this same path);
        // building the string just to split and drop it
        // allocated once per `item=` validation, on top of
        // the lower-casing `ascii_lowercase` already avoids
        // for the common lower-case spelling.
        "item" => horizon_core::identifier::Identifier::borrowed_parse_parts(
            &ascii_lowercase(value),
        )
        .is_some_and(|(_, path)| !path.is_empty()),
        "quantity" | "slot" => bedrock_hasitem_range(value),
        // The caller parses `data=` as a Java long, reads a
        // failure as no data filter at all, and reads any
        // negative value as the wildcard. Bedrock's data value
        // is an int whose only negative is that wildcard, -1:
        // `data=-2` must fail closed here instead of widening
        // to any data, and a value past `i32::MAX` names no
        // stack's data (beside `quantity=0` it would match
        // everyone).
        "data" => horizon_core::text::parse_java_long(value)
            .is_some_and(|data| (-1..=i64::from(i32::MAX)).contains(&data)),
        // Bedrock's slot-type enum, in any case (the caller
        // lower-cases). A location outside it (`slot.hotbarr`,
        // `hotbar`) holds no stacks, so beside `quantity=0` it
        // would match everyone; a listed location the caller
        // does not track yet still parses.
        "location" => {
            let location = ascii_lowercase(value);
            // Single-slot locations resolve through their one owner
            // (`EquipmentSlot::bedrock_location_name`); only the
            // aggregate locations, which name no single slot, are
            // listed here.
            matches!(
                &*location,
                "slot.armor"
                    | "slot.chest"
                    | "slot.enderchest"
                    | "slot.equippable"
                    | "slot.hotbar"
                    | "slot.inventory"
            ) || horizon_core::equipment_slot::EquipmentSlot::from_bedrock_location_name(
                &location,
            )
            .is_some()
        }
        _ => false,
    }
}

/// Parse a Bedrock selector `hasitem=` value through the packrat
/// grammar below: `{item=stone,quantity=2..,location=slot.hotbar}`
/// or a list of such groups `[{...},{...}]` (a bare unbraced group
/// is also accepted, as the old hand splitter accepted it).
/// Returns one list of trimmed, unquoted `key=value` pairs per
/// group, keys lower-cased (Bedrock selector field names are
/// case-insensitive, as the item/location values already are;
/// the caller matches keys exactly, so `ITEM=stone` must reach
/// it as `item`). Anything malformed — a piece without '=', an unknown
/// or repeated key, a group naming no `item` (the one
/// required field: `quantity=0` alone is not an absence
/// test for an unnamed item), an empty key/value, or a value
/// that is not syntactically its field's type (a non-identifier `item=`, a
/// non-range `quantity=`/`slot=`, a non-integer `data=`, an
/// unknown `location=`) — yields one empty group
/// (matches nothing) instead of silently dropping the piece and
/// targeting on the remainder: the caller reads an unparseable
/// `data=` as no data filter and an unmatched item/location
/// beside `quantity=0` as matching everyone, so a typo'd field
/// must fail here, not widen the selector. The caller
/// (`src/commands.rs`'s `hasitem_matches`, reached from
/// `selector_filter` for every candidate entity) interprets the
/// pairs and decides whether the entity matches the selector, so
/// this grammar's output directly gates command targeting.
pub fn parse_bedrock_hasitem(value: &str) -> Vec<Vec<(String, String)>> {
    // The caller re-parses the same selector value for every
    // candidate entity, consecutively, so remembering the last
    // value (trimmed, as the parse itself trims) turns each
    // repeat into one string compare and a clone of the small
    // result instead of a grammar parse plus per-field
    // validation. One entry only: no unbounded growth from
    // distinct selector strings, and an alternating pair of
    // values merely misses, exactly as uncached. The stored
    // result is never handed out, so a caller mutating its
    // copy cannot poison the next entity's groups.
    let key = value.trim();
    if let Some(cached) = BEDROCK_HASITEM_LAST.with(|last| {
        last.borrow()
            .as_ref()
            .filter(|(cached_key, _)| cached_key.as_str() == key)
            .map(|(_, groups)| groups.clone())
    }) {
        return cached;
    }
    let groups = parse_bedrock_hasitem_uncached(value);
    BEDROCK_HASITEM_LAST.with(|last| {
        *last.borrow_mut() = Some((key.to_owned(), groups.clone()));
    });
    groups
}

fn parse_bedrock_hasitem_uncached(value: &str) -> Vec<Vec<(String, String)>> {
    let trimmed = value.trim();
    let mut reader = Reader::new(trimmed);
    let parsed = BEDROCK_HASITEM.with(|g| g.parse_for_commands(&mut reader));
    // The whole value must be the hasitem shape: leftover text
    // (`{item=stone}xyz`, a second group after the first, a stray
    // `}`) means the selector was malformed, and silently keeping
    // only the parsed prefix would target entities the full
    // selector never admitted.
    let consumed_all = trimmed
        .get(reader.cursor..)
        .is_some_and(|rest| rest.trim().is_empty());
    match parsed {
        Ok(BV::List(groups)) if consumed_all && !groups.is_empty() => {
            // A real pair with an empty key or value (`{item=}`,
            // `{=stone}`) is malformed, not a field to drop:
            // dropping `item=` would leave `quantity=0` beside it
            // matching everyone. The same fail-closed rule covers
            // junk pieces (the (empty, empty) pairs), unknown
            // keys (a typo'd `quantty=0` must not be ignored
            // while `item=` beside it targets), and repeated
            // keys (which of two `item=` values wins is not the
            // selector's to guess).
            const KNOWN_KEYS: [&str; 5] =
                ["item", "quantity", "data", "location", "slot"];
            let malformed = groups.iter().any(|group| match group {
                BV::List(pairs) => {
                    // One bit per known key: this validation runs
                    // per candidate entity, so tracking repeats
                    // must not allocate a Vec<String> per group
                    // (nor a lower-cased String per pair below).
                    let mut seen: u8 = 0;
                    let bad_pair = pairs.iter().any(|pair| match pair {
                        // A key carrying shape punctuation is the
                        // bare-group fallback re-reading an unclosed
                        // braced/list shape (`{item=stone`), not a
                        // field name.
                        BV::Pair(k, v) => {
                            // A value still carrying shape
                            // punctuation, or a quote at either end
                            // (an unbalanced/stray quote the unquote
                            // in the `val` rule could not strip:
                            // `item="stone`, `item=stone"`), is
                            // malformed, not an item nobody holds:
                            // beside `quantity=0` an unmatched item
                            // matches everyone, so keeping the pair
                            // would target on a broken selector. No
                            // known key's value (item id, quantity/
                            // slot range, data, `slot.*` location)
                            // legitimately contains any of these; a
                            // properly quoted value reaches here
                            // already unquoted.
                            // Field names are case-insensitive
                            // (ASCII only, as the lower-casing this
                            // replaces was): resolve to the known
                            // key's index without allocating, so
                            // `ITEM=` beside `item=` is the repeated
                            // key it is, not an unknown one, and a
                            // non-ASCII look-alike stays unknown.
                            let known = KNOWN_KEYS
                                .iter()
                                .position(|key| key.eq_ignore_ascii_case(k));
                            let duplicate =
                                known.is_some_and(|i| seen & (1 << i) != 0);
                            if let Some(i) = known {
                                seen |= 1 << i;
                            }
                            k.is_empty()
                                || v.is_empty()
                                || k.contains(['{', '}', '[', ']', '"'])
                                || v.contains(['{', '}', '[', ']'])
                                || v.starts_with('"')
                                || v.ends_with('"')
                                || known.is_none()
                                || duplicate
                                // A value that is not its field's
                                // type at all (`data=abc` read as
                                // no filter, `item=sto ne` or
                                // `location=slot.hotbarr` beside
                                // `quantity=0` matching everyone).
                                || !known.is_some_and(|i| {
                                    bedrock_hasitem_value(KNOWN_KEYS[i], v)
                                })
                        }
                        _ => true,
                    });
                    // `item` is required in every group: a
                    // group of only modifiers (`{quantity=0}`,
                    // `{location=slot.hotbar,slot=0}`) names no
                    // item whose absence/presence could be
                    // tested, so it fails closed like the empty
                    // group instead of reaching the caller as a
                    // modifier-only filter. (`any` short-circuits
                    // on a bad pair, but then `bad_pair` alone
                    // already decides; with no bad pair `seen`
                    // holds every key. `item` is KNOWN_KEYS[0].)
                    bad_pair || seen & 1 == 0
                }
                _ => true,
            });
            if malformed {
                return vec![Vec::new()];
            }
            // Total mapping, no silent drop: the malformed check
            // above has already returned the empty-group sentinel
            // for every junk/empty pair and non-pair entry, so
            // what remains is exactly the written pairs. A
            // `filter_map` here would silently drop a piece if
            // that check ever loosened, targeting on the
            // remainder — the widening this function exists to
            // refuse.
            let mapped: Option<Vec<Vec<(String, String)>>> = groups
                .into_iter()
                .map(|group| match group {
                    BV::List(pairs) => pairs
                        .into_iter()
                        .map(|pair| match pair {
                            // Lower-case the owned key in place:
                            // `to_ascii_lowercase` allocated a
                            // second String per pair and dropped
                            // this one.
                            BV::Pair(mut k, v) => {
                                k.make_ascii_lowercase();
                                Some((k, v))
                            }
                            _ => None,
                        })
                        .collect(),
                    _ => None,
                })
                .collect();
            // `None` is unreachable while the malformed check
            // above stands; if it ever loosens, fail closed with
            // the empty-group sentinel instead of dropping the
            // piece or panicking the server thread.
            mapped.unwrap_or_else(|| vec![Vec::new()])
        }
        // Unshapeable input (including `[]`, whose empty group
        // list the caller's `all()` would vacuously accept) is
        // one empty group, which the caller reads as "no item
        // named" and matches nothing, exactly where the old
        // hand splitter landed on such input.
        _ => vec![Vec::new()],
    }
}

#[derive(Clone, Debug, PartialEq)]
enum BV {
    S(String),
    Pair(String, String),
    List(Vec<BV>),
}
impl Value for BV {
    fn list(items: Vec<Self>) -> Self {
        BV::List(items)
    }
}

/// Scan from `start` for the first byte in `stops` outside double
/// quotes; returns its index, or the input length.
fn scan_outside_quotes(input: &str, start: usize, stops: &[u8]) -> usize {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut in_quotes = false;
    while i < bytes.len() {
        match bytes[i] {
            // An escaped quote inside a quoted value does not
            // close it, so a separator after it stays quoted.
            // Clamp at the end: a trailing backslash inside an
            // unclosed quote (`item="a\`) has no escaped byte,
            // and stepping past it returned an index past the
            // input that the caller's slice panicked on.
            b'\\' if in_quotes => i = (i + 1).min(bytes.len() - 1),
            b'"' => in_quotes = !in_quotes,
            b if !in_quotes && stops.contains(&b) => break,
            _ => {}
        }
        i += 1;
    }
    i
}

fn bedrock_hasitem_grammar() -> Grammar<BV> {
    let mut g: Grammar<BV> = Grammar::new();
    // Pair key: only when an '=' precedes the next ',' / '}' / ']',
    // so a piece without '=' falls through to the junk alternative
    // (consumed here so the shape completes, then rejected as
    // malformed by `parse_bedrock_hasitem`).
    g.put_custom_pure("key", |s| {
        let end = scan_outside_quotes(s.input, s.cursor, b"=,}]");
        if s.input.as_bytes().get(end) != Some(&b'=') {
            return None;
        }
        let key = s.input[s.cursor..end].trim().to_owned();
        s.cursor = end;
        Some(BV::S(key))
    });
    // Pair value: up to ',' / '}' / ']' outside quotes (a quoted
    // item id may itself contain a separator).
    g.put_custom_pure("val", |s| {
        let end = scan_outside_quotes(s.input, s.cursor, b",}]");
        let raw = s.input[s.cursor..end].trim();
        // Unquote one surrounding pair only: `trim_matches`
        // would also strip a lone leading/trailing quote and
        // turn the malformed `"stone` into a matching `stone`.
        let val = raw
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or(raw)
            .to_owned();
        s.cursor = end;
        Some(BV::S(val))
    });
    // A piece with no '=': consumed as an (empty, empty) pair,
    // which `parse_bedrock_hasitem` rejects as malformed.
    g.put_custom_pure("junk", |s| {
        let end = scan_outside_quotes(s.input, s.cursor, b",}]");
        // A whitespace-only piece is no piece at all: after a
        // trailing comma (`{item=stone, }`) it is the gap
        // before `}`, which the closing terminal skips, exactly
        // as the list form's trailing comma (`[{...}, ]`)
        // already allows. Consuming it as junk made that shape
        // malformed while `{item=stone,}` parsed. A piece with
        // any non-whitespace still falls through as junk below,
        // so a doubled comma with a gap (`{item=stone, ,}`)
        // stays malformed: the pair fails here, the trailing
        // separator leaves the second comma unconsumed, and
        // neither the braced nor the bare reading consumes it.
        if s.input[s.cursor..end].trim().is_empty() {
            return None;
        }
        s.cursor = end;
        Some(BV::Pair(String::new(), String::new()))
    });
    let key = g.named_as("key", "key");
    let val = g.named_as("val", "val");
    let junk = g.named_as("junk", "junk");
    let pair = g.put_term(
        "pair",
        alt(vec![seq(vec![key, ch('='), val]), junk]),
        // `take`, not `get`: the action's frame pops next, so
        // cloning both strings out of it was pure allocation.
        |s| match (s.scope.take("key"), s.scope.take("val")) {
            (Some(BV::S(k)), Some(BV::S(v))) => Some(BV::Pair(k, v)),
            _ => Some(BV::Pair(String::new(), String::new())),
        },
    );
    // One group: braced `{pair,...}` or bare `pair,...`. The
    // closing brace is required, so an unclosed group falls back
    // to the bare reading whose first key keeps its '{' and names
    // no known field, matching the old splitter's verdict.
    let pairs = |list: &'static str| Term::RepeatedSep {
        rule: pair,
        list,
        sep: Box::new(ch(',')),
        min: 0,
        trailing: true,
    };
    // A bare group that consumed no pair is no group at all
    // (it would otherwise materialise after a trailing comma
    // in a list and veto every match); a braced `{}` is a
    // real, empty group.
    fn group_value(s: &mut State<BV>) -> Option<BV> {
        // `take` moves the pair list out of the popping frame
        // instead of deep-cloning every pair string in it.
        match s.scope.take("pairs") {
            Some(BV::List(pairs)) if !pairs.is_empty() || s.scope.has("braced") => {
                Some(BV::List(pairs))
            }
            _ => None,
        }
    }
    // List elements are braced groups only. Reusing `group`
    // there also admitted a bare element (`[item=stone]`,
    // `[{item=stone},item=diamond]`), a shape the list syntax
    // does not have and the bare top-level legacy form does
    // not cover: a malformed list must fail closed (one empty
    // group, matches nothing), not target on the groups it
    // could still read.
    // The `braced` marker's value is never read (only
    // `has("braced")` in `group_value`), so it is an empty
    // list: `Term::Marker` clones its value on every group
    // parse, and cloning `BV::S("1")` allocated a String
    // each time for a sentinel nobody looks at.
    let braced_group = g.put_term(
        "braced_group",
        seq(vec![
            ch('{'),
            Term::Marker("braced", BV::List(Vec::new())),
            pairs("pairs"),
            ch('}'),
        ]),
        group_value,
    );
    g.put_term(
        "group",
        alt(vec![
            seq(vec![
                ch('{'),
                Term::Marker("braced", BV::List(Vec::new())),
                pairs("pairs"),
                ch('}'),
            ]),
            pairs("pairs"),
        ]),
        group_value,
    );
    let single = g.named_as("group", "group");
    g.top = g.put_term(
        "top",
        alt(vec![
            seq(vec![
                ch('['),
                Term::RepeatedSep {
                    rule: braced_group,
                    list: "groups",
                    sep: Box::new(ch(',')),
                    // A list names at least one group: `[]` is
                    // malformed, not a vacuous match-everyone.
                    min: 1,
                    trailing: true,
                },
                ch(']'),
            ]),
            single,
        ]),
        // `take` as in `group_value`: `get` deep-cloned the
        // whole group list out of the popping top frame.
        |s| match s.scope.take("groups") {
            Some(groups) => Some(groups),
            None => Some(BV::List(vec![
                s.scope.take("group").unwrap_or(BV::List(Vec::new())),
            ])),
        },
    );
    g
}

thread_local! {
    static BEDROCK_HASITEM: Grammar<BV> = bedrock_hasitem_grammar();
    /// Last `parse_bedrock_hasitem` value and its groups; see
    /// that function's per-candidate-entity call pattern.
    static BEDROCK_HASITEM_LAST: RefCell<Option<(String, Vec<Vec<(String, String)>>)>>
        = const { RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum V {
        N(i32),
        List(Vec<V>),
    }
    impl Value for V {
        fn list(items: Vec<Self>) -> Self {
            V::List(items)
        }
    }

    fn parse(g: &Grammar<V>, input: &str) -> CmdResult<V> {
        g.parse_for_commands(&mut Reader::new(input))
    }

    #[test]
    fn repeated_empty_match_terminates() {
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", |_| Some(V::N(1)));
        g.top = g.put_term(
            "top",
            Term::Repeated {
                rule: item,
                list: "items",
                min: 0,
            },
            |s| s.scope.get("items"),
        );
        assert_eq!(parse(&g, "").ok(), Some(V::List(vec![V::N(1)])));
    }

    #[test]
    fn repeated_sep_empty_match_terminates() {
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", |_| Some(V::N(2)));
        g.top = g.put_term(
            "top",
            Term::RepeatedSep {
                rule: item,
                list: "items",
                sep: Box::new(Term::Empty),
                min: 0,
                trailing: false,
            },
            |s| s.scope.get("items"),
        );
        assert_eq!(parse(&g, "").ok(), Some(V::List(vec![V::N(2)])));
    }

    #[test]
    fn repeated_backward_match_terminates() {
        // A rule that moves the cursor backward on success would
        // cycle through its memo entries forever; both repeated
        // terms stop after the backward match, as they do for an
        // empty one.
        let toggle = |s: &mut State<V>| {
            s.cursor = if s.cursor == 0 { 2 } else { 0 };
            Some(V::N(1))
        };
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", toggle);
        g.top = g.put_term(
            "top",
            Term::Repeated {
                rule: item,
                list: "items",
                min: 0,
            },
            |s| s.scope.get("items"),
        );
        assert_eq!(
            parse(&g, "ab").ok(),
            Some(V::List(vec![V::N(1), V::N(1)]))
        );
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", toggle);
        g.top = g.put_term(
            "top",
            Term::RepeatedSep {
                rule: item,
                list: "items",
                sep: Box::new(Term::Empty),
                min: 0,
                trailing: false,
            },
            |s| s.scope.get("items"),
        );
        assert_eq!(
            parse(&g, "ab").ok(),
            Some(V::List(vec![V::N(1), V::N(1)]))
        );
    }

    #[test]
    fn alt_merge_after_scope_deletion_keeps_siblings() {
        // Deleting an atom in a split frame (the cache-delta
        // replay path) must not shift later entries: the
        // positional merge would otherwise overwrite the sibling
        // `y` with `z` and lose its value.
        let mut scope = Scope::<V>::new();
        scope.put("x", V::N(1));
        scope.put("y", V::N(2));
        scope.split_frame();
        scope.set_entry("x", None);
        scope.put("z", V::N(3));
        scope.merge_frame();
        assert!(!scope.has("x"));
        assert_eq!(scope.get("y"), Some(V::N(2)));
        assert_eq!(scope.get("z"), Some(V::N(3)));
    }

    #[test]
    fn unbound_and_unknown_rules_fail_positioned_without_panic() {
        // Both fail the parse instead of panicking, and both report
        // the input and cursor they failed at: `first_error` returns
        // a stored `Reason::Error` as-is, so building these errors
        // unpositioned lost the position entirely (input `None`,
        // cursor 0) even though they were filed at the mark.
        let mut g = Grammar::<V>::new();
        let missing = g.id("missing");
        for top in [missing, 999] {
            g.top = top;
            let mut reader = Reader {
                string: "xy",
                cursor: 1,
            };
            let err = g.parse_for_commands(&mut reader).unwrap_err();
            assert_eq!(err.input.as_deref(), Some("xy"));
            assert_eq!(err.cursor, 1);
        }
    }

    #[test]
    fn error_without_collector_entry_is_positioned() {
        // An action returning None stores no collector error; the
        // failure must still carry the input and cursor, not a
        // context-free error at position 0.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| None);
        let err = parse(&g, "a").unwrap_err();
        assert_eq!(err.input.as_deref(), Some("a"));
        assert_eq!(err.cursor, 1);
    }

    #[test]
    fn terminal_literal_failure_keeps_literal_incorrect_type() {
        // Chars/Word terminals file Brigadier's literalIncorrect
        // exception; the collector must hand it back with that
        // type identity, not just its translation key, while a
        // different Delayed key stays a plain error.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        let err = parse(&g, "b").unwrap_err();
        assert_eq!(err.key, "argument.literal.incorrect");
        assert!(err.literal_incorrect);
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", Term::Word("go".into()), |_| Some(V::N(1)));
        assert!(parse(&g, "stop").unwrap_err().literal_incorrect);
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            Term::Fail(Reason::Delayed("argument.id.invalid", Vec::new())),
            |_| Some(V::N(1)),
        );
        let err = parse(&g, "x").unwrap_err();
        assert_eq!(err.key, "argument.id.invalid");
        assert!(!err.literal_incorrect);
    }

    #[test]
    fn depth_bound_error_is_positioned_at_the_cut() {
        // Each nesting level is one rule deep and consumes one
        // '('; the bound cuts at MAX_DEPTH with no terminal ever
        // failing, so no collector entry exists.
        let mut g = Grammar::<V>::new();
        let nest = g.named("nest");
        g.put_term("nest", seq(vec![ch('('), nest]), |_| Some(V::N(1)));
        g.top = g.id("nest");
        let input = "(".repeat(MAX_DEPTH + 44);
        let err = parse(&g, &input).unwrap_err();
        assert_eq!(err.input.as_deref(), Some(input.as_str()));
        assert_eq!(err.cursor, MAX_DEPTH);
    }

    #[test]
    fn depth_cut_does_not_disable_memoisation_for_later_rules() {
        // A deep branch cut by the depth bound and recovered from
        // (here by `opt`) must not poison the cache for the rest
        // of the parse: a rule executed afterwards at one
        // position still memoises, so reaching it again is a hit,
        // not a re-execution re-storing its errors.
        use std::cell::Cell;
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let nest = g.named("nest");
        g.put_term("nest", seq(vec![ch('('), nest]), |_| Some(V::N(1)));
        g.put_custom("count", move |_| {
            counter.set(counter.get() + 1);
            Some(V::N(2))
        });
        let nest = g.named("nest");
        let count = g.named("count");
        let count_again = g.named("count");
        g.top = g.put_term(
            "top",
            seq(vec![opt(nest), count, count_again]),
            |_| Some(V::N(9)),
        );
        let input = "(".repeat(MAX_DEPTH + 10);
        assert_eq!(parse(&g, &input).ok(), Some(V::N(9)));
        assert_eq!(executions.get(), 1);
    }

    #[test]
    fn failed_terminal_consumes_nothing_first_or_memoised() {
        let mut g = Grammar::<V>::new();
        let chr = g.put_term("chr", ch('a'), |_| Some(V::N(1)));
        let word = g.put_term("word", Term::Word("go".into()), |_| Some(V::N(2)));
        // Bare terminals, no Seq/Alt/Opt wrapper to backtrack for
        // them: the first (executing) failure and the memoised
        // failure must both leave the cursor at the mark, leading
        // whitespace included, while the error still files at the
        // post-whitespace position.
        let mut state = State::new(&g, " b", 0);
        assert_eq!(state.parse(chr), None);
        assert_eq!(state.cursor, 0);
        assert_eq!(state.last_cursor, 1);
        assert_eq!(state.parse(chr), None);
        assert_eq!(state.cursor, 0);
        let mut state = State::new(&g, " stop", 0);
        assert_eq!(state.parse(word), None);
        assert_eq!(state.cursor, 0);
        assert_eq!(state.last_cursor, 1);
        assert_eq!(state.parse(word), None);
        assert_eq!(state.cursor, 0);
        // Success still consumes whitespace plus the terminal.
        let mut state = State::new(&g, " a", 0);
        assert_eq!(state.parse(chr), Some(V::N(1)));
        assert_eq!(state.cursor, 2);
    }

    #[test]
    fn failed_rule_consumes_nothing_first_or_memoised() {
        // A term rule whose sequence matched a prefix, an action
        // returning None after its term matched, and a custom
        // rule that advanced and wrote scope before failing:
        // first execution and memoised failure alike leave the
        // cursor at the mark and no scope leak, while the error
        // still reports how far the parse got.
        let mut g = Grammar::<V>::new();
        let pair = g.put_term("pair", seq(vec![ch('a'), ch('b')]), |_| Some(V::N(1)));
        let custom = g.put_custom("custom", |s| {
            s.scope.put("leak", V::N(99));
            s.cursor = 2;
            None
        });
        let mut state = State::new(&g, "ac", 0);
        assert_eq!(state.parse(pair), None);
        assert_eq!(state.cursor, 0);
        assert_eq!(state.parse(pair), None); // memoised
        assert_eq!(state.cursor, 0);
        assert_eq!(state.parse(custom), None);
        assert_eq!(state.cursor, 0);
        assert!(!state.scope.has("leak"));
        assert_eq!(state.parse(custom), None); // memoised
        assert_eq!(state.cursor, 0);
        assert!(!state.scope.has("leak"));

        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| None);
        let mut reader = Reader::new("a");
        let err = g.parse_for_commands(&mut reader).unwrap_err();
        assert_eq!(reader.cursor, 0);
        assert_eq!(err.cursor, 1);
    }

    #[test]
    fn pop_frame_at_root_is_noop() {
        let mut scope = Scope::<V>::new();
        scope.pop_frame();
        scope.put("a", V::N(3));
        assert_eq!(scope.get("a"), Some(V::N(3)));
    }

    #[test]
    fn alt_backtracks_and_memoises() {
        let mut g = Grammar::<V>::new();
        let word = g.put_term("word", Term::Word("go".into()), |_| Some(V::N(4)));
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![Term::Named {
                    rule: word,
                    store: "w",
                }]),
                Term::Empty,
            ]),
            |s| s.scope.get("w").or(Some(V::N(0))),
        );
        assert_eq!(parse(&g, "go").ok(), Some(V::N(4)));
        assert_eq!(parse(&g, "stop").ok(), Some(V::N(0)));
    }

    #[test]
    fn cut_inside_named_rule_stops_alt_backtracking() {
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            seq(vec![ch('a'), Term::Cut, ch('b')]),
            |_| Some(V::N(1)),
        );
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![Term::Named {
                    rule: inner,
                    store: "i",
                }]),
                seq(vec![ch('a'), ch('c')]),
            ]),
            |_| Some(V::N(9)),
        );
        assert_eq!(parse(&g, "ab").ok(), Some(V::N(9)));
        // The cut inside `inner` commits the first alternative, so the
        // second (which would match) is never tried.
        assert!(parse(&g, "ac").is_err());
    }

    #[test]
    fn memoised_cut_is_replayed_into_alt() {
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            seq(vec![ch('a'), Term::Cut, ch('b')]),
            |_| Some(V::N(1)),
        );
        let named = || Term::Named {
            rule: inner,
            store: "i",
        };
        g.top = g.put_term(
            "top",
            seq(vec![
                opt(named()),
                alt(vec![named(), seq(vec![ch('a'), ch('c')])]),
            ]),
            |_| Some(V::N(9)),
        );
        // `opt` memoises `inner` failing after its cut; the alternative
        // then hits the cache and must still honour that cut.
        assert!(parse(&g, "ac").is_err());
    }

    #[test]
    fn memoised_custom_scope_writes_replay_after_backtrack() {
        let mut g = Grammar::<V>::new();
        let custom = g.put_custom("custom", |s| {
            s.scope.put("leak", V::N(99));
            s.cursor += 1;
            Some(V::N(1))
        });
        let named = || Term::Named {
            rule: custom,
            store: "c",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![named(), ch('b')]),
                seq(vec![named(), ch('c')]),
            ]),
            |s| s.scope.get("leak"),
        );
        // The first alternative executes `custom` (writing `leak`)
        // then backtracks, undoing the write; the second hits the
        // cache and must replay the write a re-execution would do.
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(99)));

        // A write the rule itself backtracked away stays gone: it
        // must not enter the memoised delta and resurrect on a hit.
        let mut g = Grammar::<V>::new();
        let custom = g.put_custom("custom", |s| {
            let snap = s.scope.snapshot();
            s.scope.put("leak", V::N(99));
            s.scope.restore(snap);
            s.cursor += 1;
            Some(V::N(1))
        });
        let named = || Term::Named {
            rule: custom,
            store: "c",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![named(), ch('b')]),
                seq(vec![named(), ch('c')]),
            ]),
            |s| Some(s.scope.get("leak").unwrap_or(V::N(0))),
        );
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(0)));
    }

    #[test]
    fn custom_delta_log_skips_term_frame_writes() {
        // A writing custom rule that parses a term rule: the
        // term rule's `Marker` writes land in its own frame,
        // which pops, so they can never enter the custom rule's
        // delta. Logging them anyway grew the writes log (and
        // the delta scan over it) with every nested term write.
        // Only the custom rule's direct write is logged, its
        // delta still replays on the cache hit after the first
        // alternative backtracks, and the term frame's atoms do
        // not leak into the caller's frame.
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let logged = Rc::new(Cell::new(usize::MAX));
        let logged_in_custom = logged.clone();
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            seq(vec![
                Term::Marker("a", V::N(1)),
                Term::Marker("b", V::N(2)),
                Term::Marker("c", V::N(3)),
            ]),
            |_| Some(V::N(7)),
        );
        let custom = g.put_custom("custom", move |s| {
            counter.set(counter.get() + 1);
            s.scope.put("leak", V::N(99));
            let value = s.parse(inner)?;
            logged_in_custom.set(s.scope.writes.len());
            s.cursor += 1;
            Some(value)
        });
        let named = || Term::Named {
            rule: custom,
            store: "c",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![named(), ch('b')]),
                seq(vec![named(), ch('c')]),
            ]),
            |s| match s.scope.get("a") {
                Some(_) => Some(V::N(0)),
                None => s.scope.get("leak"),
            },
        );
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(99)));
        assert_eq!(executions.get(), 1);
        // The direct `leak` write alone; the three term-frame
        // markers were not logged.
        assert_eq!(logged.get(), 1);
    }

    #[test]
    fn scope_reading_custom_rule_is_not_memoised_across_markers() {
        // A custom rule has no frame of its own, so it reads the
        // `mode` marker the enclosing alternative set. Memoising
        // its first result by position alone made the second
        // alternative (mode 2) reuse the value mode 1 produced
        // instead of re-executing under its own marker.
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let custom = g.put_custom("custom", move |s| {
            counter.set(counter.get() + 1);
            let mode = s.scope.get("mode")?;
            s.cursor += 1;
            Some(mode)
        });
        let named = || Term::Named {
            rule: custom,
            store: "c",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![Term::Marker("mode", V::N(1)), named(), ch('b')]),
                seq(vec![Term::Marker("mode", V::N(2)), named(), ch('c')]),
            ]),
            |s| s.scope.get("c"),
        );
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(2)));
        assert_eq!(executions.get(), 2);
    }

    #[test]
    fn cut_through_memoised_middle_rule_stops_alt_backtracking() {
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            seq(vec![ch('a'), Term::Cut, ch('b')]),
            |_| Some(V::N(1)),
        );
        let middle = g.put_term(
            "middle",
            seq(vec![Term::Named {
                rule: inner,
                store: "i",
            }]),
            |_| Some(V::N(2)),
        );
        let named = |rule| Term::Named { rule, store: "x" };
        g.top = g.put_term(
            "top",
            seq(vec![
                // Memoises `inner` failing after its cut.
                opt(named(inner)),
                // `middle` now fails through that cache hit; its own
                // memo entry must still record the cut.
                opt(named(middle)),
                alt(vec![named(middle), seq(vec![ch('a'), ch('c')])]),
            ]),
            |_| Some(V::N(9)),
        );
        // The alternative hits `middle`'s cache entry and must honour
        // the cut instead of falling through to the matching branch.
        assert!(parse(&g, "ac").is_err());
    }

    #[test]
    fn memoised_cut_inside_lookahead_commits_inner_alt() {
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            seq(vec![ch('a'), Term::Cut, ch('b')]),
            |_| Some(V::N(1)),
        );
        let named = || Term::Named {
            rule: inner,
            store: "i",
        };
        g.top = g.put_term(
            "top",
            seq(vec![
                // Memoises `inner` failing after its cut.
                opt(named()),
                alt(vec![
                    seq(vec![
                        // The alternative inside the lookahead hits
                        // that cache entry: the replayed cut must
                        // commit it, exactly as executing `inner`
                        // there would, so its second branch (which
                        // would match) is never tried and the
                        // lookahead fails.
                        Term::Look(
                            Box::new(alt(vec![named(), seq(vec![ch('a'), ch('c')])])),
                            true,
                        ),
                        Term::Marker("r", V::N(1)),
                        ch('a'),
                        ch('c'),
                    ]),
                    seq(vec![Term::Marker("r", V::N(2)), ch('a'), ch('c')]),
                ]),
            ]),
            |s| s.scope.get("r"),
        );
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(2)));
    }

    #[test]
    fn memoised_inner_alt_cut_does_not_commit_outer_alt() {
        // `inner`'s cut is scoped to the alternative inside it:
        // executing `inner` in an outer alternative never commits
        // that outer alternative, so a cache hit must not either.
        // Recording any cut fired during the execution (instead of
        // only cuts against the control `inner` was entered
        // under) made the memoised failure below stop the outer
        // alternative from trying its matching branch.
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            alt(vec![
                seq(vec![ch('a'), Term::Cut, ch('b')]),
                seq(vec![ch('a'), ch('d')]),
            ]),
            |_| Some(V::N(1)),
        );
        let named = || Term::Named {
            rule: inner,
            store: "i",
        };
        g.top = g.put_term(
            "top",
            seq(vec![
                // Memoises `inner` failing after its inner cut.
                opt(named()),
                alt(vec![named(), seq(vec![ch('a'), ch('c')])]),
            ]),
            |_| Some(V::N(9)),
        );
        assert_eq!(parse(&g, "ac").ok(), Some(V::N(9)));

        // The same for a memoised success: the inner cut that
        // committed `inner`'s own alternative must not commit
        // the alternative the cache hit sits in when a later
        // term in that branch fails.
        let mut g = Grammar::<V>::new();
        let inner = g.put_term(
            "inner",
            alt(vec![
                seq(vec![ch('a'), Term::Cut, ch('b')]),
                seq(vec![ch('a'), ch('d')]),
            ]),
            |_| Some(V::N(1)),
        );
        let named = || Term::Named {
            rule: inner,
            store: "i",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                // Memoises `inner` succeeding after its inner
                // cut, then fails so the outer alternative moves
                // on (the inner cut does not commit it).
                seq(vec![named(), ch('x')]),
                alt(vec![
                    seq(vec![named(), ch('y')]),
                    seq(vec![ch('a'), ch('b')]),
                ]),
            ]),
            |_| Some(V::N(9)),
        );
        assert_eq!(parse(&g, "ab").ok(), Some(V::N(9)));
    }

    #[test]
    fn lookahead_named_failure_stores_no_error() {
        let mut g = Grammar::<V>::new();
        let inner = g.put_term("inner", Term::Word("go".into()), |_| Some(V::N(1)));
        g.top = g.put_term(
            "top",
            Term::Look(
                Box::new(Term::Named {
                    rule: inner,
                    store: "i",
                }),
                false,
            ),
            |_| Some(V::N(5)),
        );
        let mut state = State::new(&g, "stop", 0);
        assert_eq!(state.parse_top(), Some(V::N(5)));
        assert!(state.errors.is_empty());
        // The silent failure was not memoised: parsing the same rule
        // for real at the same position still records its error.
        assert_eq!(state.parse(inner), None);
        assert!(!state.errors.is_empty());
    }

    #[test]
    fn failed_opt_restores_scope() {
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("x", V::N(1)),
                opt(seq(vec![
                    Term::Marker("x", V::N(2)),
                    Term::Marker("y", V::N(3)),
                    ch('z'),
                ])),
            ]),
            |s| {
                if s.scope.get("x") == Some(V::N(1)) && !s.scope.has("y") {
                    Some(V::N(10))
                } else if s.scope.get("x") == Some(V::N(2))
                    && s.scope.get("y") == Some(V::N(3))
                {
                    Some(V::N(20))
                } else {
                    Some(V::N(0))
                }
            },
        );
        // Failed optional: neither the overwrite nor the new atom leaks.
        assert_eq!(parse(&g, "").ok(), Some(V::N(10)));
        // Successful optional keeps its writes.
        assert_eq!(parse(&g, "z").ok(), Some(V::N(20)));
    }

    #[test]
    fn look_restores_scope_whether_it_matches_or_not() {
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("x", V::N(1)),
                Term::Look(
                    Box::new(seq(vec![
                        Term::Marker("x", V::N(2)),
                        Term::Marker("y", V::N(3)),
                        ch('a'),
                    ])),
                    true,
                ),
                Term::Look(
                    Box::new(seq(vec![Term::Marker("x", V::N(4)), ch('b')])),
                    false,
                ),
                ch('a'),
            ]),
            |s| {
                if s.scope.get("x") == Some(V::N(1)) && !s.scope.has("y") {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(10)));
    }

    #[test]
    fn failed_alternative_atoms_do_not_merge_into_parent() {
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("x", V::N(1)),
                alt(vec![
                    seq(vec![
                        Term::Marker("x", V::N(2)),
                        Term::Marker("y", V::N(3)),
                        ch('z'),
                    ]),
                    Term::Marker("w", V::N(4)),
                ]),
            ]),
            |s| {
                if s.scope.get("x") == Some(V::N(1))
                    && !s.scope.has("y")
                    && s.scope.get("w") == Some(V::N(4))
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "").ok(), Some(V::N(10)));
    }

    #[test]
    fn repeated_failed_iteration_restores_scope() {
        let mut g = Grammar::<V>::new();
        // A custom rule has no frame: its writes land in the caller's.
        let item = g.put_custom("item", |s| {
            s.scope.put("leak", V::N(99));
            None
        });
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("x", V::N(1)),
                Term::Repeated {
                    rule: item,
                    list: "items",
                    min: 0,
                },
            ]),
            |s| {
                if s.scope.get("x") == Some(V::N(1))
                    && !s.scope.has("leak")
                    && s.scope.get("items") == Some(V::List(vec![]))
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "").ok(), Some(V::N(10)));

        // Below `min` the whole term fails and likewise leaves no leak.
        // Evaluated directly in the root frame, where a leak would be
        // visible (a rule frame pop would mask it).
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", |s| {
            s.scope.put("leak", V::N(99));
            None
        });
        let term = Term::Repeated {
            rule: item,
            list: "items",
            min: 1,
        };
        let mut state = State::new(&g, "", 0);
        assert!(!state.term(&term, UNBOUND, false));
        assert!(!state.scope.has("leak"));
        assert!(!state.scope.has("items"));
    }

    #[test]
    fn repeated_sep_failed_separator_restores_scope() {
        let mut g = Grammar::<V>::new();
        let item = g.put_term("item", ch('a'), |_| Some(V::N(1)));
        g.top = g.put_term(
            "top",
            Term::RepeatedSep {
                rule: item,
                list: "items",
                sep: Box::new(seq(vec![Term::Marker("sep", V::N(7)), ch(',')])),
                min: 0,
                trailing: false,
            },
            |s| {
                if !s.scope.has("sep")
                    && s.scope.get("items") == Some(V::List(vec![V::N(1)]))
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        // The separator's marker is written, then ',' fails: the list
        // ends with one item and no leaked separator atom.
        assert_eq!(parse(&g, "a").ok(), Some(V::N(10)));
        // Separator matches but the next item fails without trailing
        // allowed: the whole term fails, cursor and scope restored.
        // Evaluated directly in the root frame, where a leak would be
        // visible (a rule frame pop would mask it).
        let term = Term::RepeatedSep {
            rule: item,
            list: "items",
            sep: Box::new(seq(vec![Term::Marker("sep", V::N(7)), ch(',')])),
            min: 0,
            trailing: false,
        };
        let mut state = State::new(&g, "a,", 0);
        assert!(!state.term(&term, UNBOUND, false));
        assert_eq!(state.cursor, 0);
        assert!(!state.scope.has("sep"));
        assert!(!state.scope.has("items"));
    }

    #[test]
    fn repeated_terms_keep_success_writes_and_undo_failed_item() {
        // Guards the snapshot-free iteration paths: a failed
        // item's overwrite is undone by `parse_with` alone,
        // while earlier successes' writes (and a trailing
        // separator's) survive; the whole-term failures
        // (below `min`, non-trailing) still undo everything
        // through the start snapshot.
        fn item(s: &mut State<V>) -> Option<V> {
            if s.cursor == 0 {
                s.scope.put("leak", V::N(99));
                s.cursor = 1;
                Some(V::N(1))
            } else {
                s.scope.put("leak", V::N(100));
                None
            }
        }
        // Repeated, min 0: one success, then a failed iteration.
        let mut g = Grammar::<V>::new();
        let rule = g.put_custom("item", item);
        g.top = g.put_term(
            "top",
            Term::Repeated {
                rule,
                list: "items",
                min: 0,
            },
            |s| {
                if s.scope.get("leak") == Some(V::N(99))
                    && s.scope.get("items") == Some(V::List(vec![V::N(1)]))
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(10)));
        // RepeatedSep, min 0 trailing, scope-writing separator:
        // the trailing separator and its marker stay consumed,
        // the failed item's overwrite does not.
        let mut g = Grammar::<V>::new();
        let rule = g.put_custom("item", item);
        g.top = g.put_term(
            "top",
            Term::RepeatedSep {
                rule,
                list: "items",
                sep: Box::new(seq(vec![Term::Marker("sep", V::N(7)), ch(',')])),
                min: 0,
                trailing: true,
            },
            |s| {
                if s.scope.get("leak") == Some(V::N(99))
                    && s.scope.get("sep") == Some(V::N(7))
                    && s.scope.get("items") == Some(V::List(vec![V::N(1)]))
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "a,").ok(), Some(V::N(10)));
        // Whole-term failures evaluated in the root frame,
        // where a leak would be visible: below `min` and
        // non-trailing both undo the successful iteration.
        let mut g = Grammar::<V>::new();
        let rule = g.put_custom("item", item);
        let term = Term::Repeated {
            rule,
            list: "items",
            min: 2,
        };
        let mut state = State::new(&g, "a", 0);
        assert!(!state.term(&term, UNBOUND, false));
        assert_eq!(state.cursor, 0);
        assert!(!state.scope.has("leak"));
        assert!(!state.scope.has("items"));
        let term = Term::RepeatedSep {
            rule,
            list: "items",
            sep: Box::new(seq(vec![Term::Marker("sep", V::N(7)), ch(',')])),
            min: 0,
            trailing: false,
        };
        let mut state = State::new(&g, "a,", 0);
        assert!(!state.term(&term, UNBOUND, false));
        assert_eq!(state.cursor, 0);
        assert!(!state.scope.has("leak"));
        assert!(!state.scope.has("sep"));
        assert!(!state.scope.has("items"));
    }

    #[test]
    fn invalid_cursors_are_clamped_not_panicked() {
        // A caller cursor inside a multi-byte character or past
        // the end, and a custom rule that stores/moves to such a
        // cursor, must fail or clamp — never panic slicing.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        let mut reader = Reader {
            string: "éa",
            cursor: 1, // inside 'é'
        };
        assert!(g.parse_for_commands(&mut reader).is_err());
        assert!(reader.string.is_char_boundary(reader.cursor));
        let mut reader = Reader {
            string: "a",
            cursor: 99,
        };
        assert!(g.parse_for_commands(&mut reader).is_err());
        assert_eq!(reader.cursor, 1);

        let mut g = Grammar::<V>::new();
        g.top = g.put_custom("top", |s| {
            s.store(99, Sugg::Empty, Reason::Delayed("x", Vec::new()));
            s.cursor = 99;
            None
        });
        let err = parse(&g, "éa").unwrap_err();
        assert_eq!(err.cursor, "éa".len());
        let mut builder = SuggestionsBuilder::new("éa", 1);
        g.parse_for_suggestions(&mut builder);

        // A store at an invalid position is floored and kept, not
        // dropped after clearing earlier errors: the stored error
        // (floored to 0) wins over the no-collector fallback,
        // which would report the final cursor (2).
        let mut g = Grammar::<V>::new();
        g.top = g.put_custom("top", |s| {
            s.store(1, Sugg::Empty, Reason::Delayed("x", Vec::new()));
            s.cursor = 2;
            None
        });
        assert_eq!(parse(&g, "éa").unwrap_err().cursor, 0);
        // No store at all: the fallback error is floored too.
        let mut g = Grammar::<V>::new();
        g.top = g.put_custom("top", |s| {
            s.cursor = 1; // inside 'é'
            None
        });
        assert_eq!(parse(&g, "éa").unwrap_err().cursor, 0);
        // A custom rule leaving an invalid cursor is clamped on
        // return (and in its memo entry), and set_reader/reader
        // never propagate one.
        let mut g = Grammar::<V>::new();
        let top = g.put_custom("top", |s| {
            s.cursor = 99;
            Some(V::N(1))
        });
        g.top = top;
        let mut state = State::new(&g, "éa", 0);
        assert_eq!(state.parse(top), Some(V::N(1)));
        assert_eq!(state.cursor, "éa".len());
        state.cursor = 0;
        assert_eq!(state.parse(top), Some(V::N(1))); // memo hit
        assert_eq!(state.cursor, "éa".len());
        state.set_reader(&Reader {
            string: "éa",
            cursor: 1,
        });
        assert_eq!(state.cursor, 0);
        state.cursor = 99;
        assert_eq!(state.reader().cursor, "éa".len());
    }

    #[test]
    fn bedrock_hasitem_grammar() {
        assert_eq!(
            parse_bedrock_hasitem("{item=stone,quantity=2..,location=slot.hotbar,slot=0}"),
            vec![vec![
                ("item".to_string(), "stone".to_string()),
                ("quantity".to_string(), "2..".to_string()),
                ("location".to_string(), "slot.hotbar".to_string()),
                ("slot".to_string(), "0".to_string()),
            ]]
        );
        assert_eq!(
            parse_bedrock_hasitem("[{item=diamond},{item=stone,quantity=0}]").len(),
            2
        );
        // Trailing comma in a list adds no vetoing empty group.
        assert_eq!(
            parse_bedrock_hasitem("[{item=stone},]"),
            vec![vec![("item".to_string(), "stone".to_string())]]
        );
        // Bare group and quoted values, as the old splitter read them.
        assert_eq!(
            parse_bedrock_hasitem("item=\"minecraft:stone\",data=-1"),
            vec![vec![
                ("item".to_string(), "minecraft:stone".to_string()),
                ("data".to_string(), "-1".to_string()),
            ]]
        );
        // Junk pieces without '=' fail closed (dropping one
        // would target on the remainder); empty/unclosed shapes
        // name no item, so the caller matches nothing.
        assert_eq!(
            parse_bedrock_hasitem("{foo,item=stone}"),
            vec![Vec::<(String, String)>::new()]
        );
        assert_eq!(parse_bedrock_hasitem("{}"), vec![Vec::<(String, String)>::new()]);
        assert_eq!(parse_bedrock_hasitem(""), vec![Vec::<(String, String)>::new()]);
        // Fail closed, never vacuous/prefix-only: an empty list
        // (the caller's `all()` over zero groups would match
        // everyone), trailing garbage after a complete shape, a
        // second group the grammar did not consume, and a pair
        // with an empty key or value (`item=` beside
        // `quantity=0` must not match everyone).
        for bad in [
            "[]",
            "[ ]",
            "{item=stone}xyz",
            // A doubled separator is not a trailing comma: the
            // grammar stops at the second comma and the leftover
            // text fails the whole-value check.
            "{item=stone,,quantity=0}",
            "[{item=stone},,{item=diamond}]",
            // A bare group is the top-level legacy form only;
            // inside a list every element is braced, so a bare
            // element makes the whole list malformed instead of
            // targeting on the groups that could still be read.
            "[item=stone]",
            "[{item=stone},item=diamond]",
            "[item=stone,{item=diamond}]",
            "[{item=stone}]xyz",
            "{item=stone},{item=diamond}",
            "item=stone}",
            "{item=,quantity=0}",
            "{=stone,quantity=0}",
            "{item=\"stone}",
            // Unknown/repeated keys: ignoring a typo'd field or
            // guessing between two `item=` values would target
            // entities the written selector never admitted.
            "{item=stone,quantty=0}",
            // A group naming no `item` (the required field):
            // modifiers alone are not an absence test for an
            // unnamed item, in a list or bare either.
            "{quantity=0}",
            "quantity=0",
            "{location=slot.hotbar,slot=0,quantity=0}",
            "[{item=stone},{quantity=0}]",
            // Unbalanced/stray quotes and shape punctuation in a
            // value: beside `quantity=0` the unmatched item
            // would match everyone, so these must fail closed
            // instead of naming an item nobody holds.
            "quantity=0,item=\"stone",
            "quantity=0,item=stone\"",
            "{quantity=0,item=\"stone\"x}",
            "quantity=0,item=sto{ne",
            "{item=stone,ITEM=diamond}",
            "{item=stone,item=diamond}",
            // Case-insensitivity is ASCII-only: a non-ASCII
            // look-alike of `item` is an unknown key, not a
            // second spelling of the required field.
            "{\u{130}TEM=stone,quantity=0}",
            "[{item=stone},{item=diamond,quantity=1,quantity=0}]",
            // Values that are not their field's type: the caller
            // reads `data=abc` as no data filter and an unmatched
            // item/location beside `quantity=0` as matching
            // everyone, so each must fail closed here.
            "{item=stone,data=abc}",
            // Only -1 is Bedrock's data wildcard; the caller
            // reads any negative as that wildcard, so -2 must
            // fail closed instead of matching any data, and a
            // value past the int data domain names no stack.
            "{item=stone,data=-2}",
            "{quantity=0,item=stone,data=2147483648}",
            "{item=stone,quantity=abc}",
            "{item=stone,quantity=1=2}",
            "{item=stone,slot=abc}",
            "{quantity=0,item=sto ne}",
            "{quantity=0,item=stone=foo}",
            "{quantity=0,item=minecraft:}",
            "{item=stone,quantity=0,location=slot.hotbarr}",
            "{item=stone,quantity=0,location=hotbar}",
            // Unclosed quote ending in a backslash: the scan
            // must stop at the input end (malformed, matches
            // nothing), not step past it and panic slicing.
            "{item=\"stone\\",
            "item=\"a\\",
        ] {
            assert_eq!(
                parse_bedrock_hasitem(bad),
                vec![Vec::<(String, String)>::new()],
                "{bad}"
            );
        }
        // An escaped quote does not close a quoted value, so
        // the separator after it stays inside the value — which
        // then names no identifier and fails closed as one
        // group, instead of splitting into a stray piece beside
        // a `quantity=` that could match on its own.
        assert_eq!(
            parse_bedrock_hasitem("{item=\"a\\\",b\",quantity=0}"),
            vec![Vec::<(String, String)>::new()]
        );
        // Syntactically valid values the caller interprets
        // narrowly still parse: a reversed range (empty, matches
        // nothing), an open range, a listed location the
        // caller does not track stacks for yet, and the largest
        // int data value (the -1 wildcard parses above).
        assert_eq!(
            parse_bedrock_hasitem(
                "{item=stone,quantity=5..2,slot=..3,location=slot.enderchest,data=2147483647}"
            )[0]
            .len(),
            5
        );
        assert_eq!(
            parse_bedrock_hasitem("{item=STONE,location=Slot.Hotbar}")[0].len(),
            2
        );
        // Field names are case-insensitive too and reach the
        // caller (which matches keys exactly) lower-cased; a
        // case-variant repeat stays malformed (in the bad list
        // above: `{item=stone,ITEM=diamond}`).
        assert_eq!(
            parse_bedrock_hasitem("{ITEM=stone,Quantity=2..,LOCATION=slot.hotbar}"),
            vec![vec![
                ("item".to_string(), "stone".to_string()),
                ("quantity".to_string(), "2..".to_string()),
                ("location".to_string(), "slot.hotbar".to_string()),
            ]]
        );
        let unclosed = parse_bedrock_hasitem("{item=stone");
        assert!(
            !unclosed[0].iter().any(|(k, _)| k == "item"),
            "unclosed group must not name an item: {unclosed:?}"
        );
    }

    #[test]
    fn bedrock_hasitem_trailing_comma_whitespace() {
        // A trailing comma followed by whitespace before `}`
        // parses like the no-whitespace and list forms; the
        // whitespace-only piece after the comma is the gap the
        // closing terminal skips, not a junk piece. (It used to
        // be consumed as junk, failing the whole selector
        // closed while `{item=stone,}` and `[{item=stone}, ]`
        // targeted normally.)
        let stone = vec![vec![("item".to_string(), "stone".to_string())]];
        assert_eq!(parse_bedrock_hasitem("{item=stone,}"), stone);
        assert_eq!(parse_bedrock_hasitem("{item=stone, }"), stone);
        assert_eq!(parse_bedrock_hasitem("{item=stone,\t}"), stone);
        assert_eq!(parse_bedrock_hasitem("[{item=stone}, ]"), stone);
        assert_eq!(
            parse_bedrock_hasitem("{item=stone,quantity=0, }")[0].len(),
            2
        );
        // The gap alone names no item, and a doubled or leading
        // comma stays malformed with or without a gap: the
        // whitespace piece must not become a way to skip a
        // separator the grammar never consumed.
        for bad in [
            "{ }",
            "{,item=stone}",
            "{ ,item=stone}",
            "{item=stone,,}",
            "{item=stone, ,}",
            "{item=stone, ,quantity=0}",
        ] {
            assert_eq!(
                parse_bedrock_hasitem(bad),
                vec![Vec::<(String, String)>::new()],
                "{bad}"
            );
        }
    }

    #[test]
    fn bedrock_hasitem_repeat_is_not_poisoned_by_caller_mutation() {
        // The same value is re-parsed per candidate entity and
        // served from the last-value memo; mutating a returned
        // copy must not change what the next call returns, an
        // alternating value must not cross-contaminate, and a
        // malformed value's empty-group sentinel repeats as-is.
        let stone = vec![vec![
            ("item".to_string(), "stone".to_string()),
            ("quantity".to_string(), "0".to_string()),
        ]];
        let mut first = parse_bedrock_hasitem("{item=stone,quantity=0}");
        assert_eq!(first, stone);
        first[0].clear();
        first.clear();
        assert_eq!(parse_bedrock_hasitem("{item=stone,quantity=0}"), stone);
        // Same value, outer whitespace: same groups.
        assert_eq!(
            parse_bedrock_hasitem(" {item=stone,quantity=0} "),
            stone
        );
        assert_eq!(
            parse_bedrock_hasitem("{item=diamond}"),
            vec![vec![("item".to_string(), "diamond".to_string())]]
        );
        assert_eq!(parse_bedrock_hasitem("{item=stone,quantity=0}"), stone);
        let mut bad = parse_bedrock_hasitem("{quantity=0}");
        bad[0].push(("item".to_string(), "stone".to_string()));
        assert_eq!(
            parse_bedrock_hasitem("{quantity=0}"),
            vec![Vec::<(String, String)>::new()]
        );
    }

    #[test]
    fn write_free_alt_opt_look_keep_scope_cursor_and_cut() {
        // Write-free Alt/Opt/Look skip the scope snapshot/split
        // (nothing can write), but must keep every observable:
        // backtracking to the next alternative, the parent
        // frame's atoms, cursor restore, and a cut committing
        // its alternative.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("keep", V::N(7)),
                alt(vec![
                    seq(vec![ch('a'), ch('x')]),
                    seq(vec![ch('a'), ch('b')]),
                ]),
            ]),
            |s| s.scope.get("keep"),
        );
        assert_eq!(parse(&g, "ab").ok(), Some(V::N(7)));

        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![ch('a'), Term::Cut, ch('x')]),
                seq(vec![ch('a'), ch('b')]),
            ]),
            |_| Some(V::N(1)),
        );
        assert!(parse(&g, "ab").is_err(), "cut must stop backtracking");

        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("keep", V::N(7)),
                opt(ch('z')),
                Term::Look(Box::new(ch('a')), true),
                ch('a'),
            ]),
            |s| s.scope.get("keep"),
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(7)));
    }

    #[test]
    fn terminal_failure_suggestions_only_when_collected() {
        // A command parse reads only the stored reason, so its
        // terminal failures store no suggestion list; a
        // suggestions parse still gets the values, and the
        // reason (key + joined literal) is identical either way.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        for collect in [false, true] {
            let mut state = State::new(&g, "b", 0);
            state.collect_suggestions = collect;
            assert!(!state.term(&ch('a'), UNBOUND, false));
            assert_eq!(state.errors.len(), 1);
            match (&state.errors[0].0, &state.errors[0].1) {
                (Sugg::Empty, Reason::Delayed(key, args)) if !collect => {
                    assert_eq!(*key, "argument.literal.incorrect");
                    assert_eq!(args, &vec!["a".to_string()]);
                }
                (Sugg::Values(values), Reason::Delayed(key, args)) if collect => {
                    assert_eq!(values.as_slice(), ["a".to_string()]);
                    assert_eq!(*key, "argument.literal.incorrect");
                    assert_eq!(args, &vec!["a".to_string()]);
                }
                other => panic!("collect={collect}: {other:?}"),
            }
        }
        // Word terminal, command mode: same empty suggestion,
        // reason still carries the expected word.
        let mut state = State::new(&g, "dirt", 0);
        assert!(!state.term(&Term::Word("stone".to_string()), UNBOUND, false));
        assert!(matches!(state.errors[0].0, Sugg::Empty));
        assert!(matches!(
            &state.errors[0].1,
            Reason::Delayed("argument.literal.incorrect", args)
                if args == &vec!["stone".to_string()]
        ));
        // And the command-mode error still surfaces positioned
        // with its literal-incorrect type.
        let err = parse(&g, "b").unwrap_err();
        assert!(err.literal_incorrect);
        assert_eq!(err.cursor, 0);
    }

    #[test]
    fn chars_terminal_fast_path_keeps_whitespace_and_unicode_semantics() {
        // The ASCII fast success must be indistinguishable from
        // the skip-then-read slow path: leading whitespace is
        // still skipped, a whitespace terminal still reads past
        // the whitespace instead of matching it, multi-byte
        // chars still advance by their UTF-8 length, and a
        // mismatch still consumes nothing.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        for (input, term, ok, cursor) in [
            ("a", ch('a'), true, 1),
            (" a", ch('a'), true, 2),
            ("\ta", ch('a'), true, 2),
            ("b", ch('a'), false, 0),
            (" a", ch(' '), false, 0),
            ("éa", ch('é'), true, 2),
            ("éa", ch('a'), false, 0),
            (
                "[",
                Term::Chars {
                    values: vec!['{', '['],
                    accept: None,
                },
                true,
                1,
            ),
            (
                "]",
                Term::Chars {
                    values: vec!['{', '['],
                    accept: None,
                },
                false,
                0,
            ),
            (
                "5",
                Term::Chars {
                    values: Vec::new(),
                    accept: Some(|c: char| c.is_ascii_digit()),
                },
                true,
                1,
            ),
            (
                "x",
                Term::Chars {
                    values: Vec::new(),
                    accept: Some(|c: char| c.is_ascii_digit()),
                },
                false,
                0,
            ),
        ] {
            let mut state = State::new(&g, input, 0);
            assert_eq!(state.term(&term, UNBOUND, false), ok, "input {input:?}");
            assert_eq!(state.cursor, cursor, "input {input:?}");
        }
    }

    #[test]
    fn word_terminal_fast_path_keeps_whitespace_and_unicode_semantics() {
        // The ASCII token fast path must be indistinguishable
        // from skip-then-read_unquoted_string: leading
        // whitespace is still skipped (and a failure still
        // consumes none of it), `_-.+` still join the token, a
        // non-ASCII letter still extends it (`goé` is not
        // `go`) while a non-ASCII non-letter still ends it
        // (`go²` is `go`), an empty word still matches an
        // empty token, and the end of input still fails a
        // non-empty word at the end position.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        for (input, word, ok, cursor) in [
            ("go", "go", true, 2),
            ("go!", "go", true, 2),
            ("go+1", "go+1", true, 4),
            ("go+1", "go", false, 0),
            ("g", "go", false, 0),
            (" go", "go", true, 3),
            ("\tgo", "go", true, 3),
            (" go", "stop", false, 0),
            ("goé", "go", false, 0),
            ("go²", "go", true, 2),
            ("égo", "égo", true, 4),
            ("{", "", true, 0),
            ("{", "go", false, 0),
            ("", "", true, 0),
            ("", "go", false, 0),
        ] {
            let mut state = State::new(&g, input, 0);
            assert_eq!(
                state.term(&Term::Word(word.to_string()), UNBOUND, false),
                ok,
                "input {input:?} word {word:?}"
            );
            assert_eq!(state.cursor, cursor, "input {input:?} word {word:?}");
        }
        // A fast-path failure files the same store the slow
        // path files: at the token's start, reason carrying
        // the expected word, no suggestion list in command
        // mode.
        let mut state = State::new(&g, "dirt", 0);
        assert!(!state.term(&Term::Word("stone".to_string()), UNBOUND, false));
        assert_eq!(state.last_cursor, 0);
        assert_eq!(state.errors.len(), 1);
        assert!(matches!(state.errors[0].0, Sugg::Empty));
        assert!(matches!(
            &state.errors[0].1,
            Reason::Delayed("argument.literal.incorrect", args)
                if args == &vec!["stone".to_string()]
        ));
        // End of input: the failure files at the end and the
        // cursor stays there, as the slow path left it.
        let mut state = State::new(&g, "go", 2);
        assert!(!state.term(&Term::Word("stop".to_string()), UNBOUND, false));
        assert_eq!(state.cursor, 2);
        assert_eq!(state.last_cursor, 2);
        assert_eq!(state.errors.len(), 1);
    }

    #[test]
    fn alt_split_restore_rebuilds_frame_across_failed_alternatives() {
        // Guards the clone-free split restore: a failed
        // alternative's writes — an overwrite merged in from a
        // nested alternative, a newly added atom, a deletion
        // tombstone — are undone by rebuilding the split frame
        // from the parent keys, so the parent values survive
        // and no failed atom merges, across several failures
        // before the alternative that succeeds.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("x", V::N(1)),
                Term::Marker("y", V::N(2)),
                alt(vec![
                    seq(vec![
                        alt(vec![seq(vec![
                            Term::Marker("x", V::N(10)),
                            Term::Marker("z", V::N(30)),
                        ])]),
                        ch('q'),
                    ]),
                    seq(vec![Term::Marker("z", V::N(31)), ch('q')]),
                    ch('a'),
                ]),
            ]),
            |s| {
                if s.scope.get("x") == Some(V::N(1))
                    && s.scope.get("y") == Some(V::N(2))
                    && !s.scope.has("z")
                {
                    Some(V::N(10))
                } else {
                    Some(V::N(0))
                }
            },
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(10)));

        // Every alternative fails, evaluated in the root frame
        // where a leak would be visible (a rule frame pop would
        // mask it): parent atoms keep their values, the added
        // atom is gone, and the cursor is back at the mark.
        let term = alt(vec![
            seq(vec![
                Term::Marker("x", V::N(10)),
                Term::Marker("z", V::N(30)),
                ch('q'),
            ]),
            seq(vec![Term::Marker("y", V::N(20)), ch('q')]),
        ]);
        let mut state = State::new(&g, "a", 0);
        state.scope.put("x", V::N(1));
        state.scope.put("y", V::N(2));
        assert!(!state.term(&term, UNBOUND, false));
        assert_eq!(state.cursor, 0);
        assert_eq!(state.scope.get("x"), Some(V::N(1)));
        assert_eq!(state.scope.get("y"), Some(V::N(2)));
        assert!(!state.scope.has("z"));

        // A deletion tombstone in the split frame is rebuilt
        // back into the parent key it shadowed, not merged as
        // a deletion the failed alternative never committed to.
        let mut scope = Scope::<V>::new();
        scope.put("x", V::N(1));
        scope.put("y", V::N(2));
        scope.split_frame();
        let point = scope.split_restore_point();
        scope.set_entry("x", None);
        scope.put("z", V::N(3));
        scope.restore_split(point);
        scope.merge_frame();
        assert_eq!(scope.get("x"), Some(V::N(1)));
        assert_eq!(scope.get("y"), Some(V::N(2)));
        assert!(!scope.has("z"));
    }

    #[test]
    fn memo_cache_many_positions_and_repeated_delta_replay() {
        // The memo cache keys on `(cursor, rule)` through the
        // FxHash-style hasher: many distinct positions must each
        // insert and hit their own entry (a mix that collapsed
        // sequential offsets would still be correct through
        // `HashMap` equality, so this pins the observable
        // contract — every position's result, in order — while
        // the execution count below pins that hits really hit).
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let item = g.put_custom("item", move |s| {
            counter.set(counter.get() + 1);
            if s.input.as_bytes().get(s.cursor) != Some(&b'a') {
                return None;
            }
            s.cursor += 1;
            Some(V::N(1))
        });
        g.top = g.put_term(
            "top",
            Term::Repeated {
                rule: item,
                list: "items",
                min: 0,
            },
            |s| s.scope.get("items"),
        );
        let input = "a".repeat(128);
        assert_eq!(
            parse(&g, &input).ok(),
            Some(V::List(vec![V::N(1); 128]))
        );
        // One execution per position plus the failing probe at
        // the end; no position re-executed another's entry.
        assert_eq!(executions.get(), 129);

        // A cache hit replays the stored scope delta by
        // reference, cloning each entry into the scope: the
        // stored delta must survive the first replay (and the
        // backtrack that undoes it) so a second hit replays the
        // same write again, with the rule executed only once.
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let custom = g.put_custom("custom", move |s| {
            counter.set(counter.get() + 1);
            s.scope.put("leak", V::N(99));
            s.cursor += 1;
            Some(V::N(1))
        });
        let named = || Term::Named {
            rule: custom,
            store: "c",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![named(), ch('b')]),
                seq(vec![named(), ch('c')]),
                seq(vec![named(), ch('d')]),
            ]),
            |s| s.scope.get("leak"),
        );
        assert_eq!(parse(&g, "ad").ok(), Some(V::N(99)));
        assert_eq!(executions.get(), 1);
    }

    #[test]
    fn shallower_failure_never_replaces_longest_error() {
        // The allocation guard on the terminals / Fail /
        // unknown rule must mirror the longest-only collector
        // exactly: a failure shallower than the furthest filed
        // error is dropped (its joined literal / cloned word /
        // reason / formatted message is never built), one at
        // exactly that position is kept beside it, and a
        // deeper one replaces the lot. A guard off by one in
        // either direction breaks one of these.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        let mut state = State::new(&g, "ab", 0);
        state.store(
            1,
            Sugg::Empty,
            Reason::Delayed(
                "argument.literal.incorrect",
                vec!["b".to_string()],
            ),
        );
        // Shallower: dropped, furthest error untouched.
        assert!(!state.term(&ch('x'), UNBOUND, false));
        assert_eq!(state.errors.len(), 1);
        assert!(matches!(
            &state.errors[0].1,
            Reason::Delayed(_, args) if args == &vec!["b".to_string()]
        ));
        assert_eq!(state.first_error().cursor, 1);
        // Exactly as deep: kept beside the first.
        state.cursor = 1;
        assert!(!state.term(&ch('x'), UNBOUND, false));
        assert_eq!(state.errors.len(), 2);
        // Shallower Word / Fail / unknown rule: all dropped.
        state.cursor = 0;
        assert!(!state.term(&Term::Word("zz".to_string()), UNBOUND, false));
        assert!(!state.term(
            &Term::Fail(Reason::Delayed("argument.id.invalid", Vec::new())),
            UNBOUND,
            false
        ));
        assert_eq!(state.parse(999), None);
        assert_eq!(state.errors.len(), 2);
        assert_eq!(state.last_cursor, 1);
        // Deeper: replaces every shallower entry.
        state.cursor = 2;
        assert!(!state.term(&ch('x'), UNBOUND, false));
        assert_eq!(state.errors.len(), 1);
        assert_eq!(state.last_cursor, 2);
    }

    #[test]
    fn scope_take_moves_value_and_tombstones_entry() {
        // The hasitem actions move their pair/group lists out
        // of the popping frame with `take` instead of cloning
        // them with `get`: the value comes out whole, the
        // entry is gone (a second take finds nothing), a
        // sibling is untouched, and an inner frame's take
        // cannot reach the outer frame's same-named entry.
        let mut scope = Scope::<V>::new();
        scope.put("x", V::N(1));
        scope.put("y", V::N(2));
        assert_eq!(scope.take("x"), Some(V::N(1)));
        assert!(!scope.has("x"));
        assert_eq!(scope.take("x"), None);
        assert_eq!(scope.get("y"), Some(V::N(2)));
        scope.push_frame();
        scope.put("y", V::N(20));
        assert_eq!(scope.take("y"), Some(V::N(20)));
        scope.pop_frame();
        assert_eq!(scope.get("y"), Some(V::N(2)));
        // In a split frame the entry is the parent's key with
        // a null value, so taking it moves out nothing and
        // the tombstone merges back as a deletion of the
        // parent entry — the `set_entry(atom, None)` path,
        // not a resurrection of the parent's value.
        scope.split_frame();
        assert_eq!(scope.take("y"), None);
        scope.merge_frame();
        assert!(!scope.has("y"));
    }

    #[test]
    fn bedrock_hasitem_take_actions_keep_exact_shape() {
        // Pair/group/top actions now `take` their lists and
        // the `braced` marker is an empty list: the list,
        // bare, empty-braced and junk shapes must come out
        // exactly as the cloning actions produced them, keys
        // lower-cased in place and values' case untouched.
        assert_eq!(
            parse_bedrock_hasitem("[{ITEM=STONE,quantity=2},{item=diamond,data=-1}]"),
            vec![
                vec![
                    ("item".to_string(), "STONE".to_string()),
                    ("quantity".to_string(), "2".to_string()),
                ],
                vec![
                    ("item".to_string(), "diamond".to_string()),
                    ("data".to_string(), "-1".to_string()),
                ],
            ]
        );
        assert_eq!(
            parse_bedrock_hasitem("item=stone,quantity=0"),
            vec![vec![
                ("item".to_string(), "stone".to_string()),
                ("quantity".to_string(), "0".to_string()),
            ]]
        );
        // Empty braced group: the marker alone still makes it
        // a real (then malformed, item-less) group, and a
        // junk piece still fails closed through the pair
        // action finding no key/val to take.
        assert_eq!(
            parse_bedrock_hasitem("{}"),
            vec![Vec::<(String, String)>::new()]
        );
        assert_eq!(
            parse_bedrock_hasitem("{foo,item=stone}"),
            vec![Vec::<(String, String)>::new()]
        );
    }

    #[test]
    fn action_and_custom_reenter_parse() {
        // Rule execution no longer clones the action/custom
        // `Rc` before calling it; both must still be able to
        // parse further rules mid-call (the grammar borrow
        // they run under is shared and outlives the call).
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let inner = g.put_custom("inner", move |s| {
            counter.set(counter.get() + 1);
            s.cursor += 1;
            Some(V::N(3))
        });
        let middle = g.put_term("middle", ch('a'), move |s| s.parse(inner));
        let named_middle = Term::Named {
            rule: middle,
            store: "m",
        };
        g.top = g.put_term("top", seq(vec![named_middle]), |s| s.scope.get("m"));
        assert_eq!(parse(&g, "ab").ok(), Some(V::N(3)));
        assert_eq!(executions.get(), 1);

        // A custom rule parsing another custom rule, then a
        // memoised re-entry at the same position: the inner
        // rule runs once, the hit returns the same value and
        // end cursor.
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let inner = g.put_custom("inner", move |s| {
            counter.set(counter.get() + 1);
            s.cursor += 1;
            Some(V::N(3))
        });
        let outer = g.put_custom("outer", move |s| {
            s.cursor += 1;
            s.parse(inner)
        });
        g.top = outer;
        let mut state = State::new(&g, "ab", 0);
        assert_eq!(state.parse(outer), Some(V::N(3)));
        assert_eq!(state.cursor, 2);
        state.cursor = 0;
        assert_eq!(state.parse(outer), Some(V::N(3)));
        assert_eq!(state.cursor, 2);
        assert_eq!(executions.get(), 1);
    }

    #[test]
    fn pure_custom_rule_keeps_scope_cursor_and_memo_semantics() {
        // A pure custom rule (the hasitem key/val/junk scans)
        // skips the scope snapshot clone and write logging a
        // writing custom rule needs. That must be unobservable:
        // a failing pure rule that advanced the cursor leaves
        // the caller's atoms and cursor exactly as a restored
        // snapshot would, a succeeding one memoises and hits
        // without re-executing, and a pure rule that reads the
        // scope still stays unmemoised across markers.
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<V>::new();
        let fail = g.put_custom_pure("fail", |s| {
            s.cursor += 1;
            None
        });
        let ok = g.put_custom_pure("ok", move |s| {
            counter.set(counter.get() + 1);
            s.cursor += 1;
            Some(V::N(5))
        });
        let named_fail = Term::Named {
            rule: fail,
            store: "f",
        };
        let named_ok = Term::Named {
            rule: ok,
            store: "o",
        };
        g.top = g.put_term(
            "top",
            seq(vec![
                Term::Marker("keep", V::N(7)),
                alt(vec![seq(vec![named_fail, ch('x')]), named_ok]),
            ]),
            |s| match (s.scope.get("keep"), s.scope.get("o")) {
                (Some(V::N(7)), Some(V::N(5))) => Some(V::N(12)),
                _ => Some(V::N(0)),
            },
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(12)));
        assert_eq!(executions.get(), 1);

        // Direct re-entry at the same position hits the memo
        // entry (empty delta: nothing to replay into the
        // caller's frame) instead of re-executing.
        let mut state = State::new(&g, "a", 0);
        state.scope.put("keep", V::N(7));
        assert_eq!(state.parse(ok), Some(V::N(5)));
        assert_eq!(state.cursor, 1);
        state.cursor = 0;
        assert_eq!(state.parse(ok), Some(V::N(5)));
        assert_eq!(state.cursor, 1);
        assert_eq!(executions.get(), 2);
        assert_eq!(state.scope.get("keep"), Some(V::N(7)));
        assert!(!state.scope.has("o"));

        // Reading the scope still poisons memoisation for a
        // pure rule: the same position under a different
        // marker must produce that marker's value.
        let mut g = Grammar::<V>::new();
        let read = g.put_custom_pure("read", |s| s.scope.get("mode"));
        let named_read = || Term::Named {
            rule: read,
            store: "r",
        };
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![
                    Term::Marker("mode", V::N(1)),
                    named_read(),
                    ch('x'),
                ]),
                seq(vec![Term::Marker("mode", V::N(2)), named_read()]),
            ]),
            |s| s.scope.get("r"),
        );
        assert_eq!(parse(&g, "a").ok(), Some(V::N(2)));
    }

    #[test]
    fn bedrock_hasitem_item_validation_is_borrowed_split() {
        // `item=` validation runs the identifier owner's
        // borrowed split instead of building (and dropping)
        // the canonical string: every spelling the allocating
        // form accepted still parses with its written value
        // untouched — bare, explicit and empty (defaulted)
        // namespace, any case, path punctuation — and every
        // spelling it refused still fails closed beside
        // `quantity=0`, where an unmatched item would match
        // everyone.
        for value in [
            "stone",
            "minecraft:stone",
            ":stone",
            "MINECRAFT:STONE",
            "custom:thing-1.2",
            "minecraft:stone_bricks",
        ] {
            assert_eq!(
                parse_bedrock_hasitem(&format!("{{item={value},quantity=0}}")),
                vec![vec![
                    ("item".to_string(), value.to_string()),
                    ("quantity".to_string(), "0".to_string()),
                ]],
                "{value}"
            );
        }
        for value in [
            "minecraft:",
            ":",
            "a:b:c",
            "..:stone",
            "a/b:stone",
            "sto ne",
            "st\u{f6}ne",
        ] {
            assert_eq!(
                parse_bedrock_hasitem(&format!("{{item={value},quantity=0}}")),
                vec![Vec::<(String, String)>::new()],
                "{value}"
            );
        }
    }

    #[test]
    fn chars_terminal_fast_failure_files_identical_store() {
        // The ASCII fast failure (and the end-of-input one)
        // must be indistinguishable from the skip-then-read
        // slow path: same cursor (unmoved), same single store
        // at that cursor with the joined literal, suggestions
        // only when collected, nothing stored while silent or
        // shallower than the furthest error, and an `accept`
        // predicate still consulted for a present char but
        // never at the end of input.
        let mut g = Grammar::<V>::new();
        g.top = g.put_term("top", ch('a'), |_| Some(V::N(1)));
        let brace_or_bracket = Term::Chars {
            values: vec!['{', '['],
            accept: None,
        };
        for collect in [false, true] {
            let mut state = State::new(&g, "]", 0);
            state.collect_suggestions = collect;
            assert!(!state.term(&brace_or_bracket, UNBOUND, false));
            assert_eq!(state.cursor, 0);
            assert_eq!(state.errors.len(), 1);
            assert_eq!(state.last_cursor, 0);
            match (&state.errors[0].0, &state.errors[0].1) {
                (Sugg::Empty, Reason::Delayed(key, args)) if !collect => {
                    assert_eq!(*key, "argument.literal.incorrect");
                    assert_eq!(args, &vec!["{|[".to_string()]);
                }
                (Sugg::Values(values), Reason::Delayed(key, args)) if collect => {
                    assert_eq!(values.as_slice(), ["{".to_string(), "[".to_string()]);
                    assert_eq!(*key, "argument.literal.incorrect");
                    assert_eq!(args, &vec!["{|[".to_string()]);
                }
                other => panic!("collect={collect}: {other:?}"),
            }
        }
        // Silent: no store, cursor unmoved.
        let mut state = State::new(&g, "b", 0);
        assert!(!state.term(&ch('a'), UNBOUND, true));
        assert!(state.errors.is_empty());
        assert_eq!(state.cursor, 0);
        // Shallower than the furthest error: dropped, as the
        // slow path's guard dropped it.
        let mut state = State::new(&g, "ab", 0);
        state.store(
            1,
            Sugg::Empty,
            Reason::Delayed("argument.literal.incorrect", vec!["b".to_string()]),
        );
        assert!(!state.term(&ch('x'), UNBOUND, false));
        assert_eq!(state.errors.len(), 1);
        assert_eq!(state.cursor, 0);
        // End of input: failure stored at the end, cursor
        // unmoved there.
        for (input, at) in [("", 0), ("a", 1)] {
            let mut state = State::new(&g, input, at);
            assert!(!state.term(&ch(','), UNBOUND, false), "{input:?}");
            assert_eq!(state.cursor, at, "{input:?}");
            assert_eq!(state.errors.len(), 1, "{input:?}");
            assert_eq!(state.last_cursor, input.len() as isize, "{input:?}");
        }
        // A whitespace-only tail is not the end-of-input fast
        // path: the slow path skips it, stores at the end,
        // and resets the cursor to before the whitespace.
        let mut state = State::new(&g, "a ", 1);
        assert!(!state.term(&ch(','), UNBOUND, false));
        assert_eq!(state.cursor, 1);
        assert_eq!(state.last_cursor, 2);
        // An `accept` predicate is still consulted for a
        // present ASCII char: a digit terminal accepts `5`
        // (no fast failure past the predicate) and rejects
        // `x` with the cursor unmoved.
        let digit = Term::Chars {
            values: Vec::new(),
            accept: Some(|c: char| c.is_ascii_digit()),
        };
        let mut state = State::new(&g, "5", 0);
        assert!(state.term(&digit, UNBOUND, false));
        assert_eq!(state.cursor, 1);
        let mut state = State::new(&g, "x", 0);
        assert!(!state.term(&digit, UNBOUND, false));
        assert_eq!(state.cursor, 0);
    }

    #[test]
    fn top_result_is_not_cloned_into_a_cache_nobody_reads() {
        // `parse_for_commands` builds a fresh `State`, calls
        // `parse_top` once, and drops it keeping only the
        // result, so memoising the top result cloned it whole
        // into an entry no later parse in that `State` could
        // hit (for hasitem, every group/pair string). The
        // clone counter on the top action's value must stay
        // at zero, while a nested rule reached through two
        // alternatives at one position still memoises and
        // executes once. The inner rule's own value carries
        // a separate counter, so its legitimate cache clone
        // and hit clone do not count here.
        #[derive(Debug, PartialEq)]
        struct Counted(Rc<Cell<usize>>);
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.0.set(self.0.get() + 1);
                Self(self.0.clone())
            }
        }
        impl Value for Counted {
            fn list(_items: Vec<Self>) -> Self {
                Self(Rc::new(Cell::new(0)))
            }
        }
        let clones = Rc::new(Cell::new(0usize));
        let executions = Rc::new(Cell::new(0usize));
        let counter = executions.clone();
        let mut g = Grammar::<Counted>::new();
        let inner = g.put_custom("inner", move |s| {
            counter.set(counter.get() + 1);
            s.cursor += 1;
            Some(Counted(Rc::new(Cell::new(0))))
        });
        let named = || Term::Named {
            rule: inner,
            store: "i",
        };
        let top_clones = clones.clone();
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![named(), ch('b')]),
                seq(vec![named(), ch('c')]),
            ]),
            move |_| Some(Counted(top_clones.clone())),
        );
        let mut reader = Reader::new("ac");
        let result = g.parse_for_commands(&mut reader);
        assert!(result.is_ok());
        assert_eq!(reader.cursor, 2);
        assert_eq!(executions.get(), 1, "nested rule still memoised");
        assert_eq!(clones.get(), 0, "top result cloned for a dead entry");
    }

    #[test]
    fn unmemoised_custom_rule_builds_no_scope_delta() {
        // The scope delta is only read by a cache hit, so an
        // execution that stays uncached must not build one:
        // building it cloned every written entry out of the
        // frame (`frame_entry`) only to drop the vector with
        // the entry that was never inserted. A scope-reading
        // writing rule and a silent writing rule both stay
        // uncached and re-execute at the same position, their
        // writes still land in the caller's frame, and the
        // clone counter on the written value counts only the
        // rule's own `get`, never a delta clone.
        #[derive(Debug)]
        struct Counted(Rc<Cell<usize>>);
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.0.set(self.0.get() + 1);
                Self(self.0.clone())
            }
        }
        impl Value for Counted {
            fn list(_items: Vec<Self>) -> Self {
                Self(Rc::new(Cell::new(0)))
            }
        }
        let clones = Rc::new(Cell::new(0usize));
        let executions = Rc::new(Cell::new(0usize));

        // Scope-reading: the `get` clone is the one legitimate
        // clone per execution; a delta would add a second.
        let mut g = Grammar::<Counted>::new();
        let counter = executions.clone();
        let written = clones.clone();
        let read_write = g.put_custom("read_write", move |s| {
            counter.set(counter.get() + 1);
            s.scope.put("leak", Counted(written.clone()));
            s.cursor += 1;
            s.scope.get("leak")
        });
        let mut state = State::new(&g, "a", 0);
        assert!(state.parse(read_write).is_some());
        assert_eq!(state.cursor, 1);
        assert!(state.scope.has("leak"), "the write itself still lands");
        assert_eq!(clones.get(), 1, "delta cloned the written entry");
        // Tombstone the first write so the second execution's
        // scope snapshot has no counted value to clone; the
        // counter then isolates the delta clone alone.
        state.scope.set_entry("leak", None);
        state.cursor = 0;
        assert!(state.parse(read_write).is_some());
        assert_eq!(executions.get(), 2, "scope-reading rule re-executes");
        assert_eq!(clones.get(), 2, "one get clone per execution, no delta");

        // Silent: no read at all, so any clone is the delta's.
        let mut g = Grammar::<Counted>::new();
        let counter = executions.clone();
        let written = clones.clone();
        let write = g.put_custom("write", move |s| {
            counter.set(counter.get() + 1);
            s.scope.put("leak", Counted(written.clone()));
            s.cursor += 1;
            Some(Counted(written.clone()))
        });
        let mut state = State::new(&g, "a", 0);
        assert!(state.parse_with(write, UNBOUND, true, true).is_some());
        assert_eq!(state.cursor, 1);
        assert!(state.scope.has("leak"), "the write itself still lands");
        assert_eq!(clones.get(), 2, "silent delta cloned the written entry");
        state.scope.set_entry("leak", None);
        state.cursor = 0;
        assert!(state.parse_with(write, UNBOUND, true, true).is_some());
        assert_eq!(executions.get(), 4, "silent rule re-executes");
        assert_eq!(clones.get(), 2);
    }
}
