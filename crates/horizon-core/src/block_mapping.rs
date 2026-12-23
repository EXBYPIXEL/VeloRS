//! New-version blockstate -> older-client substitute/update mapping
//! (multi-version prep lane R13).
//!
//! Decision this serves (EXBY, 2026-12-17): velors is native on the new
//! version, but lower protocols (e.g. 1.21.50 clients) must also join;
//! blocks/states the old client does not know get a substitute or an
//! updated (translated) state instead of being sent verbatim. This
//! module is the data-driven table + fallback logic for that downgrade.
//! It is prep only: nothing calls it yet, it sends nothing on the wire,
//! and it must not be described as live multi-version support until a
//! production chunk/update path resolves through it and EXBY's phone
//! test on the old client passes.
//!
//! Ownership boundaries, deliberately:
//! * The native/old Bedrock protocol numbers are NOT duplicated here.
//!   `src/config.rs` owns the Bedrock wire identity (see
//!   [`crate::version`]); callers pass the native protocol and the
//!   joining client's protocol in as [`ClientProtocol`] values, and
//!   rules carry the [`ProtocolRange`] they apply to. A rule written
//!   for 1.21.50 clients therefore states its range in data at the
//!   call site that knows the number, not as a literal in this crate.
//! * No registry data is fabricated here. The seed tables below are
//!   EMPTY: the tree has no new-version -> 1.21.50 downgrade table to
//!   copy from. The nearest in-tree table, `src/registry.rs`, is the
//!   1.21.50 registry itself plus Bedrock<->Horizon (Java-shaped)
//!   translation -- a different mapping, in the root crate, which
//!   horizon-core cannot depend on (the root depends on this crate).
//!   When real rows arrive (generated from a new-version registry
//!   diffed against the 1.21.50 registry, or a manual decision), each
//!   row must carry its [`Provenance`]; the builder refuses rows
//!   without one, and refuses [`Origin::SyntheticTest`] rows outright.
//!   Test rows use the synthetic `example:` namespace
//!   and [`Origin::SyntheticTest`] so they can never be mistaken for
//!   registry data. The shipped builder refuses the `example:`
//!   namespace in every row kind (rule source/target as well as
//!   exact-state/any-state rows, which carry no [`Provenance`]
//!   field), so a copied test row cannot reach a client merely by
//!   relabelling its provenance origin.
//! * This is a one-way downgrade. Substitute/update mappings are
//!   many-to-one and lossy ([`MappingKind::is_lossy`]); there is no
//!   reverse lookup, and a substituted state must never be written
//!   back into the native world.
//!
//! Resolution order in [`BlockMappingTable::resolve`] (never silent:
//! the [`Resolution`] reports which step fired and which source
//! properties were dropped, so the caller can log/count it):
//! 1. Client protocol >= native protocol: identity, no mapping.
//! 2. Best matching rule for the client's protocol range
//!    (exact-state beats property-subset beats any-state; within
//!    property-subset, more constrained properties win; narrower
//!    protocol range wins within one specificity). Same-specificity
//!    overlaps of equal subset size and equal range width -- the
//!    tie that ordering cannot decide -- are refused at build
//!    time, so this step is deterministic and insertion-order
//!    independent.
//! 3. The exact state is registered as known to the old client
//!    (caller-supplied exact-state data): identity.
//! 4. The block is registered as known in any state: identity,
//!    properties passed through untouched.
//! 5. The caller's [`FallbackPolicy`]: refuse (`None`) by default,
//!    or substitute a caller-supplied state (e.g. the caller, which
//!    owns the registry, passes its air state). This module does not
//!    hardcode what "hidden/air" is for any version.
//!
//! Runtime tables: the const [`RawRule`] rows above cannot carry a
//! table loaded at install time (the fetched GeyserMC
//! `geyser_block_mapping.json` is 35k runtime rows; forcing it
//! through `&'static` rows would mean leaking every string).
//! [`OwnedRule`] + [`BlockMappingTable::build_owned`] are the owned
//! equivalent under the exact same validation, and
//! [`BlockMappingTable::build_from_geyser_json`] ingests that
//! Geyser shape directly: one entry per native (Java) state id, in
//! registry order, paired with the caller's native states. Exact-
//! state rules (the Geyser bulk) are hash-indexed, so building and
//! resolving a full-size table never scans sibling states.

use std::collections::{
    btree_map::Entry as BTreeEntry, hash_map::Entry as HashEntry, BTreeMap, HashMap,
    HashSet,
};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};

use crate::identifier::Identifier;

/// A Bedrock client protocol number, supplied by the caller (the
/// numbers themselves are owned by `src/config.rs`, not this crate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientProtocol(u32);

impl ClientProtocol {
    #[must_use]
    pub const fn new(protocol: u32) -> Self {
        Self(protocol)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Protocols a rule applies to: `min <= client < max_exclusive`;
/// `max_exclusive: None` means "every protocol from `min` up" (still
/// only consulted for clients below the native protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolRange {
    pub min: ClientProtocol,
    pub max_exclusive: Option<ClientProtocol>,
}

impl ProtocolRange {
    #[must_use]
    pub const fn new(min: ClientProtocol, max_exclusive: Option<ClientProtocol>) -> Self {
        Self { min, max_exclusive }
    }

    /// Every protocol strictly below `max_exclusive`.
    #[must_use]
    pub const fn below(max_exclusive: ClientProtocol) -> Self {
        Self {
            min: ClientProtocol(0),
            max_exclusive: Some(max_exclusive),
        }
    }

    #[must_use]
    pub fn contains(self, client: ClientProtocol) -> bool {
        client >= self.min && self.max_exclusive.is_none_or(|max| client < max)
    }

    fn is_valid(self) -> bool {
        self.max_exclusive.is_none_or(|max| self.min < max)
    }

    fn overlaps(self, other: Self) -> bool {
        let self_end = self.max_exclusive.map_or(u64::MAX, |p| u64::from(p.0));
        let other_end = other.max_exclusive.map_or(u64::MAX, |p| u64::from(p.0));
        u64::from(self.min.0) < other_end && u64::from(other.min.0) < self_end
    }

    /// Width for tie-breaking: the narrower range is the more
    /// specific statement about a client generation.
    fn width(self) -> u64 {
        self.max_exclusive
            .map_or(u64::MAX, |max| u64::from(max.0 - self.min.0))
    }

    /// Tie-break within equal width. Two unbounded ranges both have
    /// width `u64::MAX`, but the one starting later is a strict
    /// subset of the other, so it is decidably narrower and its
    /// `min` decides. Bounded ranges report 0 here: equal-width
    /// bounded overlaps are shifted, neither contains the other,
    /// and they stay ambiguous at build time.
    fn unbounded_min(self) -> u32 {
        if self.max_exclusive.is_none() {
            self.min.0
        } else {
            0
        }
    }
}

/// One block-state property value. Bedrock states carry exactly
/// these three shapes (bool / int / string).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PropValue {
    Bool(bool),
    Int(i64),
    Str(Box<str>),
}

/// Const-table form of [`PropValue`] for raw data rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawPropValue {
    Bool(bool),
    Int(i64),
    Str(&'static str),
}

impl From<RawPropValue> for PropValue {
    fn from(raw: RawPropValue) -> Self {
        match raw {
            RawPropValue::Bool(v) => Self::Bool(v),
            RawPropValue::Int(v) => Self::Int(v),
            RawPropValue::Str(v) => Self::Str(v.into()),
        }
    }
}

/// An owned blockstate: identifier plus properties sorted by name,
/// duplicates refused. Sorting at construction makes equality and
/// subset checks order-independent for callers, and makes the
/// derived `Ord`/`Hash` agree with `Eq`, so states can key palette
/// caches and exact-state sets directly, without cloning.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockState {
    id: Identifier,
    props: Vec<(Box<str>, PropValue)>,
}

impl BlockState {
    pub fn new(
        id: Identifier,
        props: impl IntoIterator<Item = (Box<str>, PropValue)>,
    ) -> Result<Self, MappingError> {
        let mut props: Vec<(Box<str>, PropValue)> = props.into_iter().collect();
        for (name, _) in &props {
            if !valid_prop_name(name) {
                return Err(MappingError::InvalidPropName(name.clone()));
            }
        }
        // Unstable sort is enough: names are the whole key, so
        // unique names have one total order either way, and equal
        // names are refused as duplicates right below regardless
        // of their relative order. It also avoids the stable
        // sort's scratch allocation on every constructed state
        // (one per Geyser target row at build time).
        props.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        // One windows scan, not any()+find(): the second scan
        // re-walked every adjacent pair of every constructed
        // state (one per Geyser target row at build time) to
        // rediscover the duplicate the first scan had found.
        if let Some(pair) = props.windows(2).find(|pair| pair[0].0 == pair[1].0) {
            return Err(MappingError::DuplicateProp(pair[0].0.clone()));
        }
        Ok(Self { id, props })
    }

    #[must_use]
    pub fn bare(id: Identifier) -> Self {
        Self {
            id,
            props: Vec::new(),
        }
    }

    #[must_use]
    pub fn id(&self) -> &Identifier {
        &self.id
    }

    #[must_use]
    pub fn props(&self) -> &[(Box<str>, PropValue)] {
        &self.props
    }

    #[must_use]
    pub fn prop(&self, name: &str) -> Option<&PropValue> {
        self.props
            .binary_search_by(|(n, _)| n.as_ref().cmp(name))
            .ok()
            .map(|index| &self.props[index].1)
    }
}

/// Bedrock state names are lowercase identifiers, optionally
/// namespaced (`minecraft:cardinal_direction`).
fn valid_prop_name(name: &str) -> bool {
    // Single pass over the bytes: the old form scanned the name
    // once for the charset and again counting ':' (plus the
    // start/end checks), on every prop of every constructed
    // state. Same acceptance: non-empty, lowercase/digit/'_'/':'
    // only, at most one ':', and ':' neither first nor last.
    let bytes = name.as_bytes();
    let mut colons = 0u8;
    for (index, &b) in bytes.iter().enumerate() {
        match b {
            b'a'..=b'z' | b'0'..=b'9' | b'_' => {}
            b':' => {
                colons += 1;
                if colons > 1 || index == 0 || index + 1 == bytes.len() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    !bytes.is_empty()
}

/// Const-table form of [`BlockState`]: one row of generated/manual
/// data, validated and owned by [`BlockMappingTable::build`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawBlockState {
    pub id: &'static str,
    pub props: &'static [(&'static str, RawPropValue)],
}

impl RawBlockState {
    #[must_use]
    pub const fn bare(id: &'static str) -> Self {
        Self { id, props: &[] }
    }

    #[must_use]
    pub const fn with_props(
        id: &'static str,
        props: &'static [(&'static str, RawPropValue)],
    ) -> Self {
        Self { id, props }
    }

    fn to_owned_state(self) -> Result<BlockState, MappingError> {
        let id = Identifier::parse_namespaced(self.id)
            .ok_or_else(|| MappingError::InvalidId(self.id.into()))?;
        BlockState::new(
            id,
            self.props
                .iter()
                .map(|(name, value)| ((*name).into(), PropValue::from(*value))),
        )
    }
}

/// How a rule's source pattern matches a native blockstate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    /// Source properties must equal the state's properties exactly.
    ExactState,
    /// Source properties must be a subset of the state's; the target
    /// is fixed, so unmatched source properties are dropped and
    /// reported in [`Resolution::dropped_props`].
    PropertySubset,
    /// Any state of the source block (source props must be empty).
    AnyState,
}

impl MatchMode {
    fn specificity(self) -> u8 {
        match self {
            Self::ExactState => 2,
            Self::PropertySubset => 1,
            Self::AnyState => 0,
        }
    }
}

/// What a rule does to the state for the old client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MappingKind {
    /// The state exists as-is on the old client (target == source).
    /// Recorded as a rule when the exact-registry data cannot say so.
    Exact,
    /// Same block, properties translated/clamped/dropped to a state
    /// the old client knows (the "update" half of the decision).
    StateUpdate,
    /// A different block stands in for one the old client lacks
    /// (the "substitute" half).
    Substitute,
    /// The block is hidden from the old client; the target is
    /// whatever the data says to show instead (this module does not
    /// hardcode an air id for any version).
    Hidden,
}

impl MappingKind {
    /// Everything except [`MappingKind::Exact`] loses information
    /// and must never be written back to the native world.
    #[must_use]
    pub fn is_lossy(self) -> bool {
        self != Self::Exact
    }
}

/// Where a data row came from. Mandatory per row: a mapping without
/// a stated source is indistinguishable from a fabricated one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub origin: Origin,
    /// File/table/decision the row came from; must be non-empty.
    pub reference: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Copied from a table already in this tree.
    InTreeTable,
    /// Generated by diffing a new-version registry against the
    /// old-client registry.
    GeneratedFromRegistry,
    /// A deliberate manual choice (nearest visual/functional match).
    ManualDecision,
    /// Copied from an external mapping table fetched at install
    /// time (e.g. the pinned GeyserMC mappings, MIT); the
    /// reference names the file/revision, and the rows are never
    /// redistributed from this tree.
    ExternalTable,
    /// Synthetic test data only; never valid in a shipped table.
    SyntheticTest,
}

impl Provenance {
    #[must_use]
    pub const fn new(origin: Origin, reference: &'static str) -> Self {
        Self { origin, reference }
    }
}

/// One raw downgrade rule (const data row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRule {
    pub source: RawBlockState,
    pub match_mode: MatchMode,
    pub target: RawBlockState,
    pub kind: MappingKind,
    pub applies_to: ProtocolRange,
    pub provenance: Provenance,
}

/// Runtime form of [`RawRule`]: owned states, for tables loaded
/// at install/startup (Geyser JSON, a generated registry diff)
/// instead of compiled in as const rows. Validated by
/// [`BlockMappingTable::build_owned`] under exactly the rules
/// [`BlockMappingTable::build`] applies to const rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedRule {
    pub source: BlockState,
    pub match_mode: MatchMode,
    pub target: BlockState,
    pub kind: MappingKind,
    pub applies_to: ProtocolRange,
    pub provenance: Provenance,
}

/// A validated, owned rule inside a built table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    source: BlockState,
    match_mode: MatchMode,
    target: BlockState,
    kind: MappingKind,
    applies_to: ProtocolRange,
    provenance: Provenance,
}

impl Rule {
    #[must_use]
    pub fn source(&self) -> &BlockState {
        &self.source
    }

    #[must_use]
    pub fn target(&self) -> &BlockState {
        &self.target
    }

    #[must_use]
    pub fn match_mode(&self) -> MatchMode {
        self.match_mode
    }

    #[must_use]
    pub fn kind(&self) -> MappingKind {
        self.kind
    }

    #[must_use]
    pub fn applies_to(&self) -> ProtocolRange {
        self.applies_to
    }

    #[must_use]
    pub fn provenance(&self) -> Provenance {
        self.provenance
    }

    /// Could some state match both patterns? Used to refuse
    /// ambiguous same-specificity overlaps at build time.
    fn pattern_overlaps(&self, other: &Self) -> bool {
        if self.source.id != other.source.id {
            return false;
        }
        match (self.match_mode, other.match_mode) {
            (MatchMode::AnyState, _) | (_, MatchMode::AnyState) => true,
            (MatchMode::ExactState, MatchMode::ExactState) => {
                self.source.props == other.source.props
            }
            (MatchMode::ExactState, MatchMode::PropertySubset) => other
                .source
                .props
                .iter()
                .all(|(name, value)| self.source.prop(name) == Some(value)),
            (MatchMode::PropertySubset, MatchMode::ExactState) => other.pattern_overlaps(self),
            (MatchMode::PropertySubset, MatchMode::PropertySubset) => self
                .source
                .props
                .iter()
                .all(|(name, value)| {
                    other.source.prop(name).is_none_or(|v| v == value)
                }),
        }
    }
}

/// What to do when no rule and no exact-registry entry covers a
/// state for an old client.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum FallbackPolicy {
    /// Refuse: `resolve` returns `None` and the caller decides
    /// (log, count, kick, hide). The default, so an incomplete
    /// table is loud instead of silently wrong.
    #[default]
    Refuse,
    /// Substitute this caller-supplied state (the caller owns the
    /// registry and knows its air/placeholder state).
    Substitute(BlockState),
}

/// Which resolution step fired. Reported, never silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolutionKind {
    /// Client is at/above the native protocol; state sent as-is.
    NativeIdentity,
    /// A table rule fired.
    Rule(MappingKind),
    /// State is in the caller-supplied exact-state registry data.
    ExactState,
    /// Block is registered known in any state; props passed through.
    ExactBlockAnyState,
    /// [`FallbackPolicy::Substitute`] fired.
    Fallback,
}

impl ResolutionKind {
    #[must_use]
    pub fn is_lossy(self) -> bool {
        match self {
            Self::NativeIdentity | Self::ExactState | Self::ExactBlockAnyState => false,
            Self::Rule(kind) => kind.is_lossy(),
            Self::Fallback => true,
        }
    }
}

/// The result of resolving one native state for one client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub target: BlockState,
    pub kind: ResolutionKind,
    /// Source properties absent (or changed) in the target, sorted.
    pub dropped_props: Vec<Box<str>>,
    /// Provenance of the rule that fired, when one did.
    pub provenance: Option<Provenance>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingError {
    InvalidId(Box<str>),
    InvalidPropName(Box<str>),
    DuplicateProp(Box<str>),
    /// A rule/exact row with an empty provenance reference.
    MissingProvenance,
    /// A synthetic-test row in a shipped table.
    SyntheticProvenance,
    /// PropertySubset rule with no source properties: it would match
    /// any state yet outrank an AnyState rule.
    EmptyPropertySubset,
    /// Exact rule whose match mode is broader than ExactState: it
    /// would collapse differing states while reporting non-lossy.
    ExactRuleNotExactState,
    /// The same exact state listed twice (after prop sorting).
    DuplicateExactState,
    /// The same any-state block listed twice.
    DuplicateExactAnyStateBlock,
    /// `min >= max_exclusive`.
    InvalidProtocolRange,
    /// AnyState rule carrying source properties.
    AnyStateWithProps,
    /// Kind/target mismatch (e.g. Substitute to the same block,
    /// Exact to a different state, StateUpdate changing the block).
    KindTargetMismatch,
    /// Two same-specificity, same-range-width rules can match the
    /// same state for an overlapping protocol range; the narrower-
    /// range tie-break cannot decide between them, so resolution
    /// would be arbitrary.
    AmbiguousRules,
}

impl fmt::Display for MappingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(f, "invalid block id: {id}"),
            Self::InvalidPropName(name) => write!(f, "invalid state property name: {name}"),
            Self::DuplicateProp(name) => write!(f, "duplicate state property: {name}"),
            Self::MissingProvenance => f.write_str("mapping row without provenance reference"),
            Self::SyntheticProvenance => f.write_str("synthetic-test row in shipped mapping table"),
            Self::EmptyPropertySubset => {
                f.write_str("property-subset rule with no source properties")
            }
            Self::ExactRuleNotExactState => {
                f.write_str("exact mapping rule without exact-state match mode")
            }
            Self::DuplicateExactState => f.write_str("duplicate exact state row"),
            Self::DuplicateExactAnyStateBlock => {
                f.write_str("duplicate exact any-state block row")
            }
            Self::InvalidProtocolRange => f.write_str("empty protocol range"),
            Self::AnyStateWithProps => f.write_str("any-state rule with source properties"),
            Self::KindTargetMismatch => {
                f.write_str("mapping kind does not match source/target relationship")
            }
            Self::AmbiguousRules => {
                f.write_str("ambiguous same-specificity rules for overlapping protocols")
            }
        }
    }
}

impl std::error::Error for MappingError {}

/// Why a Geyser table was refused. Every variant names the entry
/// or the sizing fact instead of silently dropping/re-posing a
/// row: a dropped key would map states through a table nobody
/// audited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeyserError {
    /// Not the pinned JSON shape (array of entry objects), or
    /// an empty table (a truncated fetch, not a real mapping).
    Json(Box<str>),
    /// Entry count differs from the caller's native-state count:
    /// the table was sized against another registry.
    LengthMismatch { entries: usize, native_states: usize },
    /// One entry is malformed (unknown key, bad identifier, or a
    /// state value that is not bool/int/string).
    Entry { index: usize, reason: Box<str> },
    /// The converted rules failed table validation.
    Mapping(MappingError),
}

impl fmt::Display for GeyserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "geyser block mapping: {e}"),
            Self::LengthMismatch {
                entries,
                native_states,
            } => write!(
                f,
                "geyser block mapping has {entries} entries for {native_states} native states"
            ),
            Self::Entry { index, reason } => {
                write!(f, "geyser block mapping entry {index}: {reason}")
            }
            Self::Mapping(e) => write!(f, "geyser block mapping refused: {e}"),
        }
    }
}

impl std::error::Error for GeyserError {}

impl From<MappingError> for GeyserError {
    fn from(error: MappingError) -> Self {
        Self::Mapping(error)
    }
}

/// Census of a built Geyser table, by what each entry became, so
/// the caller can log/audit the conversion instead of trusting it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeyserStats {
    pub entries: usize,
    pub exact: usize,
    pub state_update: usize,
    pub substitute: usize,
}

/// Seed downgrade rules. EMPTY, on purpose (see module docs): no
/// in-tree new-version -> 1.21.50 table exists to seed from, and
/// inventing rows would fabricate registry data. Fill from a
/// generated registry diff / manual decisions, each row carrying
/// its [`Provenance`].
pub const SEED_RULES: &[RawRule] = &[];

/// Seed exact states known to the old client. EMPTY for the same
/// reason; the integrator supplies this from the old-client registry
/// it owns (e.g. derived from `src/registry.rs` data at the root).
pub const SEED_EXACT_STATES: &[RawBlockState] = &[];

/// Seed blocks known to the old client in any state. EMPTY, as above.
pub const SEED_EXACT_ANY_STATE_BLOCKS: &[&str] = &[];

/// Fx-style hasher (the rotate/xor/multiply scheme rustc uses
/// for its own trusted keys) for this module's hash maps.
///
/// Hashing a full [`BlockState`] -- identifier plus every prop
/// name/value -- is on the hot path twice over: once per
/// `resolve` into the exact-rule index, and again per palette
/// entry for dedup in `remap_palette`; building a Geyser table
/// hashes ~35k source states on insert. The default SipHash
/// pays for hash-flooding resistance these keys do not need:
/// they are registry block states / block ids constructed by
/// the caller, not attacker-chosen strings, and no map here
/// exposes iteration order, so the hasher cannot change any
/// observable result -- worst case under crafted keys is
/// slower buckets, never a wrong answer. Implemented locally
/// so this crate gains no dependency for one hasher.
#[derive(Clone, Copy, Default)]
struct FxHasher {
    hash: u64,
}

impl FxHasher {
    fn add(&mut self, word: u64) {
        // The rustc-hash seed; odd, so the multiply is a
        // bijection on u64 and no input bit is lost outright.
        const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(SEED);
    }
}

impl Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.hash
    }

    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let mut chunk = [0u8; 8];
            chunk.copy_from_slice(&bytes[..8]);
            self.add(u64::from_le_bytes(chunk));
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let mut chunk = [0u8; 4];
            chunk.copy_from_slice(&bytes[..4]);
            self.add(u64::from(u32::from_le_bytes(chunk)));
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let mut chunk = [0u8; 2];
            chunk.copy_from_slice(&bytes[..2]);
            self.add(u64::from(u16::from_le_bytes(chunk)));
            bytes = &bytes[2..];
        }
        if let Some(&byte) = bytes.first() {
            self.add(u64::from(byte));
        }
    }

    // The integer writes derived `Hash` actually emits (vec
    // length, enum discriminant, the str terminator byte, int
    // prop values): mix the word directly instead of routing
    // through the byte-chunk path above.
    fn write_u8(&mut self, value: u8) {
        self.add(u64::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.add(u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.add(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.add(value);
    }

    fn write_usize(&mut self, value: usize) {
        self.add(value as u64);
    }

    fn write_i64(&mut self, value: i64) {
        self.add(value as u64);
    }

    fn write_isize(&mut self, value: isize) {
        self.add(value as u64);
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;
type FastSet<T> = HashSet<T, BuildHasherDefault<FxHasher>>;

/// A validated downgrade table. Exact-state rules (the Geyser
/// bulk) are hash-indexed by full source state and stored only
/// there; broader rules are indexed by source block id. The split
/// is load-bearing: storing exact rules in the by-id vec too made
/// every resolve scan (and filter out) every sibling state of the
/// block, so the hash index bought nothing on the resolve path.
/// Exact-registry data is hash-indexed like the exact rules:
/// `resolve` consults it on every rule miss, and a sorted set
/// paid O(log n) identifier/prop string comparisons per lookup
/// (and per insert at build time) where one hash of the state
/// plus one equality check decides. No iteration order is
/// exposed, so the hasher cannot change any result.
#[derive(Clone, Debug, Default)]
pub struct BlockMappingTable {
    /// PropertySubset/AnyState rules only, by source block id.
    broader_rules_by_id: BTreeMap<Identifier, Vec<Rule>>,
    /// Exact-state rules by full source state (several only when
    /// their protocol ranges are decidable against each other).
    /// The source state is stored once, as the hash key: keeping
    /// a full [`Rule`] here duplicated it (key plus `rule.source`)
    /// and forced a source clone -- identifier, props vec and
    /// every prop string -- for the entry lookup on every exact
    /// row, ~35k clones on a Geyser build.
    exact_rule_index: FastMap<BlockState, Vec<ExactRule>>,
    exact_states: FastSet<BlockState>,
    exact_any_state: FastSet<Identifier>,
    rule_count: usize,
}

/// An exact-state rule minus its source, which is the
/// `exact_rule_index` key (see the field docs). The match mode
/// is exact by construction, so it is not stored either.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ExactRule {
    target: BlockState,
    kind: MappingKind,
    applies_to: ProtocolRange,
    provenance: Provenance,
}

/// The rule [`BlockMappingTable::best_rule`] picked, from
/// whichever index held it.
enum BestRule<'a> {
    Exact(&'a ExactRule),
    Broader(&'a Rule),
}

impl BestRule<'_> {
    fn target(&self) -> &BlockState {
        match self {
            Self::Exact(rule) => &rule.target,
            Self::Broader(rule) => &rule.target,
        }
    }

    fn kind(&self) -> MappingKind {
        match self {
            Self::Exact(rule) => rule.kind,
            Self::Broader(rule) => rule.kind,
        }
    }

    fn provenance(&self) -> Provenance {
        match self {
            Self::Exact(rule) => rule.provenance,
            Self::Broader(rule) => rule.provenance,
        }
    }
}

/// Build-time ambiguity index for any-state rules. Exact-state
/// ties are checked against the table's own exact hash index
/// (the rules already stored for that state), so a 35723-row
/// Geyser build pays no second index and no per-row key clone;
/// property subsets (rare, hand-written) keep the broader
/// sibling scan. Without an index, building a 35k-rule Geyser
/// table was quadratic in each block's state count.
#[derive(Default)]
struct AmbiguityIndex {
    any: FastMap<Identifier, Vec<ProtocolRange>>,
}

impl AmbiguityIndex {
    /// Would an exact-state rule for `applies_to` tie ambiguously
    /// with a rule already stored for the same source state?
    /// Same specificity and prop count are implied by the shared
    /// hash key, so only the range can tie: equal width and
    /// unbounded-min over overlapping ranges.
    fn ties_exact(applies_to: ProtocolRange, exact_siblings: &[ExactRule]) -> bool {
        exact_siblings.iter().any(|existing| {
            existing.applies_to.width() == applies_to.width()
                && existing.applies_to.unbounded_min() == applies_to.unbounded_min()
                && existing.applies_to.overlaps(applies_to)
        })
    }

    /// Would a broader (subset/any-state) `rule` tie ambiguously
    /// with an already-inserted rule? Same predicate the sibling
    /// scan applied: same specificity and prop count, equal range
    /// width and unbounded-min, overlapping ranges, overlapping
    /// patterns (same block, by the by-id key).
    fn ties_broader(&self, rule: &Rule, broader_siblings: &[Rule]) -> bool {
        match rule.match_mode {
            // Exact rules are checked through `ties_exact`
            // against their hash entry, never here.
            MatchMode::ExactState => false,
            MatchMode::AnyState => self.any.get(&rule.source.id).is_some_and(|ranges| {
                ranges.iter().any(|range| {
                    range.width() == rule.applies_to.width()
                        && range.unbounded_min() == rule.applies_to.unbounded_min()
                        && range.overlaps(rule.applies_to)
                })
            }),
            MatchMode::PropertySubset => broader_siblings.iter().any(|existing| {
                existing.match_mode == MatchMode::PropertySubset
                    && existing.source.props.len() == rule.source.props.len()
                    && existing.applies_to.width() == rule.applies_to.width()
                    && existing.applies_to.unbounded_min()
                        == rule.applies_to.unbounded_min()
                    && existing.applies_to.overlaps(rule.applies_to)
                    && existing.pattern_overlaps(rule)
            }),
        }
    }

    fn record(&mut self, rule: &Rule) {
        match rule.match_mode {
            MatchMode::ExactState | MatchMode::PropertySubset => {}
            MatchMode::AnyState => self
                .any
                .entry(rule.source.id.clone())
                .or_default()
                .push(rule.applies_to),
        }
    }
}

impl BlockMappingTable {
    /// The empty table (seed state): every old-client state falls
    /// through to the caller's [`FallbackPolicy`].
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Build from the (currently empty) seed tables.
    pub fn from_seed() -> Result<Self, MappingError> {
        Self::build(SEED_RULES, SEED_EXACT_STATES, SEED_EXACT_ANY_STATE_BLOCKS)
    }

    /// Validate raw data rows into a table. Refuses, rather than
    /// silently repairing: invalid ids/prop names, duplicate props,
    /// missing or synthetic provenance, empty protocol ranges, empty
    /// property subsets, kind/target (or kind/match-mode) mismatches,
    /// duplicate exact rows, and ambiguous same-specificity overlaps.
    pub fn build(
        rules: &[RawRule],
        exact_states: &[RawBlockState],
        exact_any_state_blocks: &[&str],
    ) -> Result<Self, MappingError> {
        Self::build_inner(rules, exact_states, exact_any_state_blocks, false)
    }

    /// Test-only builder: the one path allowed to accept
    /// [`Origin::SyntheticTest`] rows. Never compiled into a shipped
    /// table, so synthetic data cannot reach a client by accident.
    #[cfg(test)]
    fn build_synthetic(
        rules: &[RawRule],
        exact_states: &[RawBlockState],
        exact_any_state_blocks: &[&str],
    ) -> Result<Self, MappingError> {
        Self::build_inner(rules, exact_states, exact_any_state_blocks, true)
    }

    fn build_inner(
        rules: &[RawRule],
        exact_states: &[RawBlockState],
        exact_any_state_blocks: &[&str],
        allow_synthetic: bool,
    ) -> Result<Self, MappingError> {
        let mut table = Self::empty();
        let mut ambiguity = AmbiguityIndex::default();
        for raw in rules {
            // The `example:` namespace is reserved for synthetic
            // test rows (see module docs); no vanilla/custom block
            // a shipped table may name lives there. Refuse it in
            // rule source/target too, exactly as exact rows are
            // refused below: provenance alone cannot stop a copied
            // test row whose origin was relabelled (or mistyped)
            // from substituting an unknown `example:` block to an
            // old client.
            if !allow_synthetic
                && (raw.source.id.starts_with("example:")
                    || raw.target.id.starts_with("example:"))
            {
                return Err(MappingError::SyntheticProvenance);
            }
            table.insert_rule(
                OwnedRule {
                    source: raw.source.to_owned_state()?,
                    match_mode: raw.match_mode,
                    target: raw.target.to_owned_state()?,
                    kind: raw.kind,
                    applies_to: raw.applies_to,
                    provenance: raw.provenance,
                },
                allow_synthetic,
                &mut ambiguity,
            )?;
        }
        // Exact rows carry no Provenance field, so the synthetic
        // `example:` namespace is the only marker a test row has;
        // refuse it in a shipped table exactly as SyntheticTest
        // rule rows are refused above, or synthetic exact data
        // could reach a client through this path unguarded.
        // Sized up front like the Geyser exact-rule index: a
        // registry-sized exact set grown from empty rehashes
        // log2(len) times while building.
        table.exact_states.reserve(exact_states.len());
        table.exact_any_state.reserve(exact_any_state_blocks.len());
        for raw in exact_states {
            if !allow_synthetic && raw.id.starts_with("example:") {
                return Err(MappingError::SyntheticProvenance);
            }
            table.insert_exact_state(raw.to_owned_state()?)?;
        }
        for raw_id in exact_any_state_blocks {
            if !allow_synthetic && raw_id.starts_with("example:") {
                return Err(MappingError::SyntheticProvenance);
            }
            let id = Identifier::parse_namespaced(raw_id)
                .ok_or_else(|| MappingError::InvalidId((*raw_id).into()))?;
            table.insert_exact_any_state(id)?;
        }
        Ok(table)
    }

    /// Validate owned runtime rows into a table: the
    /// [`Self::build`] rules, for data loaded at install/startup
    /// instead of compiled in. Shipped-table guards apply in
    /// full (synthetic provenance and the `example:` namespace
    /// are refused); there is no synthetic owned path.
    pub fn build_owned(
        rules: impl IntoIterator<Item = OwnedRule>,
        exact_states: impl IntoIterator<Item = BlockState>,
        exact_any_state_blocks: impl IntoIterator<Item = Identifier>,
    ) -> Result<Self, MappingError> {
        let mut table = Self::empty();
        let mut ambiguity = AmbiguityIndex::default();
        for rule in rules {
            table.insert_rule(rule, false, &mut ambiguity)?;
        }
        let exact_states = exact_states.into_iter();
        table.exact_states.reserve(exact_states.size_hint().0);
        for state in exact_states {
            if state.id.namespace() == "example" {
                return Err(MappingError::SyntheticProvenance);
            }
            table.insert_exact_state(state)?;
        }
        let exact_any_state_blocks = exact_any_state_blocks.into_iter();
        table
            .exact_any_state
            .reserve(exact_any_state_blocks.size_hint().0);
        for id in exact_any_state_blocks {
            if id.namespace() == "example" {
                return Err(MappingError::SyntheticProvenance);
            }
            table.insert_exact_any_state(id)?;
        }
        Ok(table)
    }

    /// Build the substitute/update table from a fetched GeyserMC
    /// `geyser_block_mapping.json`: a JSON array with one entry
    /// per native (Java) block state id, in registry order, each
    /// `{bedrock_identifier?, state?}` -- absent identifier means
    /// the native block id, absent state means no properties
    /// (Geyser's own shape, as converted by the bundle fetch).
    /// `native_states[i]` is the native state entry `i` maps
    /// from; a length mismatch means the table was sized against
    /// another registry and is refused, never truncated.
    ///
    /// Each entry becomes one exact-state rule for `applies_to`:
    /// [`MappingKind::Exact`] when the target is the native state
    /// itself, [`MappingKind::StateUpdate`] for the same block
    /// re-posed, [`MappingKind::Substitute`] for a different
    /// block. Rows carry [`Origin::ExternalTable`] with the
    /// caller's `provenance_reference` (file + pinned revision);
    /// the Geyser rows themselves stay fetch-at-install data and
    /// are not redistributed from this tree. Strict like the
    /// bundle parser: unknown keys, duplicate keys (entry-level
    /// or inside `state`, which `serde_json::Map` would silently
    /// last-wins, dropping a mapping nobody audited while the
    /// table still looked total), non-object entries,
    /// non-`minecraft:` identifiers (the native state's included:
    /// an absent `bedrock_identifier` inherits it, so an unchecked
    /// foreign native id would be sent to the old client as-is)
    /// and non-bool/int/string state values name their entry.
    /// An empty table is refused too: `[]` against an empty
    /// native list passes the length check, so a truncated fetch
    /// paired with a failed registry load would otherwise build
    /// a table that looks total over nothing. The
    /// range/provenance are refused up front as well, so an
    /// empty table cannot smuggle an invalid range or a missing
    /// provenance past validation merely by having no rows to
    /// check them against.
    pub fn build_from_geyser_json(
        json: &str,
        native_states: &[BlockState],
        applies_to: ProtocolRange,
        provenance_reference: &'static str,
    ) -> Result<(Self, GeyserStats), GeyserError> {
        if provenance_reference.trim().is_empty() {
            return Err(MappingError::MissingProvenance.into());
        }
        if !applies_to.is_valid() {
            return Err(MappingError::InvalidProtocolRange.into());
        }
        let entries: Vec<GeyserJsonValue> = serde_json::from_str(json)
            .map_err(|e| GeyserError::Json(e.to_string().into_boxed_str()))?;
        if entries.len() != native_states.len() {
            return Err(GeyserError::LengthMismatch {
                entries: entries.len(),
                native_states: native_states.len(),
            });
        }
        if entries.is_empty() {
            return Err(GeyserError::Json(
                "empty table (truncated fetch?)".into(),
            ));
        }
        let mut stats = GeyserStats {
            entries: entries.len(),
            ..GeyserStats::default()
        };
        // Conversion produces only (target, kind) per row; the
        // source is still the caller's `native_states[i]`.
        // Storing a full `OwnedRule` per row cloned every native
        // state up front and kept all ~35k clones (identifier,
        // props vec, every prop string) alive beside
        // `native_states` through conversion and then beside
        // the accumulating hash keys through insertion, in a
        // vec element carrying two `BlockState`s plus rule
        // metadata. Keeping (target, kind) and cloning each
        // source once, at its own insert below, shrinks the
        // intermediate buffer to one `BlockState` plus kind
        // per row and drops the second full copy of the
        // native states during conversion, without changing
        // the clone count or the final table.
        // The two phases stay separate on purpose: converting
        // every entry before inserting any keeps a malformed
        // later entry's error ahead of an earlier duplicate
        // native state's ambiguity error, as before.
        let mut targets = Vec::with_capacity(entries.len());
        for (index, (entry, native)) in entries.into_iter().zip(native_states).enumerate() {
            let target = geyser_entry_target(index, entry, native)?;
            let kind = if target == *native {
                stats.exact += 1;
                MappingKind::Exact
            } else if target.id == native.id {
                stats.state_update += 1;
                MappingKind::StateUpdate
            } else {
                stats.substitute += 1;
                MappingKind::Substitute
            };
            targets.push((target, kind));
        }
        // The same insert_rule validation build_owned applies,
        // but sized up front: 35723 exact rows into a default
        // hash map would rehash repeatedly while building.
        let mut table = Self::empty();
        table.exact_rule_index.reserve(targets.len());
        let mut ambiguity = AmbiguityIndex::default();
        for ((target, kind), native) in targets.into_iter().zip(native_states) {
            table.insert_rule(
                OwnedRule {
                    source: native.clone(),
                    match_mode: MatchMode::ExactState,
                    target,
                    kind,
                    applies_to,
                    provenance: Provenance::new(Origin::ExternalTable, provenance_reference),
                },
                false,
                &mut ambiguity,
            )?;
        }
        Ok((table, stats))
    }

    /// The one validation/insertion path every builder shares,
    /// so const, owned and Geyser rows can never drift apart.
    fn insert_rule(
        &mut self,
        owned: OwnedRule,
        allow_synthetic: bool,
        ambiguity: &mut AmbiguityIndex,
    ) -> Result<(), MappingError> {
        if owned.provenance.reference.trim().is_empty() {
            return Err(MappingError::MissingProvenance);
        }
        if !allow_synthetic
            && (owned.provenance.origin == Origin::SyntheticTest
                || owned.source.id.namespace() == "example"
                || owned.target.id.namespace() == "example")
        {
            return Err(MappingError::SyntheticProvenance);
        }
        if !owned.applies_to.is_valid() {
            return Err(MappingError::InvalidProtocolRange);
        }
        if owned.match_mode == MatchMode::AnyState && !owned.source.props.is_empty() {
            return Err(MappingError::AnyStateWithProps);
        }
        if owned.match_mode == MatchMode::PropertySubset && owned.source.props.is_empty() {
            return Err(MappingError::EmptyPropertySubset);
        }
        let rule = Rule {
            source: owned.source,
            match_mode: owned.match_mode,
            target: owned.target,
            kind: owned.kind,
            applies_to: owned.applies_to,
            provenance: owned.provenance,
        };
        if rule.kind == MappingKind::Exact && rule.match_mode != MatchMode::ExactState {
            return Err(MappingError::ExactRuleNotExactState);
        }
        let same_block = rule.source.id == rule.target.id;
        // StateUpdate must change every state it can match.
        // ExactState with identical props is identity (that is
        // Exact, not an update); but PropertySubset/AnyState
        // whose target props equal the pattern still strips
        // unmatched source props, so it is a real lossy update.
        let kind_ok = match rule.kind {
            MappingKind::Exact => rule.source == rule.target,
            MappingKind::StateUpdate => {
                same_block
                    && !(rule.match_mode == MatchMode::ExactState
                        && rule.source.props == rule.target.props)
            }
            MappingKind::Substitute | MappingKind::Hidden => !same_block,
        };
        if !kind_ok {
            return Err(MappingError::KindTargetMismatch);
        }
        // Only the sibling set this match mode can tie with is
        // looked up, and exactly once: the entry that will hold
        // the rule is also the tie-check sibling set. The old
        // get()+entry() pair hashed the full source state (id +
        // every prop) twice per exact row -- 35k wasted hashes
        // on a Geyser build -- and walked the by-id tree twice
        // per broader row. A vacant entry cannot tie, so it
        // inserts without a sibling scan; an occupied entry is
        // checked before the push, so a refused rule leaves no
        // empty vec behind.
        match rule.match_mode {
            MatchMode::ExactState => {
                // The source moves into the entry as the key (or
                // is dropped when the entry is already occupied):
                // no clone, and the stored `ExactRule` does not
                // duplicate it.
                let Rule {
                    source,
                    target,
                    kind,
                    applies_to,
                    provenance,
                    ..
                } = rule;
                let exact = ExactRule {
                    target,
                    kind,
                    applies_to,
                    provenance,
                };
                match self.exact_rule_index.entry(source) {
                    HashEntry::Occupied(mut entry) => {
                        if AmbiguityIndex::ties_exact(applies_to, entry.get()) {
                            return Err(MappingError::AmbiguousRules);
                        }
                        entry.get_mut().push(exact);
                    }
                    HashEntry::Vacant(entry) => {
                        entry.insert(vec![exact]);
                    }
                }
            }
            MatchMode::PropertySubset => {
                match self.broader_rules_by_id.entry(rule.source.id.clone()) {
                    BTreeEntry::Occupied(mut entry) => {
                        if ambiguity.ties_broader(&rule, entry.get()) {
                            return Err(MappingError::AmbiguousRules);
                        }
                        entry.get_mut().push(rule);
                    }
                    BTreeEntry::Vacant(entry) => {
                        entry.insert(vec![rule]);
                    }
                }
            }
            MatchMode::AnyState => {
                if ambiguity.ties_broader(&rule, &[]) {
                    return Err(MappingError::AmbiguousRules);
                }
                ambiguity.record(&rule);
                self.broader_rules_by_id
                    .entry(rule.source.id.clone())
                    .or_default()
                    .push(rule);
            }
        }
        self.rule_count += 1;
        Ok(())
    }

    fn insert_exact_state(&mut self, state: BlockState) -> Result<(), MappingError> {
        if !self.exact_states.insert(state) {
            return Err(MappingError::DuplicateExactState);
        }
        Ok(())
    }

    fn insert_exact_any_state(&mut self, id: Identifier) -> Result<(), MappingError> {
        if !self.exact_any_state.insert(id) {
            return Err(MappingError::DuplicateExactAnyStateBlock);
        }
        Ok(())
    }

    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.rule_count
    }

    #[must_use]
    pub fn exact_state_count(&self) -> usize {
        self.exact_states.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rule_count == 0 && self.exact_states.is_empty() && self.exact_any_state.is_empty()
    }

    /// Resolve one native state for one client. See the module docs
    /// for the step order; `None` only under
    /// [`FallbackPolicy::Refuse`] with no rule/exact coverage.
    #[must_use]
    pub fn resolve(
        &self,
        state: &BlockState,
        client: ClientProtocol,
        native: ClientProtocol,
        fallback: &FallbackPolicy,
    ) -> Option<Resolution> {
        if client >= native {
            return Some(identity(state, ResolutionKind::NativeIdentity));
        }
        if let Some(rule) = self.best_rule(state, client) {
            let kind = rule.kind();
            return Some(Resolution {
                // An Exact rule is validated at insert time to be
                // exact-state with source == target, and it only
                // fires on that source state, so no source prop can
                // be dropped: the merge walk in `dropped_props`
                // would compare every prop name to rediscover the
                // empty answer. Exact rows are the Geyser bulk, so
                // that walk ran on most old-client resolutions.
                // Every other kind still reports through the walk.
                dropped_props: if kind == MappingKind::Exact {
                    Vec::new()
                } else {
                    dropped_props(state, rule.target())
                },
                target: rule.target().clone(),
                kind: ResolutionKind::Rule(kind),
                provenance: Some(rule.provenance()),
            });
        }
        if self.exact_states.contains(state) {
            return Some(identity(state, ResolutionKind::ExactState));
        }
        if self.exact_any_state.contains(&state.id) {
            return Some(identity(state, ResolutionKind::ExactBlockAnyState));
        }
        match fallback {
            FallbackPolicy::Refuse => None,
            FallbackPolicy::Substitute(target) => Some(Resolution {
                dropped_props: dropped_props(state, target),
                target: target.clone(),
                kind: ResolutionKind::Fallback,
                provenance: None,
            }),
        }
    }

    /// Resolve a chunk palette: identical source states resolve
    /// once, first-seen order is preserved, and refusals stay
    /// visible as `None` entries instead of being dropped.
    #[must_use]
    pub fn remap_palette(
        &self,
        states: &[BlockState],
        client: ClientProtocol,
        native: ClientProtocol,
        fallback: &FallbackPolicy,
    ) -> Vec<(BlockState, Option<Resolution>)> {
        // Sized once up front: a palette is mostly unique states,
        // so growing from empty rehashed the set (and recopied
        // cloned states) log2(len) times per chunk palette.
        let mut seen: Vec<(BlockState, Option<Resolution>)> =
            Vec::with_capacity(states.len());
        let mut seen_states: FastSet<&BlockState> =
            HashSet::with_capacity_and_hasher(states.len(), BuildHasherDefault::default());
        for state in states {
            if !seen_states.insert(state) {
                continue;
            }
            let resolved = self.resolve(state, client, native, fallback);
            seen.push((state.clone(), resolved));
        }
        seen
    }

    fn best_rule(&self, state: &BlockState, client: ClientProtocol) -> Option<BestRule<'_>> {
        // Exact-state rules come only from the hash index; the
        // by-id vec holds subset/any rules (hand-written, few)
        // and no exact rules, so this scan never walks the ~35k
        // exact states of a Geyser table.
        //
        // An applicable exact rule outranks every broader rule
        // (specificity 2 against 1/0), so it returns without the
        // by-id tree lookup and subset prop tests the old chained
        // scan paid on every exact hit. Exact rules stored under
        // one key share the source state, hence the same prop
        // count, so only the range decides between them -- the
        // same ordering the chained scan applied. Exact rules
        // whose range does not cover this client fall through to
        // the broader rules instead of shadowing them.
        if let Some(exact) = self.exact_rule_index.get(state) {
            if let Some(rule) = exact
                .iter()
                .filter(|rule| rule.applies_to.contains(client))
                .max_by_key(|rule| {
                    (
                        std::cmp::Reverse(rule.applies_to.width()),
                        rule.applies_to.unbounded_min(),
                    )
                })
            {
                return Some(BestRule::Exact(rule));
            }
        }
        self.broader_rules_by_id
            .get(&state.id)
            .into_iter()
            .flatten()
            .filter(|rule| {
                rule.applies_to.contains(client)
                    && match rule.match_mode {
                        // The by-id key IS the rule's block id, so
                        // any-state rules reached here already
                        // match; re-checking compared the id again
                        // on every resolve. Only a property subset
                        // still has anything to test. ExactState
                        // rules never live in this vec.
                        MatchMode::ExactState | MatchMode::AnyState => true,
                        MatchMode::PropertySubset => rule
                            .source
                            .props
                            .iter()
                            .all(|(name, value)| state.prop(name) == Some(value)),
                    }
            })
            .max_by_key(|rule| {
                (
                    rule.match_mode.specificity(),
                    // More constrained property subset wins; without
                    // this, {a=1} vs {a=1,b=2} tied and max_by_key
                    // silently picked the later-inserted rule.
                    rule.source.props.len(),
                    std::cmp::Reverse(rule.applies_to.width()),
                    rule.applies_to.unbounded_min(),
                )
            })
            .map(BestRule::Broader)
    }
}

/// One JSON value with objects kept as raw key/value pairs, in
/// file order. `serde_json::Map` collapses a repeated key
/// last-wins, which would silently drop one of two
/// `bedrock_identifier`/`state` rows (or one of two values for
/// a state property) while the entry count still matched the
/// native registry -- a total-looking table nobody audited.
/// Collecting pairs keeps duplicates visible for
/// [`geyser_entry_target`] to refuse by name, and keeping
/// non-objects as values lets a malformed entry be refused
/// naming its index instead of failing the whole parse.
enum GeyserJsonValue {
    Object(Vec<(String, GeyserJsonValue)>),
    Other(serde_json::Value),
}

impl<'de> serde::Deserialize<'de> for GeyserJsonValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ValueVisitor;

        impl<'de> serde::de::Visitor<'de> for ValueVisitor {
            type Value = GeyserJsonValue;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON value")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut pairs = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(GeyserJsonValue::Object(pairs))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                let mut values = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(value) = seq.next_element()? {
                    values.push(value);
                }
                Ok(GeyserJsonValue::Other(serde_json::Value::Array(values)))
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(value.into()))
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(GeyserJsonValue::Other(serde_json::Value::Null))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

/// One Geyser entry as its Bedrock target state: bare
/// identifiers gain the `minecraft:` prefix (Geyser ships bare
/// names), an absent identifier keeps the native block id, an
/// absent state means no properties. The native id must itself
/// be `minecraft:` (it is a Java registry state, and the absent
/// case inherits it verbatim). Anything outside the pinned
/// shape names its entry instead of being dropped.
fn geyser_entry_target(
    index: usize,
    entry: GeyserJsonValue,
    native: &BlockState,
) -> Result<BlockState, GeyserError> {
    let refuse = |reason: String| GeyserError::Entry {
        index,
        reason: reason.into_boxed_str(),
    };
    if native.id.namespace() != "minecraft" {
        return Err(refuse(format!(
            "native state {} is not a minecraft: name",
            native.id
        )));
    }
    let GeyserJsonValue::Object(entry) = entry else {
        return Err(refuse("entry is not an object".into()));
    };
    let mut target_id = None;
    let mut props: Vec<(Box<str>, PropValue)> = Vec::new();
    // Duplicate-key tracking without an allocation per entry:
    // only two keys are valid and an unknown key is refused on
    // sight below, so two flags cover every reachable duplicate
    // exactly as the old seen-keys vec did -- one vec allocation
    // saved per Geyser row (~35k per table build).
    let mut seen_bedrock_identifier = false;
    let mut seen_state = false;
    // Consume the entry instead of borrowing it: it is dropped
    // right after this conversion either way, so the parsed prop
    // names and string values below move into the target state
    // as boxed strs instead of being cloned out of the borrowed
    // entry -- two allocations and copies saved per string prop
    // on every Geyser row (~35k rows per table build).
    for (key, value) in entry {
        match key.as_str() {
            "bedrock_identifier" => {
                if seen_bedrock_identifier {
                    return Err(refuse(format!("duplicate key {key} in entry")));
                }
                seen_bedrock_identifier = true;
                let GeyserJsonValue::Other(value) = value else {
                    return Err(refuse(
                        "bedrock_identifier is not a bare or minecraft: name".into(),
                    ));
                };
                let id = value.as_str().filter(|id| {
                    !id.is_empty()
                        && match id.strip_prefix("minecraft:") {
                            Some(rest) => !rest.is_empty() && !rest.contains(':'),
                            None => !id.contains(':'),
                        }
                });
                let Some(id) = id else {
                    return Err(refuse(format!(
                        "bedrock_identifier {value} is not a bare or minecraft: name"
                    )));
                };
                let namespaced = if id.contains(':') {
                    id.to_owned()
                } else {
                    format!("minecraft:{id}")
                };
                target_id = Some(
                    Identifier::parse_namespaced(&namespaced)
                        .ok_or_else(|| refuse(format!("invalid bedrock_identifier {id}")))?,
                );
            }
            "state" => {
                if seen_state {
                    return Err(refuse(format!("duplicate key {key} in entry")));
                }
                seen_state = true;
                let GeyserJsonValue::Object(state) = value else {
                    return Err(refuse("state is not an object".into()));
                };
                // One `state` object per entry (a second is the
                // duplicate refused above) and props is still
                // empty here, so this is the exact final size:
                // no growth reallocations while pushing.
                props.reserve(state.len());
                for (name, value) in state {
                    if props.iter().any(|(seen, _)| seen.as_ref() == name.as_str()) {
                        return Err(refuse(format!("duplicate key {name} in state")));
                    }
                    let GeyserJsonValue::Other(value) = value else {
                        return Err(refuse(format!(
                            "state {name} is not int/string/bool"
                        )));
                    };
                    let value = match value {
                        serde_json::Value::Bool(b) => PropValue::Bool(b),
                        serde_json::Value::Number(n) => n
                            .as_i64()
                            .map(PropValue::Int)
                            .ok_or_else(|| {
                                refuse(format!("state {name}={n} is not an integer"))
                            })?,
                        serde_json::Value::String(v) => {
                            PropValue::Str(v.into_boxed_str())
                        }
                        other => {
                            return Err(refuse(format!(
                                "state {name}={other} is not int/string/bool"
                            )));
                        }
                    };
                    props.push((name.into_boxed_str(), value));
                }
            }
            other => return Err(refuse(format!("unknown key {other}"))),
        }
    }
    BlockState::new(target_id.unwrap_or_else(|| native.id.clone()), props)
        .map_err(|e| refuse(e.to_string()))
}

fn identity(state: &BlockState, kind: ResolutionKind) -> Resolution {
    Resolution {
        target: state.clone(),
        kind,
        dropped_props: Vec::new(),
        provenance: None,
    }
}

fn dropped_props(source: &BlockState, target: &BlockState) -> Vec<Box<str>> {
    // Both prop lists are sorted by name (BlockState::new), so a
    // merge walk decides kept/dropped in O(source + target)
    // name comparisons; a binary search per source prop paid
    // O(source * log target) string comparisons for the same
    // answer on every rule/fallback resolution.
    let mut dropped = Vec::new();
    let mut target_props = target.props.iter().peekable();
    for (name, value) in &source.props {
        while target_props
            .peek()
            .is_some_and(|(target_name, _)| target_name < name)
        {
            target_props.next();
        }
        let kept = target_props
            .peek()
            .is_some_and(|(target_name, target_value)| {
                target_name == name && target_value == value
            });
        if !kept {
            dropped.push(name.clone());
        }
    }
    dropped
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic protocols/ids only: no real registry data, no real
    // protocol numbers (those are owned by src/config.rs).
    const OLD: ClientProtocol = ClientProtocol::new(100);
    const OLDER: ClientProtocol = ClientProtocol::new(50);
    const NATIVE: ClientProtocol = ClientProtocol::new(200);
    const SYNTH: Provenance = Provenance::new(Origin::SyntheticTest, "block_mapping tests");

    fn state(id: &str, props: &[(&str, RawPropValue)]) -> BlockState {
        RawBlockState::with_props(
            // Leak is test-only and bounded; keeps the helper terse.
            Box::leak(id.to_owned().into_boxed_str()),
            Box::leak(
                props
                    .iter()
                    .map(|(name, value)| {
                        (
                            &*Box::leak((*name).to_owned().into_boxed_str()),
                            *value,
                        )
                    })
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            ),
        )
        .to_owned_state()
        .unwrap()
    }

    fn rule(
        source: RawBlockState,
        match_mode: MatchMode,
        target: RawBlockState,
        kind: MappingKind,
    ) -> RawRule {
        RawRule {
            source,
            match_mode,
            target,
            kind,
            applies_to: ProtocolRange::below(NATIVE),
            provenance: SYNTH,
        }
    }

    #[test]
    fn seed_is_empty_and_refuses_by_default() {
        let table = BlockMappingTable::from_seed().unwrap();
        assert!(table.is_empty());
        assert_eq!(table.rule_count(), 0);
        let native_state = state("example:new_block", &[]);
        // Old client, empty table, default policy: loud refusal.
        assert_eq!(
            table.resolve(&native_state, OLD, NATIVE, &FallbackPolicy::default()),
            None
        );
        // Native client never needs the table.
        let resolved = table
            .resolve(&native_state, NATIVE, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::NativeIdentity);
        assert_eq!(resolved.target, native_state);
        assert!(!resolved.kind.is_lossy());
    }

    #[test]
    fn substitute_and_state_update_rules_fire_with_dropped_props() {
        let table = BlockMappingTable::build_synthetic(
            &[
                rule(
                    RawBlockState::bare("example:new_block"),
                    MatchMode::AnyState,
                    RawBlockState::bare("example:old_block"),
                    MappingKind::Substitute,
                ),
                rule(
                    RawBlockState::with_props(
                        "example:shared",
                        &[("level", RawPropValue::Int(9))],
                    ),
                    MatchMode::PropertySubset,
                    RawBlockState::with_props(
                        "example:shared",
                        &[("level", RawPropValue::Int(3))],
                    ),
                    MappingKind::StateUpdate,
                ),
            ],
            &[],
            &[],
        )
        .unwrap();

        let resolved = table
            .resolve(
                &state(
                    "example:new_block",
                    &[("glow", RawPropValue::Bool(true))],
                ),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::Substitute));
        assert_eq!(resolved.target, state("example:old_block", &[]));
        assert_eq!(resolved.dropped_props, vec![Box::<str>::from("glow")]);
        assert_eq!(resolved.provenance, Some(SYNTH));
        assert!(resolved.kind.is_lossy());

        let clamped = table
            .resolve(
                &state(
                    "example:shared",
                    &[
                        ("level", RawPropValue::Int(9)),
                        ("extra", RawPropValue::Str("x")),
                    ],
                ),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(
            clamped.kind,
            ResolutionKind::Rule(MappingKind::StateUpdate)
        );
        assert_eq!(
            clamped.target.prop("level"),
            Some(&PropValue::Int(3))
        );
        // level changed and extra vanished: both reported, sorted.
        assert_eq!(
            clamped.dropped_props,
            vec![Box::<str>::from("extra"), Box::<str>::from("level")]
        );
    }

    #[test]
    fn specificity_and_protocol_range_pick_the_rule() {
        let mut narrow = rule(
            RawBlockState::bare("example:block"),
            MatchMode::AnyState,
            RawBlockState::bare("example:older_sub"),
            MappingKind::Substitute,
        );
        narrow.applies_to = ProtocolRange::below(ClientProtocol::new(80));
        let table = BlockMappingTable::build_synthetic(
            &[
                rule(
                    RawBlockState::bare("example:block"),
                    MatchMode::AnyState,
                    RawBlockState::bare("example:any_sub"),
                    MappingKind::Substitute,
                ),
                rule(
                    RawBlockState::with_props(
                        "example:block",
                        &[("facing", RawPropValue::Str("north"))],
                    ),
                    MatchMode::ExactState,
                    RawBlockState::bare("example:exact_sub"),
                    MappingKind::Substitute,
                ),
                narrow,
            ],
            &[],
            &[],
        )
        .unwrap();
        let north = state(
            "example:block",
            &[("facing", RawPropValue::Str("north"))],
        );
        // Exact-state beats any-state for both old generations.
        for client in [OLD, OLDER] {
            let resolved = table
                .resolve(&north, client, NATIVE, &FallbackPolicy::Refuse)
                .unwrap();
            assert_eq!(resolved.target.id().path(), "exact_sub");
        }
        let south = state(
            "example:block",
            &[("facing", RawPropValue::Str("south"))],
        );
        // Same specificity: the narrower (older-only) range wins for
        // the older client, the wide rule serves the newer old one.
        let resolved = table
            .resolve(&south, OLDER, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "older_sub");
        let resolved = table
            .resolve(&south, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "any_sub");
    }

    #[test]
    fn exact_registry_data_and_fallback_policy() {
        let table = BlockMappingTable::build_synthetic(
            &[],
            &[RawBlockState::with_props(
                "example:known",
                &[("on", RawPropValue::Bool(true))],
            )],
            &["example:any_known"],
        )
        .unwrap();
        let known = state("example:known", &[("on", RawPropValue::Bool(true))]);
        let resolved = table
            .resolve(&known, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::ExactState);
        // Same block, unregistered state: not exact, refuses.
        let unknown_state = state("example:known", &[("on", RawPropValue::Bool(false))]);
        assert_eq!(
            table.resolve(&unknown_state, OLD, NATIVE, &FallbackPolicy::Refuse),
            None
        );
        // Any-state block passes props through.
        let any = state("example:any_known", &[("on", RawPropValue::Bool(false))]);
        let resolved = table
            .resolve(&any, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::ExactBlockAnyState);
        assert_eq!(resolved.target, any);
        // Explicit fallback substitutes the caller's state, loudly.
        let air_like = state("example:placeholder", &[]);
        let resolved = table
            .resolve(
                &unknown_state,
                OLD,
                NATIVE,
                &FallbackPolicy::Substitute(air_like.clone()),
            )
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Fallback);
        assert_eq!(resolved.target, air_like);
        assert!(resolved.kind.is_lossy());
    }

    #[test]
    fn build_refuses_bad_data_instead_of_repairing_it() {
        let base = rule(
            RawBlockState::bare("example:a"),
            MatchMode::AnyState,
            RawBlockState::bare("example:b"),
            MappingKind::Substitute,
        );
        // Missing provenance.
        let mut bad = base;
        bad.provenance = Provenance::new(Origin::ManualDecision, "  ");
        assert_eq!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::MissingProvenance
        );
        // Substitute to the same block / Exact to a different state.
        let mut bad = base;
        bad.target = RawBlockState::bare("example:a");
        assert_eq!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::KindTargetMismatch
        );
        // Empty protocol range.
        let mut bad = base;
        bad.applies_to = ProtocolRange::new(OLD, Some(OLD));
        assert_eq!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::InvalidProtocolRange
        );
        // Any-state with props, invalid id, duplicate prop.
        let mut bad = base;
        bad.source = RawBlockState::with_props(
            "example:a",
            &[("on", RawPropValue::Bool(true))],
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::AnyStateWithProps
        );
        let mut bad = base;
        bad.source = RawBlockState::bare("not namespaced");
        assert!(matches!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::InvalidId(_)
        ));
        let mut bad = base;
        bad.target = RawBlockState::with_props(
            "example:b",
            &[
                ("on", RawPropValue::Bool(true)),
                ("on", RawPropValue::Bool(false)),
            ],
        );
        assert!(matches!(
            BlockMappingTable::build_synthetic(&[bad], &[], &[]).unwrap_err(),
            MappingError::DuplicateProp(_)
        ));
        // Ambiguous: two any-state rules, overlapping ranges.
        assert_eq!(
            BlockMappingTable::build_synthetic(&[base, base], &[], &[]).unwrap_err(),
            MappingError::AmbiguousRules
        );
        // Non-overlapping generations of the same rule are fine.
        let mut older_only = base;
        older_only.applies_to = ProtocolRange::below(ClientProtocol::new(80));
        let mut newer_only = base;
        newer_only.applies_to =
            ProtocolRange::new(ClientProtocol::new(80), Some(NATIVE));
        assert!(BlockMappingTable::build_synthetic(&[older_only, newer_only], &[], &[]).is_ok());
    }

    #[test]
    fn palette_remap_dedups_and_keeps_refusals_visible() {
        let table = BlockMappingTable::build_synthetic(
            &[rule(
                RawBlockState::bare("example:new_block"),
                MatchMode::AnyState,
                RawBlockState::bare("example:old_block"),
                MappingKind::Substitute,
            )],
            &[],
            &[],
        )
        .unwrap();
        let palette = vec![
            state("example:new_block", &[]),
            state("example:unmapped", &[]),
            state("example:new_block", &[]),
        ];
        let remapped = table.remap_palette(&palette, OLD, NATIVE, &FallbackPolicy::Refuse);
        assert_eq!(remapped.len(), 2);
        assert_eq!(
            remapped[0].1.as_ref().unwrap().target.id().path(),
            "old_block"
        );
        assert_eq!(remapped[1].1, None);
    }

    #[test]
    fn prop_names_and_ordering_are_canonical() {
        // Namespaced Bedrock state names are accepted; junk is not.
        assert!(valid_prop_name("minecraft:cardinal_direction"));
        assert!(valid_prop_name("a"));
        assert!(valid_prop_name("a1_b"));
        assert!(valid_prop_name("ns:a1"));
        assert!(!valid_prop_name(""));
        assert!(!valid_prop_name("Upper"));
        assert!(!valid_prop_name(":on"));
        // Single-pass rewrite keeps the old acceptance exactly:
        // trailing/second ':' and junk bytes stay refused.
        assert!(!valid_prop_name("on:"));
        assert!(!valid_prop_name(":"));
        assert!(!valid_prop_name("a:b:c"));
        assert!(!valid_prop_name("a-b"));
        assert!(!valid_prop_name("a b"));
        // Construction sorts props, so input order cannot split a state.
        let a = state(
            "example:x",
            &[
                ("b", RawPropValue::Int(1)),
                ("a", RawPropValue::Int(2)),
            ],
        );
        let b = state(
            "example:x",
            &[
                ("a", RawPropValue::Int(2)),
                ("b", RawPropValue::Int(1)),
            ],
        );
        assert_eq!(a, b);
        assert_eq!(a.prop("a"), Some(&PropValue::Int(2)));
    }

    #[test]
    fn shipped_build_refuses_synthetic_provenance() {
        let synthetic = rule(
            RawBlockState::bare("example:a"),
            MatchMode::AnyState,
            RawBlockState::bare("example:b"),
            MappingKind::Substitute,
        );
        assert_eq!(
            BlockMappingTable::build(&[synthetic], &[], &[]).unwrap_err(),
            MappingError::SyntheticProvenance
        );
        // Relabelling the provenance does not launder a synthetic
        // row: the reserved `example:` namespace is refused in a
        // shipped table wherever it appears, source or target.
        // Before this guard, only exact rows had the namespace
        // check, so this rule built and would substitute an
        // unknown `example:` block to an old client.
        let mut mislabelled = synthetic;
        mislabelled.provenance =
            Provenance::new(Origin::ManualDecision, "copied test row");
        assert_eq!(
            BlockMappingTable::build(&[mislabelled], &[], &[]).unwrap_err(),
            MappingError::SyntheticProvenance
        );
        let mut synthetic_target = mislabelled;
        synthetic_target.source = RawBlockState::bare("minecraft:a");
        assert_eq!(
            BlockMappingTable::build(&[synthetic_target], &[], &[]).unwrap_err(),
            MappingError::SyntheticProvenance
        );
        // The test-only path accepts the same row; every other test
        // in this module relies on exactly that split.
        assert_eq!(
            BlockMappingTable::build_synthetic(&[synthetic], &[], &[])
                .unwrap()
                .rule_count(),
            1
        );
    }

    #[test]
    fn exact_kind_requires_exact_state_match_mode() {
        // AnyState/PropertySubset + Exact would collapse differing
        // states onto the target while reporting a non-lossy Exact.
        let any = rule(
            RawBlockState::bare("example:a"),
            MatchMode::AnyState,
            RawBlockState::bare("example:a"),
            MappingKind::Exact,
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[any], &[], &[]).unwrap_err(),
            MappingError::ExactRuleNotExactState
        );
        let subset = rule(
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MatchMode::PropertySubset,
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MappingKind::Exact,
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[subset], &[], &[]).unwrap_err(),
            MappingError::ExactRuleNotExactState
        );
        // Exact + ExactState is valid and resolves losslessly, but
        // only for that one state.
        let exact = rule(
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MatchMode::ExactState,
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MappingKind::Exact,
        );
        let table = BlockMappingTable::build_synthetic(&[exact], &[], &[]).unwrap();
        let on = state("example:a", &[("on", RawPropValue::Bool(true))]);
        let resolved = table
            .resolve(&on, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::Exact));
        assert_eq!(resolved.target, on);
        assert!(resolved.dropped_props.is_empty());
        assert!(!resolved.kind.is_lossy());
        let off = state("example:a", &[("on", RawPropValue::Bool(false))]);
        assert_eq!(
            table.resolve(&off, OLD, NATIVE, &FallbackPolicy::Refuse),
            None
        );
    }

    #[test]
    fn build_refuses_empty_subset_and_duplicate_exact_rows() {
        // Empty subset matches any state but outranks AnyState.
        let empty_subset = rule(
            RawBlockState::bare("example:a"),
            MatchMode::PropertySubset,
            RawBlockState::bare("example:b"),
            MappingKind::Substitute,
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[empty_subset], &[], &[]).unwrap_err(),
            MappingError::EmptyPropertySubset
        );
        // Same exact state twice, props in opposite order: canonical
        // sorting makes them one row, so the duplicate is refused.
        assert_eq!(
            BlockMappingTable::build_synthetic(
                &[],
                &[
                    RawBlockState::with_props(
                        "example:known",
                        &[("a", RawPropValue::Int(1)), ("b", RawPropValue::Int(2))],
                    ),
                    RawBlockState::with_props(
                        "example:known",
                        &[("b", RawPropValue::Int(2)), ("a", RawPropValue::Int(1))],
                    ),
                ],
                &[],
            )
            .unwrap_err(),
            MappingError::DuplicateExactState
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(
                &[],
                &[],
                &["example:known", "example:known"],
            )
            .unwrap_err(),
            MappingError::DuplicateExactAnyStateBlock
        );
    }

    #[test]
    fn equal_width_overlap_is_ambiguous_narrower_range_is_not() {
        let any = |target: &'static str, range: ProtocolRange| {
            let mut r = rule(
                RawBlockState::bare("example:a"),
                MatchMode::AnyState,
                RawBlockState::bare(target),
                MappingKind::Substitute,
            );
            r.applies_to = range;
            r
        };
        // Same specificity, same width (100), overlapping ranges:
        // a client at 75 matches both and nothing decides the tie.
        assert_eq!(
            BlockMappingTable::build_synthetic(
                &[
                    any("example:b", ProtocolRange::below(ClientProtocol::new(100))),
                    any(
                        "example:c",
                        ProtocolRange::new(
                            ClientProtocol::new(50),
                            Some(ClientProtocol::new(150)),
                        ),
                    ),
                ],
                &[],
                &[],
            )
            .unwrap_err(),
            MappingError::AmbiguousRules
        );
        // Same width but disjoint generations: fine.
        assert!(BlockMappingTable::build_synthetic(
            &[
                any("example:b", ProtocolRange::below(ClientProtocol::new(80))),
                any(
                    "example:c",
                    ProtocolRange::new(ClientProtocol::new(80), Some(ClientProtocol::new(160))),
                ),
            ],
            &[],
            &[],
        )
        .is_ok());
        // Overlapping but different widths: the narrower range wins
        // deterministically, so this must build (regression: the
        // ambiguity check once refused every same-specificity
        // overlap, including this decidable case).
        let table = BlockMappingTable::build_synthetic(
            &[
                any("example:wide", ProtocolRange::below(NATIVE)),
                any("example:narrow", ProtocolRange::below(ClientProtocol::new(80))),
            ],
            &[],
            &[],
        )
        .unwrap();
        let a = state("example:a", &[]);
        assert_eq!(
            table
                .resolve(&a, OLDER, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "narrow"
        );
        assert_eq!(
            table
                .resolve(&a, OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "wide"
        );
    }

    #[test]
    fn state_update_may_strip_props_but_exact_identity_is_not_an_update() {
        // AnyState -> bare same block strips every property.
        let strip = rule(
            RawBlockState::bare("example:a"),
            MatchMode::AnyState,
            RawBlockState::bare("example:a"),
            MappingKind::StateUpdate,
        );
        let table = BlockMappingTable::build_synthetic(&[strip], &[], &[]).unwrap();
        let resolved = table
            .resolve(
                &state("example:a", &[("on", RawPropValue::Bool(true))]),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::StateUpdate));
        assert_eq!(resolved.target, state("example:a", &[]));
        assert_eq!(resolved.dropped_props, vec![Box::<str>::from("on")]);
        assert!(resolved.kind.is_lossy());

        // PropertySubset whose target equals the pattern still drops
        // unmatched source properties.
        let keep_level = rule(
            RawBlockState::with_props("example:a", &[("level", RawPropValue::Int(9))]),
            MatchMode::PropertySubset,
            RawBlockState::with_props("example:a", &[("level", RawPropValue::Int(9))]),
            MappingKind::StateUpdate,
        );
        let table = BlockMappingTable::build_synthetic(&[keep_level], &[], &[]).unwrap();
        let resolved = table
            .resolve(
                &state(
                    "example:a",
                    &[
                        ("level", RawPropValue::Int(9)),
                        ("extra", RawPropValue::Str("x")),
                    ],
                ),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(resolved.dropped_props, vec![Box::<str>::from("extra")]);

        // ExactState with identical source/target is identity, not
        // an update: refused as a kind/target mismatch.
        let identity = rule(
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MatchMode::ExactState,
            RawBlockState::with_props("example:a", &[("on", RawPropValue::Bool(true))]),
            MappingKind::StateUpdate,
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[identity], &[], &[]).unwrap_err(),
            MappingError::KindTargetMismatch
        );
    }

    #[test]
    fn block_state_hash_and_order_agree_with_equality() {
        use std::collections::HashSet;
        let a = state(
            "example:x",
            &[("b", RawPropValue::Int(1)), ("a", RawPropValue::Int(2))],
        );
        let b = state(
            "example:x",
            &[("a", RawPropValue::Int(2)), ("b", RawPropValue::Int(1))],
        );
        assert_eq!(a, b);
        let mut set = HashSet::new();
        set.insert(a.clone());
        assert!(set.contains(&b));
        set.insert(b);
        assert_eq!(set.len(), 1);
        // Bare sorts before the same block carrying properties.
        let bare = state("example:x", &[]);
        assert!(bare < a);
        let ordered: std::collections::BTreeSet<BlockState> =
            [a, bare.clone()].into_iter().collect();
        assert_eq!(ordered.iter().next(), Some(&bare));
    }

    #[test]
    fn palette_remap_preserves_first_seen_order_across_duplicates() {
        let table = BlockMappingTable::from_seed().unwrap();
        let palette = vec![
            state("example:x", &[]),
            state("example:y", &[]),
            state("example:x", &[]),
            state("example:z", &[]),
            state("example:y", &[]),
        ];
        let remapped = table.remap_palette(&palette, OLD, NATIVE, &FallbackPolicy::Refuse);
        let ids: Vec<&str> = remapped.iter().map(|(s, _)| s.id().path()).collect();
        assert_eq!(ids, vec!["x", "y", "z"]);
        assert!(remapped.iter().all(|(_, r)| r.is_none()));
    }

    #[test]
    fn unbounded_subset_range_wins_instead_of_ambiguous() {
        let any = |target: &'static str, min: u32| {
            let mut r = rule(
                RawBlockState::bare("example:a"),
                MatchMode::AnyState,
                RawBlockState::bare(target),
                MappingKind::Substitute,
            );
            r.applies_to = ProtocolRange::new(ClientProtocol::new(min), None);
            r
        };
        // Both ranges are unbounded, so both widths are u64::MAX;
        // [50, ..) is still a strict subset of [0, ..) and must win
        // for clients it covers instead of refusing the table.
        let table = BlockMappingTable::build_synthetic(
            &[any("example:wide", 0), any("example:narrow", 50)],
            &[],
            &[],
        )
        .unwrap();
        let a = state("example:a", &[]);
        assert_eq!(
            table
                .resolve(&a, ClientProtocol::new(49), NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "wide"
        );
        for client in [OLDER, OLD] {
            assert_eq!(
                table
                    .resolve(&a, client, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .target
                    .id()
                    .path(),
                "narrow"
            );
        }
        // Identical unbounded ranges remain genuinely ambiguous.
        assert_eq!(
            BlockMappingTable::build_synthetic(
                &[any("example:b", 50), any("example:c", 50)],
                &[],
                &[],
            )
            .unwrap_err(),
            MappingError::AmbiguousRules
        );
    }

    #[test]
    fn larger_property_subset_wins_regardless_of_insertion_order() {
        let subset = |props: &'static [(&'static str, RawPropValue)], target: &'static str| {
            rule(
                RawBlockState::with_props("example:a", props),
                MatchMode::PropertySubset,
                RawBlockState::bare(target),
                MappingKind::Substitute,
            )
        };
        let one = subset(&[("a", RawPropValue::Int(1))], "example:one");
        let two = subset(
            &[("a", RawPropValue::Int(1)), ("b", RawPropValue::Int(2))],
            "example:two",
        );
        let both = state(
            "example:a",
            &[("a", RawPropValue::Int(1)), ("b", RawPropValue::Int(2))],
        );
        // {a=1,b=2} is strictly more constrained than {a=1}; it must
        // win in either insertion order, not whichever came last.
        for rules in [[one, two], [two, one]] {
            let table = BlockMappingTable::build_synthetic(&rules, &[], &[]).unwrap();
            assert_eq!(
                table
                    .resolve(&both, OLD, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .target
                    .id()
                    .path(),
                "two"
            );
        }
        // Equal-size subsets on disjoint props both match {a=1,b=2}
        // with neither more constrained: genuinely ambiguous.
        let other_one = subset(&[("b", RawPropValue::Int(2))], "example:other");
        assert_eq!(
            BlockMappingTable::build_synthetic(&[one, other_one], &[], &[]).unwrap_err(),
            MappingError::AmbiguousRules
        );
    }

    #[test]
    fn shipped_build_refuses_synthetic_exact_rows() {
        // Exact rows have no Provenance to check, so the synthetic
        // example: namespace must be refused by the shipped builder
        // in both exact forms; before this guard, synthetic exact
        // data reached a shipped table while synthetic rules were
        // refused.
        assert_eq!(
            BlockMappingTable::build(&[], &[RawBlockState::bare("example:known")], &[])
                .unwrap_err(),
            MappingError::SyntheticProvenance
        );
        assert_eq!(
            BlockMappingTable::build(&[], &[], &["example:known"]).unwrap_err(),
            MappingError::SyntheticProvenance
        );
        // The test-only builder still accepts the same rows.
        let table = BlockMappingTable::build_synthetic(
            &[],
            &[RawBlockState::bare("example:known")],
            &["example:any_known"],
        )
        .unwrap();
        assert_eq!(table.exact_state_count(), 1);
    }

    #[test]
    fn owned_rows_build_and_resolve_without_static_leaks() {
        // Runtime-loaded ids (formatted, not &'static) go through
        // the same validation as const rows.
        let source = state(&format!("minecraft:new_{}", "block"), &[]);
        let table = BlockMappingTable::build_owned(
            [OwnedRule {
                source: source.clone(),
                match_mode: MatchMode::AnyState,
                target: state("minecraft:old_block", &[]),
                kind: MappingKind::Substitute,
                applies_to: ProtocolRange::below(NATIVE),
                provenance: Provenance::new(Origin::ExternalTable, "runtime fixture"),
            }],
            [state("minecraft:known", &[])],
            [Identifier::parse_namespaced("minecraft:any_known").unwrap()],
        )
        .unwrap();
        let resolved = table
            .resolve(&source, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "old_block");
        assert_eq!(
            resolved.provenance,
            Some(Provenance::new(Origin::ExternalTable, "runtime fixture"))
        );
        // Shipped guards apply to owned rows too: synthetic
        // provenance and the example: namespace are refused.
        let synthetic = OwnedRule {
            source: state("minecraft:a", &[]),
            match_mode: MatchMode::AnyState,
            target: state("minecraft:b", &[]),
            kind: MappingKind::Substitute,
            applies_to: ProtocolRange::below(NATIVE),
            provenance: SYNTH,
        };
        assert_eq!(
            BlockMappingTable::build_owned([synthetic], [], []).unwrap_err(),
            MappingError::SyntheticProvenance
        );
        assert_eq!(
            BlockMappingTable::build_owned([], [state("example:known", &[])], [])
                .unwrap_err(),
            MappingError::SyntheticProvenance
        );
    }

    #[test]
    fn geyser_json_builds_exact_update_and_substitute_rules() {
        // Fixture in the pinned Geyser shape (not shipped data):
        // {} keeps id+no props, state-only re-poses the same
        // block, bedrock_identifier substitutes another block.
        let native = vec![
            state("minecraft:stone", &[]),
            state("minecraft:oak_log", &[("axis", RawPropValue::Str("y"))]),
            state("minecraft:water", &[("level", RawPropValue::Int(0))]),
        ];
        let json = r#"[
            {},
            {"state": {"pillar_axis": "y"}},
            {"bedrock_identifier": "flowing_water", "state": {"liquid_depth": 1}}
        ]"#;
        let (table, stats) = BlockMappingTable::build_from_geyser_json(
            json,
            &native,
            ProtocolRange::below(NATIVE),
            "geyser fixture (not shipped)",
        )
        .unwrap();
        assert_eq!(
            stats,
            GeyserStats {
                entries: 3,
                exact: 1,
                state_update: 1,
                substitute: 1,
            }
        );
        assert_eq!(table.rule_count(), 3);
        let kinds: Vec<ResolutionKind> = native
            .iter()
            .map(|state| {
                table
                    .resolve(state, OLD, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .kind
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ResolutionKind::Rule(MappingKind::Exact),
                ResolutionKind::Rule(MappingKind::StateUpdate),
                ResolutionKind::Rule(MappingKind::Substitute),
            ]
        );
        let water = table
            .resolve(&native[2], OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(water.target.id().namespace(), "minecraft");
        assert_eq!(water.target.id().path(), "flowing_water");
        assert_eq!(
            water.target.prop("liquid_depth"),
            Some(&PropValue::Int(1))
        );
        assert_eq!(
            water.provenance.map(|p| p.origin),
            Some(Origin::ExternalTable)
        );
        // The string prop value survives the owned-entry
        // conversion (moved into the target, not cloned).
        let log = table
            .resolve(&native[1], OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(
            log.target.prop("pillar_axis"),
            Some(&PropValue::Str("y".into()))
        );
        // An unlisted native state is not covered by the table.
        assert_eq!(
            table.resolve(
                &state("minecraft:water", &[("level", RawPropValue::Int(2))]),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            ),
            None
        );
    }

    #[test]
    fn geyser_json_refuses_missized_and_malformed_tables() {
        let native = vec![state("minecraft:stone", &[])];
        let range = ProtocolRange::below(NATIVE);
        // Sized against another registry: refused, not truncated.
        assert_eq!(
            BlockMappingTable::build_from_geyser_json("[{}, {}]", &native, range, "fixture")
                .unwrap_err(),
            GeyserError::LengthMismatch {
                entries: 2,
                native_states: 1,
            }
        );
        for (json, needle) in [
            (r#"[{"bogus": 1}]"#, "unknown key"),
            (r#"[{"bedrock_identifier": "other:stone"}]"#, "bedrock_identifier"),
            (r#"[{"state": {"level": 1.5}}]"#, "not an integer"),
            (r#"[{"state": {"level": null}}]"#, "not int/string/bool"),
            (r#"[{"state": []}]"#, "not an object"),
            (r#"[3]"#, "entry is not an object"),
            // Duplicate keys must not silently last-wins: through
            // `serde_json::Map` each of these built a total-looking
            // table that had quietly dropped the first mapping.
            (
                r#"[{"bedrock_identifier": "stone", "bedrock_identifier": "dirt"}]"#,
                "duplicate key bedrock_identifier",
            ),
            (
                r#"[{"state": {"level": 0}, "state": {"level": 1}}]"#,
                "duplicate key state",
            ),
            (
                r#"[{"state": {"level": 0, "level": 1}}]"#,
                "duplicate key level in state",
            ),
        ] {
            let err =
                BlockMappingTable::build_from_geyser_json(json, &native, range, "fixture")
                    .unwrap_err();
            assert!(
                matches!(&err, GeyserError::Entry { index: 0, reason } if reason.contains(needle)),
                "{json} -> {err}"
            );
        }
        assert!(matches!(
            BlockMappingTable::build_from_geyser_json("{}", &native, range, "fixture")
                .unwrap_err(),
            GeyserError::Json(_)
        ));
        // Duplicate native states tie ambiguously, as const rows do.
        let dup = vec![native[0].clone(), native[0].clone()];
        assert_eq!(
            BlockMappingTable::build_from_geyser_json("[{}, {}]", &dup, range, "fixture")
                .unwrap_err(),
            GeyserError::Mapping(MappingError::AmbiguousRules)
        );
        // An empty table has no rows to validate against, so the
        // range/provenance checks must not depend on row count:
        // both used to build an Ok empty table.
        assert_eq!(
            BlockMappingTable::build_from_geyser_json(
                "[]",
                &[],
                ProtocolRange::new(OLD, Some(OLD)),
                "fixture",
            )
            .unwrap_err(),
            GeyserError::Mapping(MappingError::InvalidProtocolRange)
        );
        assert_eq!(
            BlockMappingTable::build_from_geyser_json("[]", &[], range, "  ").unwrap_err(),
            GeyserError::Mapping(MappingError::MissingProvenance)
        );
        // Empty against empty passes the length check, so it
        // needs its own refusal: a truncated fetch paired with
        // an empty native registry used to build an Ok table
        // that looked total over nothing.
        assert_eq!(
            BlockMappingTable::build_from_geyser_json("[]", &[], range, "fixture")
                .unwrap_err(),
            GeyserError::Json("empty table (truncated fetch?)".into())
        );
        // A foreign native id is refused by entry, whether the
        // entry inherits it (`{}` sent it to the old client
        // verbatim) or substitutes away from it: totality over
        // a non-Java registry is not a Geyser table.
        let foreign = vec![state("other:stone", &[])];
        for json in ["[{}]", r#"[{"bedrock_identifier": "stone"}]"#] {
            let err =
                BlockMappingTable::build_from_geyser_json(json, &foreign, range, "fixture")
                    .unwrap_err();
            assert!(
                matches!(&err, GeyserError::Entry { index: 0, reason }
                    if reason.contains("native state other:stone is not a minecraft: name")),
                "{json} -> {err}"
            );
        }
    }

    #[test]
    fn large_exact_table_builds_and_resolves_through_the_index() {
        // Geyser-scale shape in miniature: thousands of exact
        // states of one block. Correctness here; the hash index
        // (not a sibling scan) is what keeps it fast at 35k rows.
        let native: Vec<BlockState> = (0..2_000)
            .map(|level| {
                state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level))],
                )
            })
            .collect();
        let json = format!(
            "[{}]",
            (0..2_000)
                .map(|level| format!(r#"{{"state": {{"level": {}}}}}"#, level % 16))
                .collect::<Vec<_>>()
                .join(",")
        );
        let (table, stats) = BlockMappingTable::build_from_geyser_json(
            &json,
            &native,
            ProtocolRange::below(NATIVE),
            "geyser fixture (not shipped)",
        )
        .unwrap();
        assert_eq!(stats.entries, 2_000);
        assert_eq!(stats.state_update, 2_000 - 16);
        let last = table
            .resolve(&native[1_999], OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(last.target.prop("level"), Some(&PropValue::Int(15)));
        assert_eq!(last.dropped_props, vec![Box::<str>::from("level")]);
    }

    #[test]
    fn exact_rules_stay_out_of_the_broader_sibling_scan() {
        // Regression: exact rules used to live in the by-id vec
        // as well as the hash index, so best_rule scanned and
        // filtered out every sibling state on every resolve --
        // O(states of the block), exactly what the index exists
        // to avoid at Geyser scale (35723 rows).
        let provenance = Provenance::new(Origin::ExternalTable, "exact-scan fixture");
        let mut rules: Vec<OwnedRule> = (0..512)
            .map(|level| OwnedRule {
                source: state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level))],
                ),
                match_mode: MatchMode::ExactState,
                target: state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level % 16))],
                ),
                kind: if level < 16 {
                    MappingKind::Exact
                } else {
                    MappingKind::StateUpdate
                },
                applies_to: ProtocolRange::below(NATIVE),
                provenance,
            })
            .collect();
        // One broader rule for the same block: the only rule a
        // resolve may ever scan past the hash hit.
        rules.push(OwnedRule {
            source: state("minecraft:wire", &[]),
            match_mode: MatchMode::AnyState,
            target: state("minecraft:old_wire", &[]),
            kind: MappingKind::Substitute,
            applies_to: ProtocolRange::below(NATIVE),
            provenance,
        });
        let table = BlockMappingTable::build_owned(rules, [], []).unwrap();
        assert_eq!(table.rule_count(), 513);
        assert_eq!(table.exact_rule_index.len(), 512);
        let wire = Identifier::parse_namespaced("minecraft:wire").unwrap();
        assert_eq!(table.broader_rules_by_id[&wire].len(), 1);
        // The exact hit still beats the broader rule; an
        // unlisted state falls through to it.
        let listed = state(
            "minecraft:wire",
            &[("level", RawPropValue::Int(511))],
        );
        let resolved = table
            .resolve(&listed, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(
            resolved.kind,
            ResolutionKind::Rule(MappingKind::StateUpdate)
        );
        assert_eq!(resolved.target.prop("level"), Some(&PropValue::Int(15)));
        let unlisted = state(
            "minecraft:wire",
            &[("level", RawPropValue::Int(999))],
        );
        let resolved = table
            .resolve(&unlisted, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "old_wire");

        // Same exact source, disjoint protocol generations: both
        // rules share one hash entry and each generation picks
        // its own (the tie check must not refuse decidable
        // ranges now that it reads the exact index).
        let generation = |target: &'static str, range: ProtocolRange| OwnedRule {
            source: state("minecraft:a", &[]),
            match_mode: MatchMode::ExactState,
            target: state(target, &[]),
            kind: MappingKind::Substitute,
            applies_to: range,
            provenance,
        };
        let table = BlockMappingTable::build_owned(
            [
                generation(
                    "minecraft:older_b",
                    ProtocolRange::below(ClientProtocol::new(80)),
                ),
                generation(
                    "minecraft:newer_b",
                    ProtocolRange::new(ClientProtocol::new(80), Some(NATIVE)),
                ),
            ],
            [],
            [],
        )
        .unwrap();
        let a = state("minecraft:a", &[]);
        assert_eq!(
            table
                .resolve(&a, OLDER, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "older_b"
        );
        assert_eq!(
            table
                .resolve(&a, OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "newer_b"
        );
    }

    #[test]
    fn indexed_match_merge_dropped_and_duplicate_exact_refused() {
        // Regression for the resolve/insert fast paths: exact and
        // any-state rules are trusted to match via their index
        // keys, only subsets are re-tested, dropped_props merge-
        // walks the two sorted prop lists, and insert_rule checks
        // ties through the single entry it inserts into. Each
        // behaviour below must survive those shortcuts.
        let exact = rule(
            RawBlockState::with_props(
                "example:new",
                &[
                    ("a", RawPropValue::Int(1)),
                    ("b", RawPropValue::Int(2)),
                    ("d", RawPropValue::Int(3)),
                ],
            ),
            MatchMode::ExactState,
            RawBlockState::with_props(
                "example:exact_target",
                &[("a", RawPropValue::Int(1)), ("c", RawPropValue::Int(9))],
            ),
            MappingKind::Substitute,
        );
        let subset = rule(
            RawBlockState::with_props(
                "example:new",
                &[("a", RawPropValue::Int(1)), ("b", RawPropValue::Int(2))],
            ),
            MatchMode::PropertySubset,
            RawBlockState::with_props(
                "example:new",
                &[("a", RawPropValue::Int(1)), ("c", RawPropValue::Int(9))],
            ),
            MappingKind::StateUpdate,
        );
        let any = rule(
            RawBlockState::bare("example:new"),
            MatchMode::AnyState,
            RawBlockState::bare("example:old"),
            MappingKind::Substitute,
        );
        let table =
            BlockMappingTable::build_synthetic(&[any, subset, exact], &[], &[]).unwrap();

        // Exact beats subset/any; a=1 kept, b/d dropped, target-only
        // c is not a dropped source prop.
        let exact_state = state(
            "example:new",
            &[
                ("a", RawPropValue::Int(1)),
                ("b", RawPropValue::Int(2)),
                ("d", RawPropValue::Int(3)),
            ],
        );
        let resolved = table
            .resolve(&exact_state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "exact_target");
        assert_eq!(
            resolved.dropped_props,
            vec![Box::<str>::from("b"), Box::<str>::from("d")]
        );

        // Subset-only state (extra prop e, no exact hit): subset
        // fires, b/e dropped in sorted order.
        let subset_state = state(
            "example:new",
            &[
                ("a", RawPropValue::Int(1)),
                ("b", RawPropValue::Int(2)),
                ("e", RawPropValue::Int(5)),
            ],
        );
        let resolved = table
            .resolve(&subset_state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::StateUpdate));
        assert_eq!(
            resolved.dropped_props,
            vec![Box::<str>::from("b"), Box::<str>::from("e")]
        );

        // Subset does not match (a=9): falls through to any-state.
        let any_state = state("example:new", &[("a", RawPropValue::Int(9))]);
        let resolved = table
            .resolve(&any_state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.target.id().path(), "old");
        assert_eq!(resolved.dropped_props, vec![Box::<str>::from("a")]);

        // Palette dedup keeps first-seen order across duplicates.
        let palette = table.remap_palette(
            &[subset_state.clone(), exact_state, subset_state],
            OLD,
            NATIVE,
            &FallbackPolicy::Refuse,
        );
        assert_eq!(palette.len(), 2);
        assert_eq!(
            palette[0].1.as_ref().unwrap().kind,
            ResolutionKind::Rule(MappingKind::StateUpdate)
        );

        // Same exact source + same range inserted twice: the
        // occupied-entry tie check still refuses it.
        assert_eq!(
            BlockMappingTable::build_synthetic(&[exact, exact], &[], &[]).unwrap_err(),
            MappingError::AmbiguousRules
        );
    }

    #[test]
    fn exact_hit_short_circuits_but_uncovered_range_falls_through() {
        // Regression for storing exact rules source-less under
        // their hash key and returning an applicable exact rule
        // without scanning broader rules: the exact ordering
        // (narrower range wins, either insertion order) and the
        // fall-through when no exact range covers the client
        // must both survive the shortcut.
        let exact = |target: &'static str, range: ProtocolRange| {
            let mut r = rule(
                RawBlockState::with_props("example:new", &[("a", RawPropValue::Int(1))]),
                MatchMode::ExactState,
                RawBlockState::bare(target),
                MappingKind::Substitute,
            );
            r.applies_to = range;
            r
        };
        let wide = exact("example:exact_wide", ProtocolRange::below(NATIVE));
        let narrow = exact(
            "example:exact_narrow",
            ProtocolRange::below(ClientProtocol::new(80)),
        );
        let subset = rule(
            RawBlockState::with_props("example:new", &[("a", RawPropValue::Int(1))]),
            MatchMode::PropertySubset,
            RawBlockState::bare("example:subset_sub"),
            MappingKind::Substitute,
        );
        let any = rule(
            RawBlockState::bare("example:new"),
            MatchMode::AnyState,
            RawBlockState::bare("example:any_sub"),
            MappingKind::Substitute,
        );
        let a1 = state("example:new", &[("a", RawPropValue::Int(1))]);

        for rules in [
            [any, subset, wide, narrow],
            [narrow, wide, subset, any],
        ] {
            let table = BlockMappingTable::build_synthetic(&rules, &[], &[]).unwrap();
            // Both exact ranges cover OLDER: the narrower wins.
            assert_eq!(
                table
                    .resolve(&a1, OLDER, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .target
                    .id()
                    .path(),
                "exact_narrow"
            );
            // Only the wide exact range covers OLD; it still
            // shadows the subset/any rules for the same block.
            assert_eq!(
                table
                    .resolve(&a1, OLD, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .target
                    .id()
                    .path(),
                "exact_wide"
            );
        }

        // No exact range covers OLD here: resolution must fall
        // through to the subset rule, not stop at the exact
        // hash hit, and a state the subset misses reaches any.
        let table = BlockMappingTable::build_synthetic(&[any, subset, narrow], &[], &[]).unwrap();
        assert_eq!(
            table
                .resolve(&a1, OLDER, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "exact_narrow"
        );
        assert_eq!(
            table
                .resolve(&a1, OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "subset_sub"
        );
        let a9 = state("example:new", &[("a", RawPropValue::Int(9))]);
        assert_eq!(
            table
                .resolve(&a9, OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "any_sub"
        );

        // Duplicate Geyser keys are still refused by name in
        // either key order now that two flags track them instead
        // of a per-entry seen-keys vec.
        let native = vec![state("minecraft:stone", &[])];
        for (json, needle) in [
            (
                r#"[{"state": {}, "bedrock_identifier": "stone", "state": {}}]"#,
                "duplicate key state",
            ),
            (
                r#"[{"state": {}, "bedrock_identifier": "stone", "bedrock_identifier": "dirt"}]"#,
                "duplicate key bedrock_identifier",
            ),
        ] {
            let err = BlockMappingTable::build_from_geyser_json(
                json,
                &native,
                ProtocolRange::below(NATIVE),
                "fixture",
            )
            .unwrap_err();
            assert!(
                matches!(&err, GeyserError::Entry { index: 0, reason } if reason.contains(needle)),
                "{json} -> {err}"
            );
        }

        // Canonical prop order and duplicate refusal survive the
        // unstable sort in BlockState::new.
        let sorted = state(
            "example:x",
            &[
                ("c", RawPropValue::Int(3)),
                ("a", RawPropValue::Int(1)),
                ("b", RawPropValue::Int(2)),
            ],
        );
        let names: Vec<&str> = sorted.props().iter().map(|(name, _)| name.as_ref()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        assert!(matches!(
            RawBlockState::with_props(
                "example:x",
                &[("a", RawPropValue::Int(1)), ("a", RawPropValue::Int(2))],
            )
            .to_owned_state()
            .unwrap_err(),
            MappingError::DuplicateProp(_)
        ));
    }

    #[test]
    fn exact_rule_reports_no_dropped_props_without_hiding_updates() {
        // Regression for the resolve fast path that skips the
        // dropped-props merge walk for Exact rules (insert-time
        // validation makes source == target, so the walk could
        // only return empty): the exact resolution must stay
        // prop-for-prop identical with no dropped props, and a
        // neighbouring non-exact rule must still report every
        // changed/vanished prop through the walk.
        let kept = RawBlockState::with_props(
            "example:kept",
            &[
                ("a", RawPropValue::Int(1)),
                ("b", RawPropValue::Str("x")),
                ("c", RawPropValue::Bool(true)),
            ],
        );
        let table = BlockMappingTable::build_synthetic(
            &[
                rule(
                    RawBlockState::with_props(
                        "example:kept",
                        &[("a", RawPropValue::Int(1))],
                    ),
                    MatchMode::PropertySubset,
                    RawBlockState::with_props(
                        "example:kept",
                        &[("a", RawPropValue::Int(2))],
                    ),
                    MappingKind::StateUpdate,
                ),
                rule(kept, MatchMode::ExactState, kept, MappingKind::Exact),
            ],
            &[],
            &[],
        )
        .unwrap();

        // The exact state also matches the subset rule, but the
        // exact rule wins and keeps every prop.
        let exact_state = state(
            "example:kept",
            &[
                ("a", RawPropValue::Int(1)),
                ("b", RawPropValue::Str("x")),
                ("c", RawPropValue::Bool(true)),
            ],
        );
        let resolved = table
            .resolve(&exact_state, OLD, NATIVE, &FallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ResolutionKind::Rule(MappingKind::Exact));
        assert_eq!(resolved.target, exact_state);
        assert!(resolved.dropped_props.is_empty());
        assert!(!resolved.kind.is_lossy());
        assert_eq!(resolved.provenance, Some(SYNTH));

        // A state only the subset rule covers still goes through
        // the merge walk: a changed and b vanished, both named.
        let updated = table
            .resolve(
                &state(
                    "example:kept",
                    &[
                        ("a", RawPropValue::Int(1)),
                        ("b", RawPropValue::Str("y")),
                    ],
                ),
                OLD,
                NATIVE,
                &FallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(
            updated.kind,
            ResolutionKind::Rule(MappingKind::StateUpdate)
        );
        assert_eq!(updated.target.prop("a"), Some(&PropValue::Int(2)));
        assert_eq!(
            updated.dropped_props,
            vec![Box::<str>::from("a"), Box::<str>::from("b")]
        );
        assert!(updated.kind.is_lossy());
    }

    #[test]
    fn fast_hash_maps_resolve_dedup_and_refuse_ties() {
        // Regression for the FxHasher swap: the exact-rule index,
        // the any-state ambiguity index and the palette dedup set
        // all hash through it now. None of them exposes iteration
        // order, so every result below must match the SipHash
        // behaviour exactly -- each of many exact states resolves
        // to its own rule, palette duplicates dedup in first-seen
        // order, and a same-range any-state tie is still refused.
        let provenance = Provenance::new(Origin::ExternalTable, "fast-hash fixture");
        let rules: Vec<OwnedRule> = (0..256)
            .map(|level| OwnedRule {
                source: state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level))],
                ),
                match_mode: MatchMode::ExactState,
                target: state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level % 16))],
                ),
                kind: if level < 16 {
                    MappingKind::Exact
                } else {
                    MappingKind::StateUpdate
                },
                applies_to: ProtocolRange::below(NATIVE),
                provenance,
            })
            .collect();
        let table = BlockMappingTable::build_owned(rules, [], []).unwrap();
        assert_eq!(table.exact_rule_index.len(), 256);
        for level in 0..256 {
            let resolved = table
                .resolve(
                    &state(
                        "minecraft:wire",
                        &[("level", RawPropValue::Int(level))],
                    ),
                    OLD,
                    NATIVE,
                    &FallbackPolicy::Refuse,
                )
                .unwrap();
            assert_eq!(
                resolved.target.prop("level"),
                Some(&PropValue::Int(level % 16)),
                "level {level}"
            );
        }
        // Reverse order plus a duplicate of the head and tail:
        // dedup keeps first-seen order, so 255 leads and 0 ends.
        let mut palette: Vec<BlockState> = (0..256)
            .rev()
            .map(|level| {
                state(
                    "minecraft:wire",
                    &[("level", RawPropValue::Int(level))],
                )
            })
            .collect();
        palette.push(palette[0].clone());
        palette.push(palette[255].clone());
        let remapped = table.remap_palette(&palette, OLD, NATIVE, &FallbackPolicy::Refuse);
        assert_eq!(remapped.len(), 256);
        assert_eq!(
            remapped[0].0.prop("level"),
            Some(&PropValue::Int(255))
        );
        assert_eq!(remapped[255].0.prop("level"), Some(&PropValue::Int(0)));
        assert!(remapped.iter().all(|(_, resolved)| resolved.is_some()));
        // The ambiguity index hashes block ids through FxHasher
        // too: two same-range any-state rules for one block tie.
        let any = rule(
            RawBlockState::bare("example:a"),
            MatchMode::AnyState,
            RawBlockState::bare("example:b"),
            MappingKind::Substitute,
        );
        assert_eq!(
            BlockMappingTable::build_synthetic(&[any, any], &[], &[]).unwrap_err(),
            MappingError::AmbiguousRules
        );
    }

    #[test]
    fn geyser_targets_pair_with_native_and_conversion_errors_win() {
        // Regression for storing only (target, kind) between the
        // conversion and insert phases instead of a full
        // OwnedRule (with a cloned source) per row: each target
        // must still pair with its own native state, in an
        // order where a zip misalignment would change every
        // kind, and the two phases must not merge -- a malformed
        // later entry still errors before an earlier duplicate
        // native state can tie ambiguously at insert time.
        let native = vec![
            state("minecraft:water", &[("level", RawPropValue::Int(0))]),
            state("minecraft:stone", &[]),
            state("minecraft:oak_log", &[("axis", RawPropValue::Str("y"))]),
        ];
        let json = r#"[
            {"bedrock_identifier": "flowing_water", "state": {"liquid_depth": 1}},
            {},
            {"state": {"pillar_axis": "y"}}
        ]"#;
        let (table, stats) = BlockMappingTable::build_from_geyser_json(
            json,
            &native,
            ProtocolRange::below(NATIVE),
            "geyser fixture (not shipped)",
        )
        .unwrap();
        assert_eq!(
            stats,
            GeyserStats {
                entries: 3,
                exact: 1,
                state_update: 1,
                substitute: 1,
            }
        );
        let kinds: Vec<ResolutionKind> = native
            .iter()
            .map(|state| {
                table
                    .resolve(state, OLD, NATIVE, &FallbackPolicy::Refuse)
                    .unwrap()
                    .kind
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ResolutionKind::Rule(MappingKind::Substitute),
                ResolutionKind::Rule(MappingKind::Exact),
                ResolutionKind::Rule(MappingKind::StateUpdate),
            ]
        );
        assert_eq!(
            table
                .resolve(&native[0], OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .id()
                .path(),
            "flowing_water"
        );
        assert_eq!(
            table
                .resolve(&native[2], OLD, NATIVE, &FallbackPolicy::Refuse)
                .unwrap()
                .target
                .prop("pillar_axis"),
            Some(&PropValue::Str("y".into()))
        );

        // Duplicate native states (an insert-time ambiguity)
        // plus a malformed third entry: conversion runs to
        // completion first, so the entry error is reported,
        // not AmbiguousRules.
        let dup = vec![native[1].clone(), native[1].clone(), native[1].clone()];
        let err = BlockMappingTable::build_from_geyser_json(
            r#"[{}, {}, {"bogus": 1}]"#,
            &dup,
            ProtocolRange::below(NATIVE),
            "fixture",
        )
        .unwrap_err();
        assert!(
            matches!(&err, GeyserError::Entry { index: 2, reason }
                if reason.contains("unknown key")),
            "{err}"
        );
        // Without the malformed entry the same duplicates are
        // still refused as ambiguous at insert time.
        assert_eq!(
            BlockMappingTable::build_from_geyser_json(
                "[{}, {}, {}]",
                &dup,
                ProtocolRange::below(NATIVE),
                "fixture",
            )
            .unwrap_err(),
            GeyserError::Mapping(MappingError::AmbiguousRules)
        );
    }
}
