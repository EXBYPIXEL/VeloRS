//! New-version item -> older-client (1.21.50) substitute/update
//! mapping (multi-version lane W45).
//!
//! Decision this serves (EXBY, 2026-12-17): velors is native on the
//! new version, but lower protocols (e.g. 1.21.50) must also join on
//! the main port; items the old client does not know get a
//! substitute or an updated (aux-translated) form instead of being
//! sent verbatim, and translation runs only for a joining old
//! client. This is the item twin of
//! `horizon_core::block_mapping`, whose protocol/provenance types it
//! reuses instead of duplicating them.
//!
//! Prep only, not live: nothing calls this yet, it sends nothing on
//! the wire, and it must not be described as multi-version support
//! until a production inventory/item-packet path resolves through
//! it (one integrator, shared-caller lock), the local duplicate (if
//! any) is deleted in that change, and EXBY's phone test on the old
//! client passes.
//!
//! Real data only, nothing fabricated:
//! * The seed rule table is EMPTY. The tree holds no new-version
//!   item registry and no new -> 1.21.50 downgrade table to copy
//!   rows from; inventing substitute pairs would fabricate registry
//!   data. Rows arrive later from a generated registry diff or a
//!   manual decision, each carrying [`Provenance`]; the builder
//!   refuses rows without one. Test rows use the synthetic
//!   `example:` namespace and [`Origin::SyntheticTest`].
//! * The one real old-client dataset in-tree is
//!   `data/item_table.txt` (the 1.21.50 item table the root crate
//!   already sends in StartGame, `src/registry.rs`
//!   `ITEM_TABLE_TXT`). It stays the single owner of that data:
//!   this module `include_str!`s the same file (no second copy of
//!   the 1789 ids), parses only its id column, and derives
//!   [`old_client_item_ids`], [`classify_item`],
//!   [`audit_seed_rules`] and [`uncovered_absent_items`] from it.
//!   Newer items really are absent from it (e.g. `copper_chest`,
//!   `dried_ghast`, `shelf`, `copper_spear`); they classify as
//!   [`ItemClassification::AbsentNeedsSubstitute`] and stay a loud
//!   refusal until a provenanced row covers them -- no target is
//!   guessed here. The registry-diff section below
//!   ([`diff_item_tables`], [`diff_native_ids_against_old_client`])
//!   is how the owed list is generated once a real native table /
//!   id list is supplied by the integrator; it derives everything
//!   from its inputs and this same real table, and invents no id,
//!   target, or network value. Knowing an id says nothing about whether a
//!   particular new-version aux/components of it are valid on
//!   1.21.50; that is an `AuxUpdate` row's job, not assumed.
//! * Protocol numbers are not duplicated here either; callers pass
//!   native/client [`ClientProtocol`] values (owned by
//!   `src/config.rs`) and rules carry their [`ProtocolRange`].
//!
//! One-way and lossy: substitute/update mappings are many-to-one;
//! there is no reverse lookup, and a mapped stack must never be
//! written back into the native inventory/world. Count is always
//! preserved; when a lossy rule fires on a stack carrying extra
//! components, [`MappedStack::components_dropped`] says so instead
//! of letting native components leak to a client that cannot parse
//! them.
//!
//! Resolution order in [`ItemMappingTable::resolve`] (never silent:
//! [`ItemResolution`] reports which step fired):
//! 1. Client protocol >= native protocol: identity.
//! 2. Best matching rule for the client's protocol range
//!    (exact-aux beats any-aux; narrower protocol range wins within
//!    one specificity). Same-specificity overlaps with no narrower
//!    winner (equal range width) are refused at build time, so this
//!    step is deterministic.
//! 3. Item registered known to the old client (caller-supplied,
//!    e.g. parsed from `data/item_table.txt`): identity, aux
//!    passed through untouched.
//! 4. The caller's [`ItemFallbackPolicy`]: refuse (`None`) by
//!    default, or substitute a caller-supplied item+aux (the caller
//!    owns the registry and knows its placeholder; this module
//!    hardcodes no air/placeholder id for any version).

use std::borrow::Cow;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, OnceLock};

use horizon_core::block_mapping::{ClientProtocol, Origin, ProtocolRange, Provenance};
use horizon_core::identifier::Identifier;

use crate::items::ItemStack;

/// What a rule does to the item for the old client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemMappingKind {
    /// The item exists as-is on the old client (target == source,
    /// aux preserved). Recorded as a rule when the known-old data
    /// cannot say so.
    Exact,
    /// Same item, aux/damage translated to a value the old client
    /// knows (the "update" half of the decision).
    AuxUpdate,
    /// A different item stands in for one the old client lacks
    /// (the "substitute" half).
    Substitute,
    /// The item is hidden from the old client; the target is
    /// whatever the data says to show instead.
    Hidden,
}

impl ItemMappingKind {
    /// Everything except [`ItemMappingKind::Exact`] loses
    /// information and must never be written back natively.
    #[must_use]
    pub fn is_lossy(self) -> bool {
        self != Self::Exact
    }
}

/// One raw downgrade rule (const data row).
///
/// `source_aux: None` matches any aux of `source_id`;
/// `target_aux: None` preserves the source aux and is only valid
/// for [`ItemMappingKind::Exact`] -- a substitute/update must state
/// the aux the old client receives, never inherit a native aux
/// whose meaning there is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawItemRule {
    pub source_id: &'static str,
    pub source_aux: Option<u32>,
    pub target_id: &'static str,
    pub target_aux: Option<u32>,
    pub kind: ItemMappingKind,
    pub applies_to: ProtocolRange,
    pub provenance: Provenance,
}

/// A validated, owned rule inside a built table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemRule {
    source_id: Identifier,
    source_aux: Option<u32>,
    target_id: Identifier,
    target_aux: Option<u32>,
    kind: ItemMappingKind,
    applies_to: ProtocolRange,
    provenance: Provenance,
}

impl ItemRule {
    #[must_use]
    pub fn source_id(&self) -> &Identifier {
        &self.source_id
    }

    #[must_use]
    pub fn source_aux(&self) -> Option<u32> {
        self.source_aux
    }

    #[must_use]
    pub fn target_id(&self) -> &Identifier {
        &self.target_id
    }

    #[must_use]
    pub fn target_aux(&self) -> Option<u32> {
        self.target_aux
    }

    #[must_use]
    pub fn kind(&self) -> ItemMappingKind {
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

    fn specificity(&self) -> u8 {
        u8::from(self.source_aux.is_some())
    }

    fn matches(&self, id: &Identifier, aux: u32) -> bool {
        &self.source_id == id && self.source_aux.is_none_or(|want| want == aux)
    }

    /// Could some (id, aux) match both patterns? Used to refuse
    /// ambiguous same-specificity overlaps at build time.
    fn pattern_overlaps(&self, other: &Self) -> bool {
        self.source_id == other.source_id
            && match (self.source_aux, other.source_aux) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

/// What to do when no rule and no known-old entry covers an item
/// for an old client.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ItemFallbackPolicy {
    /// Refuse: `resolve` returns `None` and the caller decides
    /// (log, count, hide the slot). The default, so an incomplete
    /// table is loud instead of silently wrong.
    #[default]
    Refuse,
    /// Substitute this caller-supplied item+aux (the caller owns
    /// the registry and knows its placeholder).
    Substitute { id: Identifier, aux: u32 },
}

/// Which resolution step fired. Reported, never silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemResolutionKind {
    /// Client is at/above the native protocol; item sent as-is.
    NativeIdentity,
    /// A table rule fired.
    Rule(ItemMappingKind),
    /// Item is in the caller-supplied known-old data.
    KnownOld,
    /// [`ItemFallbackPolicy::Substitute`] fired.
    Fallback,
}

impl ItemResolutionKind {
    #[must_use]
    pub fn is_lossy(self) -> bool {
        match self {
            Self::NativeIdentity | Self::KnownOld => false,
            Self::Rule(kind) => kind.is_lossy(),
            Self::Fallback => true,
        }
    }
}

/// The result of resolving one native item+aux for one client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemResolution {
    pub target_id: Identifier,
    pub target_aux: u32,
    pub kind: ItemResolutionKind,
    /// Provenance of the rule that fired, when one did.
    pub provenance: Option<Provenance>,
}

/// A native stack translated for one old client. `stack` is a new
/// stack (the native one is never mutated): count preserved, item
/// and damage replaced, and extra components cleared exactly when
/// `components_dropped` is set.
#[derive(Clone, Debug)]
pub struct MappedStack {
    pub stack: ItemStack,
    pub kind: ItemResolutionKind,
    pub components_dropped: bool,
    pub provenance: Option<Provenance>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemMappingError {
    InvalidId(Box<str>),
    /// A rule with an empty provenance reference.
    MissingProvenance,
    /// `min >= max_exclusive`.
    InvalidProtocolRange,
    /// Kind/target mismatch (e.g. Substitute to the same item,
    /// AuxUpdate changing the item or preserving aux, Exact
    /// changing id/aux).
    KindTargetMismatch,
    /// Two same-specificity, same-range-width rules can match the
    /// same item+aux for an overlapping protocol range, so neither
    /// is the narrower winner; resolution would be arbitrary.
    AmbiguousRules,
    /// A malformed line in item-table text (1-based line number).
    MalformedItemTableLine(usize),
    /// Seed rows failed [`audit_seed_rules`] against the real
    /// 1.21.50 table (problem count; audit again for detail).
    SeedAuditFailed(usize),
    /// The same item id appears twice in one table fed to
    /// [`diff_item_tables`]; which row is real would be a guess.
    DuplicateItemTableId(Box<str>),
}

impl fmt::Display for ItemMappingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(f, "invalid item id: {id}"),
            Self::MissingProvenance => f.write_str("mapping row without provenance reference"),
            Self::InvalidProtocolRange => f.write_str("empty protocol range"),
            Self::KindTargetMismatch => {
                f.write_str("mapping kind does not match source/target relationship")
            }
            Self::AmbiguousRules => {
                f.write_str("ambiguous same-specificity rules for overlapping protocols")
            }
            Self::MalformedItemTableLine(line) => {
                write!(f, "malformed item table line {line}")
            }
            Self::SeedAuditFailed(count) => {
                write!(f, "seed rows failed real-table audit ({count} problems)")
            }
            Self::DuplicateItemTableId(id) => {
                write!(f, "duplicate item id in item table: {id}")
            }
        }
    }
}

impl std::error::Error for ItemMappingError {}

/// Seed downgrade rules. EMPTY, on purpose (see module docs): no
/// in-tree new-version -> 1.21.50 item table exists to seed from,
/// and inventing rows would fabricate registry data. Fill from a
/// generated registry diff / manual decisions, each row carrying
/// its [`Provenance`] (reference [`OLD_ITEM_TABLE_REFERENCE`] for
/// rows whose absence [`diff_item_tables`] /
/// [`diff_native_ids_against_old_client`] proved).
pub const SEED_ITEM_RULES: &[RawItemRule] = &[];

/// The real 1.21.50 item table, shared with `src/registry.rs`
/// (`ITEM_TABLE_TXT`); only the id column is read here, the
/// network-id/flag columns stay owned by the root registry.
const OLD_ITEM_TABLE_TXT: &str = include_str!("../../../data/item_table.txt");

/// Provenance reference for anything derived from the table above.
pub const OLD_ITEM_TABLE_REFERENCE: &str = "data/item_table.txt (1.21.50 item table)";

/// Item ids the 1.21.50 client knows, namespaced as stored
/// (`minecraft:...`), sorted and unique. Parsed once from
/// [`OLD_ITEM_TABLE_TXT`]; sorted defensively so binary search
/// stays valid if the file's own order ever changes.
#[must_use]
pub fn old_client_item_ids() -> &'static [&'static str] {
    static IDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids: Vec<&'static str> = OLD_ITEM_TABLE_TXT
            .lines()
            .filter_map(|line| line.split(',').next())
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    })
}

/// Namespaced spelling of `id`, borrowed when it already carries
/// a namespace: the lookup paths below run per native id (audit,
/// coverage, diff), so an already-namespaced id must not pay an
/// allocation just to be looked up. Only a bare id allocates, to
/// gain its default `minecraft:` prefix.
fn namespaced_cow(id: &str) -> Cow<'_, str> {
    if id.contains(':') {
        Cow::Borrowed(id)
    } else {
        Cow::Owned(format!("minecraft:{id}"))
    }
}

/// Does the 1.21.50 table contain this item id? Accepts bare
/// (`stone`) and namespaced (`minecraft:stone`) spellings;
/// foreign namespaces and malformed ids are simply not known.
#[must_use]
pub fn old_client_knows_item(id: &str) -> bool {
    let namespaced = namespaced_cow(id);
    let namespaced = &*namespaced;
    Identifier::parse_namespaced(namespaced).is_some_and(|parsed| {
        parsed.namespace() == "minecraft"
            && old_client_item_ids().binary_search(&namespaced).is_ok()
    })
}

/// Where a native (new-version) item id stands for a 1.21.50
/// client, by id existence only (aux/components are separate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemClassification {
    /// In the 1.21.50 table: no substitute needed for the id.
    KnownToOldClient,
    /// A vanilla id the 1.21.50 table lacks: a substitute (or
    /// hide) row is owed before it can be sent to that client.
    AbsentNeedsSubstitute,
    /// Non-`minecraft:` namespace: known only via a pack this
    /// module cannot see. Never auto-substituted.
    ForeignNamespace,
    /// Not a well-formed namespaced/bare identifier.
    Invalid,
}

/// Classify one native item id against the real 1.21.50 table.
#[must_use]
pub fn classify_item(id: &str) -> ItemClassification {
    // One borrowed spelling, one parse, then the table search
    // directly: routing through `old_client_knows_item` here
    // re-allocated the spelling and re-parsed the same id on
    // every classification, for a check this parse already did.
    let namespaced = namespaced_cow(id);
    let namespaced = &*namespaced;
    let Some(parsed) = Identifier::parse_namespaced(namespaced) else {
        return ItemClassification::Invalid;
    };
    if parsed.namespace() != "minecraft" {
        return ItemClassification::ForeignNamespace;
    }
    if old_client_item_ids().binary_search(&namespaced).is_ok() {
        ItemClassification::KnownToOldClient
    } else {
        ItemClassification::AbsentNeedsSubstitute
    }
}

/// Why a proposed seed row is not shippable against the real
/// 1.21.50 table. Reported, never repaired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemRowProblem {
    InvalidSourceId,
    InvalidTargetId,
    /// Source or target outside the `minecraft:` namespace.
    ForeignNamespace,
    /// Any-aux `Substitute`/`Hidden` for an item 1.21.50 already
    /// has: it would hide a real item at every aux (use
    /// `Exact`/`AuxUpdate`, or scope the row to the new aux that
    /// needs replacing).
    SourceAlreadyKnown,
    /// `Exact`/`AuxUpdate` for an item 1.21.50 lacks: there is
    /// no old item to keep/update, a substitute is owed instead.
    SourceUnknownToOldClient,
    /// Target absent from 1.21.50: the old client could not
    /// render the substitute either.
    TargetUnknownToOldClient,
    MissingProvenance,
    /// Synthetic test data must never ship.
    SyntheticProvenance,
    /// Empty protocol range (`min >= max_exclusive`): fires for
    /// no client, and [`ItemMappingTable::build`] refuses it.
    InvalidProtocolRange,
    /// Kind/target shape [`ItemMappingTable::build`] refuses
    /// (e.g. `Substitute` without a stated target aux or to the
    /// same item, `Exact` changing aux).
    KindTargetMismatch,
}

impl fmt::Display for ItemRowProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSourceId => "source is not a valid identifier",
            Self::InvalidTargetId => "target is not a valid identifier",
            Self::ForeignNamespace => "source/target outside the minecraft: namespace",
            Self::SourceAlreadyKnown => {
                "any-aux substitute/hidden for an item the old client has"
            }
            Self::SourceUnknownToOldClient => {
                "exact/aux-update for an item the old client lacks"
            }
            Self::TargetUnknownToOldClient => "target does not exist on the old client",
            Self::MissingProvenance => "row without provenance reference",
            Self::SyntheticProvenance => "synthetic provenance must not ship",
            Self::InvalidProtocolRange => "empty protocol range",
            Self::KindTargetMismatch => {
                "mapping kind does not match source/target relationship"
            }
        })
    }
}

/// Result of [`audit_seed_rules`]: clean-row count plus every
/// problem as `(row_index, problem)`, in row order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemRowAudit {
    pub valid_rows: usize,
    pub problems: Vec<(usize, ItemRowProblem)>,
}

impl ItemRowAudit {
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Kind/target shape one row must have, shared by
/// [`audit_seed_rules`] and [`ItemMappingTable::build`] so the
/// audit can never call a row clean that the builder then
/// refuses (or vice versa). `same_item` is the caller's
/// source==target verdict on its own id spelling.
fn kind_target_ok(
    kind: ItemMappingKind,
    same_item: bool,
    source_aux: Option<u32>,
    target_aux: Option<u32>,
) -> bool {
    match kind {
        // Exact preserves id and aux (target_aux None, or
        // restating the matched source aux).
        ItemMappingKind::Exact => {
            same_item
                && match (source_aux, target_aux) {
                    (_, None) => true,
                    (Some(source), Some(target)) => source == target,
                    (None, Some(_)) => false,
                }
        }
        // AuxUpdate: same item, stated target aux that actually
        // changes the matched aux (any-aux source clamping to
        // one aux is a real update).
        ItemMappingKind::AuxUpdate => {
            same_item && target_aux.is_some_and(|target| source_aux != Some(target))
        }
        ItemMappingKind::Substitute | ItemMappingKind::Hidden => {
            !same_item && target_aux.is_some()
        }
    }
}

/// Audit proposed seed rows against the real 1.21.50 table, so a
/// fabricated/wrong row cannot slip in quietly. A row can collect
/// several problems; it counts as valid only with none. Every
/// per-row refusal [`ItemMappingTable::build`] makes (provenance,
/// empty protocol range, kind/target shape) is audited here too,
/// so a clean row is never one the builder then rejects; only
/// cross-row ambiguity remains the builder's job.
#[must_use]
pub fn audit_seed_rules(rows: &[RawItemRule]) -> ItemRowAudit {
    let mut audit = ItemRowAudit::default();
    for (index, row) in rows.iter().enumerate() {
        let mut problems = Vec::new();
        if row.provenance.reference.trim().is_empty() {
            problems.push(ItemRowProblem::MissingProvenance);
        }
        if row.provenance.origin == Origin::SyntheticTest {
            problems.push(ItemRowProblem::SyntheticProvenance);
        }
        if row
            .applies_to
            .max_exclusive
            .is_some_and(|max| row.applies_to.min >= max)
        {
            problems.push(ItemRowProblem::InvalidProtocolRange);
        }
        if !kind_target_ok(
            row.kind,
            namespaced_cow(row.source_id) == namespaced_cow(row.target_id),
            row.source_aux,
            row.target_aux,
        ) {
            problems.push(ItemRowProblem::KindTargetMismatch);
        }
        match classify_item(row.source_id) {
            ItemClassification::Invalid => problems.push(ItemRowProblem::InvalidSourceId),
            ItemClassification::ForeignNamespace => {
                problems.push(ItemRowProblem::ForeignNamespace);
            }
            ItemClassification::KnownToOldClient => {
                // `Hidden` hides at every aux exactly like an
                // any-aux `Substitute` does; flagging only the
                // latter let a hidden row silently remove a real
                // 1.21.50 item while the audit called it clean
                // (the block twin audits both kinds alike).
                if matches!(
                    row.kind,
                    ItemMappingKind::Substitute | ItemMappingKind::Hidden
                ) && row.source_aux.is_none()
                {
                    problems.push(ItemRowProblem::SourceAlreadyKnown);
                }
            }
            ItemClassification::AbsentNeedsSubstitute => {
                if matches!(
                    row.kind,
                    ItemMappingKind::Exact | ItemMappingKind::AuxUpdate
                ) {
                    problems.push(ItemRowProblem::SourceUnknownToOldClient);
                }
            }
        }
        match classify_item(row.target_id) {
            ItemClassification::Invalid => problems.push(ItemRowProblem::InvalidTargetId),
            ItemClassification::ForeignNamespace => {
                if !problems.contains(&ItemRowProblem::ForeignNamespace) {
                    problems.push(ItemRowProblem::ForeignNamespace);
                }
            }
            ItemClassification::AbsentNeedsSubstitute => {
                problems.push(ItemRowProblem::TargetUnknownToOldClient);
            }
            ItemClassification::KnownToOldClient => {}
        }
        if problems.is_empty() {
            audit.valid_rows += 1;
        }
        audit
            .problems
            .extend(problems.into_iter().map(|problem| (index, problem)));
    }
    audit
}

/// Ids a row set actually covers for an absent item: only a
/// shippable any-aux `Substitute`/`Hidden` row with a stated
/// target aux pointing at an item the old client has. Shippable
/// means the row could actually land in a built table: stated
/// non-synthetic provenance ([`audit_seed_rules`] /
/// [`ItemMappingTable::build`] refuse synthetic or
/// provenance-less rows) and a non-empty protocol range (an
/// empty range fires for no client and `build` refuses it).
/// Counting an unshippable row as covering would drop the item
/// from the owed worklist while no table substitutes it. An exact-aux row
/// still leaves every other aux refusing in
/// [`ItemMappingTable::resolve`]; an `Exact`/`AuxUpdate` row
/// sends the absent id itself (the rows
/// [`ItemRowProblem::SourceUnknownToOldClient`] refuses); and a
/// substitute whose target is also absent (or whose aux is
/// unstated, which [`ItemMappingTable::build`] refuses) gives
/// the old client nothing it can render. Counting any of those
/// as covered would shrink the owed worklist below what is
/// actually owed.
fn covered_absent_ids(rows: &[RawItemRule]) -> BTreeSet<String> {
    rows.iter()
        .filter(|row| {
            row.source_aux.is_none()
                && !row.provenance.reference.trim().is_empty()
                && row.provenance.origin != Origin::SyntheticTest
                && row
                    .applies_to
                    .max_exclusive
                    .is_none_or(|max| row.applies_to.min < max)
                && matches!(
                    row.kind,
                    ItemMappingKind::Substitute | ItemMappingKind::Hidden
                )
                && row.target_aux.is_some()
                // Borrowed spelling compare (as in
                // `audit_seed_rules`): allocating both namespaced
                // spellings just to compare them wasted two
                // `String`s per candidate row; only a covering
                // row's source is materialized, below.
                && namespaced_cow(row.source_id) != namespaced_cow(row.target_id)
                && classify_item(row.target_id) == ItemClassification::KnownToOldClient
        })
        .map(|row| namespaced_spelling(row.source_id))
        .collect()
}

/// The substitute worklist: native ids absent from the 1.21.50
/// table with no row covering them (see `covered_absent_ids`
/// for what counts as covering), deduplicated and sorted by
/// namespaced id. This is the exact list still owed provenanced
/// targets -- derived from real table data, no target guessed
/// here. Bare and namespaced spellings of one id are the same
/// id (as in [`diff_native_ids_against_old_client`]); the
/// first-seen spelling is kept, but it must not decide the
/// order: sorting by the raw spelling put a bare
/// `copper_spear` before `minecraft:copper_chest`, while the
/// same two ids spelled the other way round sorted chest
/// first, so one owed set had two orders.
#[must_use]
pub fn uncovered_absent_items<'a>(
    native_ids: impl IntoIterator<Item = &'a str>,
    rows: &[RawItemRule],
) -> Vec<&'a str> {
    let covered = covered_absent_ids(rows);
    // Borrowed dedupe keys: the owed list borrows its inputs, so
    // materializing a `String` key per absent id (duplicates and
    // covered ids included) paid an allocation the output never
    // keeps. A namespaced spelling borrows into the set; only a
    // bare one allocates, for its `minecraft:` prefix, and that
    // owned key still compares equal to the borrowed namespaced
    // spelling of the same id.
    let mut seen: BTreeSet<Cow<'a, str>> = BTreeSet::new();
    let mut owed: Vec<&str> = native_ids
        .into_iter()
        .filter(|id| classify_item(id) == ItemClassification::AbsentNeedsSubstitute)
        .filter(|id| {
            let namespaced = namespaced_cow(*id);
            !covered.contains(&*namespaced) && seen.insert(namespaced)
        })
        .collect();
    // Sort by the namespaced id, not the kept first-seen
    // spelling (see the doc above). Cached keys: a namespaced
    // spelling borrows, only a bare one allocates its prefix,
    // and each key is built once instead of per comparison.
    owed.sort_by_cached_key(|id| namespaced_cow(*id));
    owed
}

// ---------------------------------------------------------------------
// Real registry diff
//
// The generated-diff half of the seed-row pipeline: given a real
// native item table (or just its id list) from the integrator,
// derive exactly which ids a 1.21.50 client lacks, which it has
// that native dropped, and which shared ids changed network value.
// Everything here is computed from its inputs plus the real
// `data/item_table.txt` above; no native registry exists in-tree
// yet, so none is embedded or invented here, and an `added` /
// absent id still owes a provenanced substitute row -- the diff
// names the work, it never picks a target.
// ---------------------------------------------------------------------

/// One parsed `data/item_table.txt`-shaped row
/// (`id,network_id,flag`). The numeric columns are carried
/// verbatim for diffing; their meaning stays owned by the root
/// crate's registry (`src/registry.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTableEntry {
    pub id: Identifier,
    pub network_id: i64,
    pub flag: i64,
}

/// Parse item-table text strictly: blank lines are skipped, every
/// other line must be exactly `id,network_id,flag` with a valid
/// namespaced id and two integers, or the whole parse is refused
/// with the 1-based line number -- a truncated/wrong file must not
/// quietly shrink a registry. Rows keep file order and duplicates
/// are preserved here (collapsing/refusing them is the caller's
/// stated policy: [`known_old_ids_from_item_table`] collapses,
/// [`diff_item_tables`] refuses).
pub fn parse_item_table_entries(
    text: &str,
) -> Result<Vec<ItemTableEntry>, ItemMappingError> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // The real table always carries the two numeric columns;
        // requiring exactly them catches a wrong-file feed early.
        // Split in place and parse each number once: collecting a
        // `Vec` of columns per line and re-parsing both numbers
        // after an `is_ok` probe paid an allocation plus two
        // parses per row of a ~1789-row table for the same verdict.
        let mut columns = line.split(',');
        let entry = (|| {
            let id = Identifier::parse_namespaced(columns.next()?.trim())?;
            let network_id = columns.next()?.trim().parse::<i64>().ok()?;
            let flag = columns.next()?.trim().parse::<i64>().ok()?;
            if columns.next().is_some() {
                return None;
            }
            Some(ItemTableEntry {
                id,
                network_id,
                flag,
            })
        })()
        .ok_or(ItemMappingError::MalformedItemTableLine(index + 1))?;
        out.push(entry);
    }
    Ok(out)
}

/// One shared id whose numeric column differs between two tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemTableValueChange {
    pub id: Identifier,
    pub old_value: i64,
    pub new_value: i64,
}

/// The exact difference between an old-client item table and a
/// native one, by id. Every list is sorted by id. `added` is the
/// substitute worklist (native ids the old client lacks);
/// `removed` ids need no row (nothing native sends them), but a
/// rename shows up as one `removed` plus one `added`, and only a
/// provenanced manual row may claim they are the same item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemRegistryDiff {
    /// In the native table, absent from the old table.
    pub added: Vec<Identifier>,
    /// In the old table, absent from the native table.
    pub removed: Vec<Identifier>,
    /// Shared ids whose `network_id` column changed.
    pub network_id_changed: Vec<ItemTableValueChange>,
    /// Shared ids whose `flag` column changed.
    pub flag_changed: Vec<ItemTableValueChange>,
    /// Ids present in both tables (changed or not).
    pub common_count: usize,
}

impl ItemRegistryDiff {
    /// Both tables carry the same ids with the same values.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.network_id_changed.is_empty()
            && self.flag_changed.is_empty()
    }
}

fn index_item_table(
    text: &str,
) -> Result<BTreeMap<Identifier, (i64, i64)>, ItemMappingError> {
    let mut indexed = BTreeMap::new();
    for entry in parse_item_table_entries(text)? {
        // One tree traversal per row, and the id moves into the
        // key instead of being cloned to also live in the value:
        // `contains_key` + `insert(entry.id.clone(), entry)` paid
        // two `log n` walks and an id clone for every one of a
        // ~1789-row table, twice per diff. The numeric columns
        // are all the diff reads from the value.
        match indexed.entry(entry.id) {
            Entry::Vacant(slot) => {
                slot.insert((entry.network_id, entry.flag));
            }
            Entry::Occupied(slot) => {
                return Err(ItemMappingError::DuplicateItemTableId(
                    slot.key().to_string().into_boxed_str(),
                ));
            }
        }
    }
    Ok(indexed)
}

/// Diff two real item tables (`old_text` = the old client's, e.g.
/// `data/item_table.txt`; `native_text` = the native version's
/// table in the same shape, supplied by the integrator -- none is
/// in-tree yet). A duplicate id in either table is refused rather
/// than guessed at. This generates the absence evidence for seed
/// rows; choosing each `added` id's substitute target remains a
/// provenanced decision audited by [`audit_seed_rules`].
pub fn diff_item_tables(
    old_text: &str,
    native_text: &str,
) -> Result<ItemRegistryDiff, ItemMappingError> {
    let old = index_item_table(old_text)?;
    let native = index_item_table(native_text)?;
    let mut diff = ItemRegistryDiff::default();
    for (id, &(native_network_id, native_flag)) in &native {
        match old.get(id) {
            None => diff.added.push(id.clone()),
            Some(&(old_network_id, old_flag)) => {
                diff.common_count += 1;
                if old_network_id != native_network_id {
                    diff.network_id_changed.push(ItemTableValueChange {
                        id: id.clone(),
                        old_value: old_network_id,
                        new_value: native_network_id,
                    });
                }
                if old_flag != native_flag {
                    diff.flag_changed.push(ItemTableValueChange {
                        id: id.clone(),
                        old_value: old_flag,
                        new_value: native_flag,
                    });
                }
            }
        }
    }
    diff.removed = old
        .keys()
        .filter(|id| !native.contains_key(*id))
        .cloned()
        .collect();
    Ok(diff)
}

/// A native id list diffed against the real 1.21.50 table (the
/// no-native-table-yet form of [`diff_item_tables`]). Ids are
/// normalized to namespaced spelling and deduplicated/sorted in
/// every bucket; foreign/invalid inputs keep their original
/// spelling so the integrator sees exactly what was fed in.
/// Nothing is dropped silently.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OldClientItemDiff {
    /// Native ids the 1.21.50 table already has: identity, no row.
    pub shared: Vec<String>,
    /// Native vanilla ids absent from 1.21.50 with no seed row:
    /// the exact substitute worklist still owed.
    pub absent_uncovered: Vec<String>,
    /// Native vanilla ids absent from 1.21.50 that a shippable
    /// seed row already covers (see `covered_absent_ids` for
    /// what counts; an unshippable row covers nothing).
    pub absent_covered: Vec<String>,
    /// Non-`minecraft:` ids: pack content this module cannot see,
    /// never auto-substituted.
    pub foreign: Vec<String>,
    /// Inputs that are not well-formed identifiers.
    pub invalid: Vec<String>,
    /// 1.21.50 ids the native list does not carry. Only
    /// meaningful when the native list is the complete native
    /// registry; for a partial list this is just "not asked
    /// about", while every other bucket stays exact either way.
    pub old_only: Vec<&'static str>,
}

impl OldClientItemDiff {
    /// Every absent native id already has a covering row.
    #[must_use]
    pub fn all_absent_covered(&self) -> bool {
        self.absent_uncovered.is_empty()
    }
}

/// Diff a caller-supplied native id list against the real
/// 1.21.50 table, splitting absent ids by whether `rows` covers
/// them. Bare and namespaced spellings of one id collapse.
#[must_use]
pub fn diff_native_ids_against_old_client<'a>(
    native_ids: impl IntoIterator<Item = &'a str>,
    rows: &[RawItemRule],
) -> OldClientItemDiff {
    // Only a covering row (see `covered_absent_ids`) moves an
    // absent id out of the owed worklist or makes
    // `all_absent_covered` true.
    let covered = covered_absent_ids(rows);
    let mut shared = BTreeSet::new();
    let mut absent_uncovered = BTreeSet::new();
    let mut absent_covered = BTreeSet::new();
    let mut foreign = BTreeSet::new();
    let mut invalid = BTreeSet::new();
    for id in native_ids {
        match classify_item(id) {
            ItemClassification::KnownToOldClient => {
                shared.insert(namespaced_spelling(id));
            }
            ItemClassification::AbsentNeedsSubstitute => {
                let namespaced = namespaced_spelling(id);
                if covered.contains(&namespaced) {
                    absent_covered.insert(namespaced);
                } else {
                    absent_uncovered.insert(namespaced);
                }
            }
            ItemClassification::ForeignNamespace => {
                foreign.insert(id.to_owned());
            }
            ItemClassification::Invalid => {
                invalid.insert(id.to_owned());
            }
        }
    }
    let old_only = old_client_item_ids()
        .iter()
        .copied()
        .filter(|id| !shared.contains(*id))
        .collect();
    OldClientItemDiff {
        shared: shared.into_iter().collect(),
        absent_uncovered: absent_uncovered.into_iter().collect(),
        absent_covered: absent_covered.into_iter().collect(),
        foreign: foreign.into_iter().collect(),
        invalid: invalid.into_iter().collect(),
        old_only,
    }
}

fn namespaced_spelling(id: &str) -> String {
    namespaced_cow(id).into_owned()
}

/// Parse the known-old item ids out of `data/item_table.txt`-shaped
/// text (`id,network_id,flag` per line; only the id column is read,
/// the numeric columns stay owned by the root crate's registry).
/// Blank lines are skipped; a line without a valid namespaced id
/// in the first column is refused with its line number rather than
/// silently dropped, so a truncated table cannot quietly shrink
/// the known-old set. Duplicate ids collapse, first-seen order is
/// preserved.
pub fn known_old_ids_from_item_table(
    text: &str,
) -> Result<Vec<Identifier>, ItemMappingError> {
    let mut seen: BTreeSet<Identifier> = BTreeSet::new();
    let mut out: Vec<Identifier> = Vec::new();
    for entry in parse_item_table_entries(text)? {
        if seen.insert(entry.id.clone()) {
            out.push(entry.id);
        }
    }
    Ok(out)
}

/// A validated downgrade table. Rules are indexed by source item
/// id; known-old ids are a sorted set for deterministic lookup.
#[derive(Clone, Debug, Default)]
pub struct ItemMappingTable {
    rules_by_id: BTreeMap<Identifier, Vec<ItemRule>>,
    known_old: BTreeSet<Identifier>,
    rule_count: usize,
}

impl ItemMappingTable {
    /// The empty table (seed state): every old-client item falls
    /// through to known-old data / the caller's fallback.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Build from the (currently empty) seed rules plus known-old
    /// ids the integrator parsed from the real 1.21.50 table.
    pub fn from_seed(known_old: &[Identifier]) -> Result<Self, ItemMappingError> {
        Self::build(SEED_ITEM_RULES, known_old)
    }

    /// The shipped table against the real 1.21.50 data: seed
    /// rows (audited first, so a synthetic/wrong row refuses to
    /// build) plus every id in `data/item_table.txt` as known-old.
    /// With the seed still empty, known items resolve as identity
    /// and absent newer items refuse loudly -- never an invented
    /// substitute. Prep only until an integrator wires a
    /// production item path through this (shared-caller lock).
    pub fn real_old_client_table() -> Result<Self, ItemMappingError> {
        let audit = audit_seed_rules(SEED_ITEM_RULES);
        if !audit.is_clean() {
            return Err(ItemMappingError::SeedAuditFailed(audit.problems.len()));
        }
        let known_old = known_old_ids_from_item_table(OLD_ITEM_TABLE_TXT)?;
        Self::build(SEED_ITEM_RULES, &known_old)
    }

    /// Validate raw data rows into a table. Refuses, rather than
    /// silently repairing: invalid ids, missing provenance, empty
    /// protocol ranges, kind/target mismatches, and ambiguous
    /// same-specificity overlaps.
    pub fn build(
        rules: &[RawItemRule],
        known_old: &[Identifier],
    ) -> Result<Self, ItemMappingError> {
        let mut table = Self::empty();
        table.known_old.extend(known_old.iter().cloned());
        for raw in rules {
            if raw.provenance.reference.trim().is_empty() {
                return Err(ItemMappingError::MissingProvenance);
            }
            if raw
                .applies_to
                .max_exclusive
                .is_some_and(|max| raw.applies_to.min >= max)
            {
                return Err(ItemMappingError::InvalidProtocolRange);
            }
            let rule = ItemRule {
                source_id: parse_id(raw.source_id)?,
                source_aux: raw.source_aux,
                target_id: parse_id(raw.target_id)?,
                target_aux: raw.target_aux,
                kind: raw.kind,
                applies_to: raw.applies_to,
                provenance: raw.provenance,
            };
            let kind_ok = kind_target_ok(
                rule.kind,
                rule.source_id == rule.target_id,
                rule.source_aux,
                rule.target_aux,
            );
            if !kind_ok {
                return Err(ItemMappingError::KindTargetMismatch);
            }
            let siblings = table
                .rules_by_id
                .entry(rule.source_id.clone())
                .or_default();
            // A narrower range deterministically wins in
            // `best_rule`, so only an overlap with no narrower
            // winner -- equal width, and for unbounded ranges an
            // equal start -- is ambiguous. Refusing every overlap
            // would make the narrower-range rule unreachable.
            if siblings.iter().any(|existing| {
                existing.specificity() == rule.specificity()
                    && ranges_overlap(existing.applies_to, rule.applies_to)
                    && existing.pattern_overlaps(&rule)
                    && range_width(existing.applies_to) == range_width(rule.applies_to)
                    && range_unbounded_min(existing.applies_to)
                        == range_unbounded_min(rule.applies_to)
            }) {
                return Err(ItemMappingError::AmbiguousRules);
            }
            siblings.push(rule);
            table.rule_count += 1;
        }
        Ok(table)
    }

    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.rule_count
    }

    #[must_use]
    pub fn known_old_count(&self) -> usize {
        self.known_old.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rule_count == 0 && self.known_old.is_empty()
    }

    /// Resolve one native item+aux for one client. See the module
    /// docs for the step order; `None` only under
    /// [`ItemFallbackPolicy::Refuse`] with no rule/known-old
    /// coverage. Callers on the native path should not consult
    /// this table at all (zero cost when no old client joins).
    #[must_use]
    pub fn resolve(
        &self,
        id: &Identifier,
        aux: u32,
        client: ClientProtocol,
        native: ClientProtocol,
        fallback: &ItemFallbackPolicy,
    ) -> Option<ItemResolution> {
        if client >= native {
            return Some(identity(id, aux, ItemResolutionKind::NativeIdentity));
        }
        if let Some(rule) = self.best_rule(id, aux, client) {
            return Some(ItemResolution {
                target_id: rule.target_id.clone(),
                target_aux: rule.target_aux.unwrap_or(aux),
                kind: ItemResolutionKind::Rule(rule.kind),
                provenance: Some(rule.provenance),
            });
        }
        if self.known_old.contains(id) {
            return Some(identity(id, aux, ItemResolutionKind::KnownOld));
        }
        match fallback {
            ItemFallbackPolicy::Refuse => None,
            ItemFallbackPolicy::Substitute { id, aux } => Some(ItemResolution {
                target_id: id.clone(),
                target_aux: *aux,
                kind: ItemResolutionKind::Fallback,
                provenance: None,
            }),
        }
    }

    /// Translate a whole stack for one client. The native stack is
    /// never mutated. Identity resolutions keep extra components;
    /// a lossy resolution clears them and reports
    /// `components_dropped` (native components on a substitute
    /// item would be meaningless or unparseable old-side). `None`
    /// mirrors [`Self::resolve`] refusal, plus (old clients only)
    /// an unparseable native item id. Lazy: a client at/above the
    /// native protocol gets the stack verbatim without parsing or
    /// rewriting its id -- translation exists only for a joining
    /// old client, so the native path must not refuse (or pay for)
    /// a mapping it never needs.
    #[must_use]
    pub fn resolve_stack(
        &self,
        stack: &ItemStack,
        client: ClientProtocol,
        native: ClientProtocol,
        fallback: &ItemFallbackPolicy,
    ) -> Option<MappedStack> {
        if client >= native {
            return Some(MappedStack {
                stack: stack.clone(),
                kind: ItemResolutionKind::NativeIdentity,
                components_dropped: false,
                provenance: None,
            });
        }
        let id = parse_id(&stack.item).ok()?;
        let resolution = self.resolve(&id, stack.damage, client, native, fallback)?;
        let lossy = resolution.kind.is_lossy();
        let components_dropped = lossy && stack.extra.is_some();
        let mut mapped = stack.clone();
        // Known-old / Exact / AuxUpdate keep the item itself, and
        // a namespaced stack spelling that parsed is already the
        // canonical target spelling: keep the cloned stack's
        // shared `Arc` instead of formatting the id into a fresh
        // `String` and copying it into a new `Arc` on the common
        // old-client path. A bare spelling still gains its
        // `minecraft:` prefix below, and a substitute/fallback
        // target is a different id, so both rewrite as before.
        if resolution.target_id != id || !stack.item.contains(':') {
            mapped.item = Arc::from(resolution.target_id.to_string().as_str());
        }
        mapped.damage = resolution.target_aux;
        if lossy {
            mapped.extra = None;
        }
        Some(MappedStack {
            stack: mapped,
            kind: resolution.kind,
            components_dropped,
            provenance: resolution.provenance,
        })
    }

    /// Resolve an inventory's distinct item+aux pairs once each,
    /// first-seen order preserved, refusals kept visible as `None`
    /// entries instead of being dropped.
    #[must_use]
    pub fn remap_palette(
        &self,
        items: &[(Identifier, u32)],
        client: ClientProtocol,
        native: ClientProtocol,
        fallback: &ItemFallbackPolicy,
    ) -> Vec<((Identifier, u32), Option<ItemResolution>)> {
        // Borrowed-key set for membership, output Vec for
        // first-seen order: scanning the output for every input
        // made a palette of n distinct pairs O(n^2) comparisons
        // (and re-walked every refusal already recorded), while
        // the set keeps dedupe at O(n log n) with no key clones.
        let mut seen: BTreeSet<(&Identifier, u32)> = BTreeSet::new();
        let mut palette: Vec<((Identifier, u32), Option<ItemResolution>)> = Vec::new();
        for (id, aux) in items {
            if seen.insert((id, *aux)) {
                let resolved = self.resolve(id, *aux, client, native, fallback);
                palette.push(((id.clone(), *aux), resolved));
            }
        }
        palette
    }

    fn best_rule(
        &self,
        id: &Identifier,
        aux: u32,
        client: ClientProtocol,
    ) -> Option<&ItemRule> {
        self.rules_by_id
            .get(id)?
            .iter()
            .filter(|rule| rule.applies_to.contains(client) && rule.matches(id, aux))
            .max_by_key(|rule| {
                (
                    rule.specificity(),
                    std::cmp::Reverse(range_width(rule.applies_to)),
                    range_unbounded_min(rule.applies_to),
                )
            })
    }
}

fn parse_id(text: &str) -> Result<Identifier, ItemMappingError> {
    // Vanilla/Horizon `Identifier.parse` defaults a bare path to
    // the `minecraft` namespace, and this module's classify/audit/
    // coverage views already read bare ids that way; rule and
    // stack ids must agree, or a bare row the audit calls valid
    // and the worklist calls covering would be refused here.
    // The namespaced gate still applies after defaulting, so
    // malformed paths stay refused.
    Identifier::parse_namespaced(&namespaced_cow(text))
        .ok_or_else(|| ItemMappingError::InvalidId(text.into()))
}

fn identity(id: &Identifier, aux: u32, kind: ItemResolutionKind) -> ItemResolution {
    ItemResolution {
        target_id: id.clone(),
        target_aux: aux,
        kind,
        provenance: None,
    }
}

fn ranges_overlap(a: ProtocolRange, b: ProtocolRange) -> bool {
    let a_end = a.max_exclusive.map_or(u64::MAX, |p| u64::from(p.get()));
    let b_end = b.max_exclusive.map_or(u64::MAX, |p| u64::from(p.get()));
    u64::from(a.min.get()) < b_end && u64::from(b.min.get()) < a_end
}

/// Width for tie-breaking: the narrower range is the more specific
/// statement about a client generation.
fn range_width(range: ProtocolRange) -> u64 {
    range
        .max_exclusive
        .map_or(u64::MAX, |max| u64::from(max.get() - range.min.get()))
}

/// Tie-break within equal width. Two unbounded ranges both have
/// width `u64::MAX`, but the one starting later is a strict subset
/// of the other, so it is decidably narrower and its `min` decides.
/// Bounded ranges report 0 here: equal-width bounded overlaps are
/// shifted, neither contains the other, and they stay ambiguous at
/// build time.
fn range_unbounded_min(range: ProtocolRange) -> u32 {
    if range.max_exclusive.is_none() {
        range.min.get()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic protocols/ids only: no real registry data, no real
    // protocol numbers (those are owned by src/config.rs).
    const OLD: ClientProtocol = ClientProtocol::new(100);
    const OLDER: ClientProtocol = ClientProtocol::new(50);
    const NATIVE: ClientProtocol = ClientProtocol::new(200);
    const SYNTH: Provenance = Provenance::new(Origin::SyntheticTest, "mv_item_mapping tests");

    fn id(text: &str) -> Identifier {
        Identifier::parse_namespaced(text).unwrap()
    }

    fn rule(
        source_id: &'static str,
        source_aux: Option<u32>,
        target_id: &'static str,
        target_aux: Option<u32>,
        kind: ItemMappingKind,
    ) -> RawItemRule {
        RawItemRule {
            source_id,
            source_aux,
            target_id,
            target_aux,
            kind,
            applies_to: ProtocolRange::below(NATIVE),
            provenance: SYNTH,
        }
    }

    #[test]
    fn seed_is_empty_and_refuses_unknown_by_default() {
        let table = ItemMappingTable::from_seed(&[]).unwrap();
        assert!(table.is_empty());
        assert_eq!(table.rule_count(), 0);
        // Old client, empty table, default policy: loud refusal.
        assert_eq!(
            table.resolve(
                &id("example:new_item"),
                0,
                OLD,
                NATIVE,
                &ItemFallbackPolicy::default()
            ),
            None
        );
        // Native client never needs the table.
        let resolved = table
            .resolve(
                &id("example:new_item"),
                3,
                NATIVE,
                NATIVE,
                &ItemFallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(resolved.kind, ItemResolutionKind::NativeIdentity);
        assert_eq!(resolved.target_aux, 3);
        assert!(!resolved.kind.is_lossy());
    }

    #[test]
    fn known_old_identity_and_fallback_substitute() {
        let known = known_old_ids_from_item_table(
            "example:old_item,405,0\nexample:other,-140,1\n\nexample:old_item,405,0\n",
        )
        .unwrap();
        assert_eq!(known.len(), 2, "duplicates collapse");
        let table = ItemMappingTable::from_seed(&known).unwrap();
        assert_eq!(table.known_old_count(), 2);
        let resolved = table
            .resolve(&id("example:old_item"), 7, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(resolved.kind, ItemResolutionKind::KnownOld);
        assert_eq!(resolved.target_aux, 7, "aux passes through untouched");
        // Unknown item + caller placeholder: lossy fallback, stated.
        let fallback = ItemFallbackPolicy::Substitute {
            id: id("example:placeholder"),
            aux: 0,
        };
        let resolved = table
            .resolve(&id("example:new_item"), 2, OLD, NATIVE, &fallback)
            .unwrap();
        assert_eq!(resolved.kind, ItemResolutionKind::Fallback);
        assert!(resolved.kind.is_lossy());
        assert_eq!(resolved.target_id, id("example:placeholder"));
    }

    #[test]
    fn item_table_parse_refuses_malformed_lines() {
        assert_eq!(
            known_old_ids_from_item_table("example:ok,1,0\nnot-an-id,2,0\n"),
            Err(ItemMappingError::MalformedItemTableLine(2))
        );
        assert_eq!(
            known_old_ids_from_item_table("example:ok,1\n"),
            Err(ItemMappingError::MalformedItemTableLine(1)),
            "missing numeric columns means the wrong file was fed"
        );
        assert_eq!(
            known_old_ids_from_item_table("example:ok,x,0\n"),
            Err(ItemMappingError::MalformedItemTableLine(1))
        );
        // Exactly three columns: a fourth (or a trailing comma's
        // empty fourth) is the wrong file, not a row to truncate.
        for text in ["example:ok,1,0,extra\n", "example:ok,1,0,\n"] {
            assert_eq!(
                parse_item_table_entries(text),
                Err(ItemMappingError::MalformedItemTableLine(1)),
                "{text:?}"
            );
        }
        // Spacing around columns and negative values keep parsing
        // to the stated numbers (single-pass parse must not change
        // what the probe-then-reparse form accepted).
        let entries = parse_item_table_entries(" example:ok , -140 , 1 \n").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, id("example:ok"));
        assert_eq!(entries[0].network_id, -140);
        assert_eq!(entries[0].flag, 1);
    }

    #[test]
    fn substitute_aux_update_and_exact_aux_precedence() {
        let table = ItemMappingTable::build(
            &[
                rule(
                    "example:new_item",
                    None,
                    "example:old_item",
                    Some(0),
                    ItemMappingKind::Substitute,
                ),
                rule(
                    "example:shared",
                    None,
                    "example:shared",
                    Some(0),
                    ItemMappingKind::AuxUpdate,
                ),
                rule(
                    "example:shared",
                    Some(9),
                    "example:shared",
                    Some(3),
                    ItemMappingKind::AuxUpdate,
                ),
            ],
            &[],
        )
        .unwrap();
        let sub = table
            .resolve(&id("example:new_item"), 5, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(sub.kind, ItemResolutionKind::Rule(ItemMappingKind::Substitute));
        assert_eq!(sub.target_id, id("example:old_item"));
        assert_eq!(sub.target_aux, 0, "substitute never inherits native aux");
        assert_eq!(sub.provenance, Some(SYNTH));
        // Exact-aux rule beats the any-aux clamp for aux 9 only.
        let exact = table
            .resolve(&id("example:shared"), 9, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(exact.target_aux, 3);
        let clamped = table
            .resolve(&id("example:shared"), 4, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(clamped.target_aux, 0);
    }

    #[test]
    fn narrower_protocol_range_wins_and_range_gates_rules() {
        let mut older_only = rule(
            "example:new_item",
            None,
            "example:older_item",
            Some(1),
            ItemMappingKind::Substitute,
        );
        older_only.applies_to = ProtocolRange::below(OLD);
        let table = ItemMappingTable::build(
            &[
                rule(
                    "example:new_item",
                    None,
                    "example:old_item",
                    Some(0),
                    ItemMappingKind::Substitute,
                ),
                older_only,
            ],
            &[],
        )
        .unwrap();
        let for_older = table
            .resolve(&id("example:new_item"), 0, OLDER, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(for_older.target_id, id("example:older_item"));
        let for_old = table
            .resolve(&id("example:new_item"), 0, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(for_old.target_id, id("example:old_item"));
    }

    #[test]
    fn unbounded_narrower_range_wins_regardless_of_row_order() {
        // Both ranges are unbounded (equal `u64::MAX` width), but
        // [OLD, ..) is a strict subset of [0, ..), so it must win
        // for OLD in either row order instead of the build
        // refusing the overlap or `max_by_key` keeping whichever
        // row came last.
        let mut wide = rule(
            "example:new_item",
            None,
            "example:old_item",
            Some(0),
            ItemMappingKind::Substitute,
        );
        wide.applies_to = ProtocolRange::new(ClientProtocol::new(0), None);
        let mut narrow = rule(
            "example:new_item",
            None,
            "example:older_item",
            Some(1),
            ItemMappingKind::Substitute,
        );
        narrow.applies_to = ProtocolRange::new(OLD, None);
        for rows in [[narrow, wide], [wide, narrow]] {
            let table = ItemMappingTable::build(&rows, &[]).unwrap();
            let for_old = table
                .resolve(&id("example:new_item"), 0, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
                .unwrap();
            assert_eq!(for_old.target_id, id("example:older_item"));
            let for_older = table
                .resolve(
                    &id("example:new_item"),
                    0,
                    OLDER,
                    NATIVE,
                    &ItemFallbackPolicy::Refuse,
                )
                .unwrap();
            assert_eq!(for_older.target_id, id("example:old_item"));
        }
        // Equal-width shifted bounded ranges have no narrower
        // winner and stay ambiguous.
        let mut shifted = wide;
        shifted.applies_to = ProtocolRange::new(OLDER, Some(ClientProtocol::new(150)));
        let mut bounded = narrow;
        bounded.applies_to = ProtocolRange::below(OLD);
        assert_eq!(
            ItemMappingTable::build(&[bounded, shifted], &[]).unwrap_err(),
            ItemMappingError::AmbiguousRules
        );
    }

    #[test]
    fn builder_refuses_bad_rows() {
        let base = rule(
            "example:new_item",
            None,
            "example:old_item",
            Some(0),
            ItemMappingKind::Substitute,
        );
        // Missing provenance.
        let mut row = base;
        row.provenance = Provenance::new(Origin::ManualDecision, "  ");
        assert_eq!(
            ItemMappingTable::build(&[row], &[]).unwrap_err(),
            ItemMappingError::MissingProvenance
        );
        // Invalid id.
        let mut row = base;
        row.source_id = "not namespaced";
        assert!(matches!(
            ItemMappingTable::build(&[row], &[]),
            Err(ItemMappingError::InvalidId(_))
        ));
        // Empty protocol range.
        let mut row = base;
        row.applies_to = ProtocolRange::new(OLD, Some(OLD));
        assert_eq!(
            ItemMappingTable::build(&[row], &[]).unwrap_err(),
            ItemMappingError::InvalidProtocolRange
        );
        // Substitute to self / without stated aux; AuxUpdate
        // changing the item; Exact changing aux.
        for row in [
            rule("example:a", None, "example:a", Some(0), ItemMappingKind::Substitute),
            rule("example:a", None, "example:b", None, ItemMappingKind::Substitute),
            rule("example:a", None, "example:b", Some(0), ItemMappingKind::AuxUpdate),
            rule("example:a", Some(1), "example:a", Some(2), ItemMappingKind::Exact),
            rule("example:a", Some(1), "example:a", Some(1), ItemMappingKind::AuxUpdate),
        ] {
            assert_eq!(
                ItemMappingTable::build(&[row], &[]).unwrap_err(),
                ItemMappingError::KindTargetMismatch,
                "{row:?}"
            );
        }
        // Ambiguous same-specificity overlap.
        assert_eq!(
            ItemMappingTable::build(&[base, base], &[]).unwrap_err(),
            ItemMappingError::AmbiguousRules
        );
    }

    #[test]
    fn bare_ids_default_to_minecraft_in_rules_and_stacks() {
        // Vanilla `Identifier.parse("shelf")` is `minecraft:shelf`;
        // classify/audit/coverage already read bare ids that way,
        // so build/resolve_stack must not refuse them as invalid.
        let table = ItemMappingTable::build(
            &[rule(
                "shelf",
                None,
                "chest",
                Some(0),
                ItemMappingKind::Substitute,
            )],
            &[id("minecraft:stone")],
        )
        .unwrap();
        let resolved = table
            .resolve(
                &id("minecraft:shelf"),
                0,
                OLD,
                NATIVE,
                &ItemFallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(resolved.target_id, id("minecraft:chest"));
        // A bare known-old stack id resolves as its namespaced
        // form instead of a loud refusal.
        let stack = ItemStack {
            item: Arc::from("stone"),
            count: 1,
            damage: 0,
            extra: None,
            stack_id: horizon_core::provenance::StackId::NONE,
        };
        let mapped = table
            .resolve_stack(&stack, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(mapped.kind, ItemResolutionKind::KnownOld);
        assert_eq!(&*mapped.stack.item, "minecraft:stone");
    }

    #[test]
    fn resolve_stack_preserves_count_and_reports_dropped_components() {
        let table = ItemMappingTable::build(
            &[rule(
                "example:new_item",
                None,
                "example:old_item",
                Some(0),
                ItemMappingKind::Substitute,
            )],
            &[id("example:known")],
        )
        .unwrap();
        let native = ItemStack {
            item: Arc::from("example:new_item"),
            count: 17,
            damage: 5,
            extra: Some(Arc::new(crate::item_data::StackData::default())),
            stack_id: horizon_core::provenance::StackId::NONE,
        };
        let mapped = table
            .resolve_stack(&native, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(&*mapped.stack.item, "example:old_item");
        assert_eq!(mapped.stack.count, 17);
        assert_eq!(mapped.stack.damage, 0);
        assert!(mapped.components_dropped);
        assert!(mapped.stack.extra.is_none());
        // Native stack untouched (no write-back of the lossy form).
        assert_eq!(&*native.item, "example:new_item");
        assert!(native.extra.is_some());
        // Known-old identity keeps components.
        let known = ItemStack {
            item: Arc::from("example:known"),
            ..native.clone()
        };
        let mapped = table
            .resolve_stack(&known, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(mapped.kind, ItemResolutionKind::KnownOld);
        assert!(!mapped.components_dropped);
        assert!(mapped.stack.extra.is_some());
        // Unparseable native id: loud refusal, no guessed identity.
        let bogus = ItemStack {
            item: Arc::from("not namespaced"),
            ..native
        };
        assert!(
            table
                .resolve_stack(&bogus, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
                .is_none()
        );
    }

    #[test]
    fn resolve_stack_native_client_is_lazy_verbatim() {
        // Lazy slice: no old client, no translation -- the native
        // stack passes through verbatim (bare id not parsed or
        // rewritten, damage/components kept), while the same stack
        // for an old client still refuses loudly instead of being
        // guessed at.
        let table = ItemMappingTable::empty();
        let native = ItemStack {
            item: Arc::from("new_item"),
            count: 3,
            damage: 5,
            extra: Some(Arc::new(crate::item_data::StackData::default())),
            stack_id: horizon_core::provenance::StackId::NONE,
        };
        let mapped = table
            .resolve_stack(&native, NATIVE, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(mapped.kind, ItemResolutionKind::NativeIdentity);
        assert_eq!(&*mapped.stack.item, "new_item");
        assert_eq!(mapped.stack.count, 3);
        assert_eq!(mapped.stack.damage, 5);
        assert!(!mapped.components_dropped);
        assert!(mapped.stack.extra.is_some());
        assert!(mapped.provenance.is_none());
        assert!(
            table
                .resolve_stack(&native, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
                .is_none(),
            "old client still gets the loud refusal"
        );
    }

    #[test]
    fn remap_palette_dedupes_and_keeps_refusals_visible() {
        let table = ItemMappingTable::from_seed(&[id("example:known")]).unwrap();
        let palette = table.remap_palette(
            &[
                (id("example:known"), 0),
                (id("example:unknown"), 1),
                (id("example:known"), 0),
                (id("example:known"), 2),
            ],
            OLD,
            NATIVE,
            &ItemFallbackPolicy::Refuse,
        );
        assert_eq!(palette.len(), 3);
        assert!(palette[0].1.is_some());
        assert!(palette[1].1.is_none(), "refusal stays visible");
        assert!(palette[2].1.is_some());
    }

    #[test]
    fn remap_palette_first_seen_order_survives_duplicate_heavy_input() {
        // Dedupe membership lives in a borrowed-key set now; the
        // output must stay first-seen order (not set order) and
        // resolve each distinct pair once, however many repeats
        // of earlier pairs trail the distinct ones.
        let table = ItemMappingTable::empty();
        let distinct: Vec<(Identifier, u32)> = (0..64)
            .map(|n| (id(&format!("example:item_{n}")), n % 3))
            .collect();
        let mut items = distinct.clone();
        items.extend(distinct.iter().rev().cloned());
        items.extend(distinct.iter().cloned());
        let palette = table.remap_palette(&items, OLD, NATIVE, &ItemFallbackPolicy::Refuse);
        let keys: Vec<&(Identifier, u32)> = palette.iter().map(|(key, _)| key).collect();
        let expected: Vec<&(Identifier, u32)> = distinct.iter().collect();
        assert_eq!(keys, expected);
        assert!(palette.iter().all(|(_, resolved)| resolved.is_none()));
    }

    #[test]
    fn resolve_stack_same_item_keeps_shared_item_arc() {
        // Known-old and AuxUpdate keep the item itself: a
        // namespaced stack spelling is already canonical, so the
        // mapped stack shares the native item `Arc` instead of a
        // freshly formatted copy. Damage/components still follow
        // the resolution (aux updated, lossy components dropped).
        let table = ItemMappingTable::build(
            &[rule(
                "example:shared",
                None,
                "example:shared",
                Some(0),
                ItemMappingKind::AuxUpdate,
            )],
            &[id("example:known")],
        )
        .unwrap();
        let known = ItemStack {
            item: Arc::from("example:known"),
            count: 2,
            damage: 7,
            extra: Some(Arc::new(crate::item_data::StackData::default())),
            stack_id: horizon_core::provenance::StackId::NONE,
        };
        let mapped = table
            .resolve_stack(&known, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(mapped.kind, ItemResolutionKind::KnownOld);
        assert!(Arc::ptr_eq(&known.item, &mapped.stack.item));
        assert_eq!(mapped.stack.damage, 7);
        assert!(mapped.stack.extra.is_some());

        let shared = ItemStack {
            item: Arc::from("example:shared"),
            damage: 5,
            ..known
        };
        let mapped = table
            .resolve_stack(&shared, OLD, NATIVE, &ItemFallbackPolicy::Refuse)
            .unwrap();
        assert_eq!(
            mapped.kind,
            ItemResolutionKind::Rule(ItemMappingKind::AuxUpdate)
        );
        assert!(Arc::ptr_eq(&shared.item, &mapped.stack.item));
        assert_eq!(mapped.stack.damage, 0);
        assert!(mapped.components_dropped);
        assert!(mapped.stack.extra.is_none());
    }

    // Real-data tests: ids below are checked against the actual
    // data/item_table.txt, not invented registry rows.
    #[test]
    fn old_table_is_the_real_1789_sorted_unique_ids() {
        let ids = old_client_item_ids();
        assert_eq!(ids.len(), 1789);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(ids.iter().all(|id| id.starts_with("minecraft:")));
        for known in ["stone", "diamond_sword", "mace", "pale_oak_log", "chest"] {
            assert!(old_client_knows_item(known), "{known}");
            assert!(old_client_knows_item(&format!("minecraft:{known}")));
            assert_eq!(
                classify_item(known),
                ItemClassification::KnownToOldClient
            );
        }
        // The embedded text parses through the strict parser too,
        // and both views agree on the count.
        assert_eq!(
            known_old_ids_from_item_table(OLD_ITEM_TABLE_TXT)
                .unwrap()
                .len(),
            ids.len()
        );
    }

    #[test]
    fn newer_items_are_absent_and_refuse_without_a_row() {
        for absent in ["copper_chest", "dried_ghast", "shelf", "copper_spear"] {
            assert!(!old_client_knows_item(absent), "{absent}");
            assert_eq!(
                classify_item(&format!("minecraft:{absent}")),
                ItemClassification::AbsentNeedsSubstitute
            );
        }
        assert_eq!(
            classify_item("velors:custom_item"),
            ItemClassification::ForeignNamespace
        );
        assert_eq!(classify_item("Minecraft:Stone"), ItemClassification::Invalid);
        assert_eq!(classify_item(""), ItemClassification::Invalid);
        // Shipped (empty-seed) table on real data: known identity,
        // absent newer item = loud refusal, native = identity.
        let table = ItemMappingTable::real_old_client_table().unwrap();
        assert_eq!(table.rule_count(), 0);
        assert_eq!(table.known_old_count(), 1789);
        let known = table
            .resolve(
                &id("minecraft:diamond_sword"),
                0,
                OLD,
                NATIVE,
                &ItemFallbackPolicy::Refuse,
            )
            .unwrap();
        assert_eq!(known.kind, ItemResolutionKind::KnownOld);
        assert_eq!(
            table.resolve(
                &id("minecraft:copper_chest"),
                0,
                OLD,
                NATIVE,
                &ItemFallbackPolicy::Refuse
            ),
            None,
            "no invented substitute for an absent item"
        );
        assert_eq!(
            table
                .resolve(
                    &id("minecraft:copper_chest"),
                    0,
                    NATIVE,
                    NATIVE,
                    &ItemFallbackPolicy::Refuse
                )
                .unwrap()
                .kind,
            ItemResolutionKind::NativeIdentity
        );
    }

    #[test]
    fn old_client_lookup_keeps_exact_spelling_semantics() {
        // Regression for the borrowed-spelling lookup: borrowing
        // an already-namespaced id (and searching the table
        // directly in `classify_item` instead of re-parsing via
        // `old_client_knows_item`) must not widen what counts as
        // known -- foreign, malformed, and whitespace-padded
        // spellings stay unknown, bare and namespaced spellings
        // of a real id stay known.
        for known in ["stone", "minecraft:stone"] {
            assert!(old_client_knows_item(known), "{known}");
            assert_eq!(
                classify_item(known),
                ItemClassification::KnownToOldClient,
                "{known}"
            );
        }
        for unknown in [
            "example:stone",
            "minecraft:stone:extra",
            ":stone",
            "minecraft:",
            "MINECRAFT:stone",
            " stone",
            "minecraft:stone ",
            "",
        ] {
            assert!(!old_client_knows_item(unknown), "{unknown:?}");
        }
        assert_eq!(
            classify_item("example:stone"),
            ItemClassification::ForeignNamespace
        );
        assert_eq!(
            classify_item("shelf"),
            ItemClassification::AbsentNeedsSubstitute
        );
        assert_eq!(classify_item("minecraft:"), ItemClassification::Invalid);
        assert_eq!(classify_item(":stone"), ItemClassification::Invalid);
    }

    #[test]
    fn audit_refuses_fabricated_or_wrong_seed_rows() {
        // Fixture provenance only; none of these rows ship.
        const FIXTURE: Provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let mut valid = rule(
            "minecraft:copper_chest",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        valid.provenance = FIXTURE;
        let mut synthetic = valid;
        synthetic.source_id = "minecraft:shelf";
        synthetic.provenance = SYNTH;
        let rows = [
            valid,
            // Any-aux substitute hiding a real old item.
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:stone",
                    None,
                    "minecraft:cobblestone",
                    Some(0),
                    ItemMappingKind::Substitute,
                )
            },
            // Target the old client does not have either.
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:dried_ghast",
                    None,
                    "minecraft:shelf",
                    Some(0),
                    ItemMappingKind::Substitute,
                )
            },
            // Exact for an item the old client lacks.
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:copper_spear",
                    None,
                    "minecraft:copper_spear",
                    None,
                    ItemMappingKind::Exact,
                )
            },
            synthetic,
        ];
        // cobblestone must really be old-known for row 1 to test
        // only SourceAlreadyKnown; pin that assumption.
        assert!(old_client_knows_item("minecraft:cobblestone"));
        let audit = audit_seed_rules(&rows);
        assert_eq!(audit.valid_rows, 1);
        assert_eq!(
            audit.problems,
            vec![
                (1, ItemRowProblem::SourceAlreadyKnown),
                (2, ItemRowProblem::TargetUnknownToOldClient),
                (3, ItemRowProblem::SourceUnknownToOldClient),
                // Exact target == absent source also flags target.
                (3, ItemRowProblem::TargetUnknownToOldClient),
                (4, ItemRowProblem::SyntheticProvenance),
            ]
        );
        assert!(audit_seed_rules(SEED_ITEM_RULES).is_clean());
    }

    #[test]
    fn audit_flags_any_aux_hidden_for_known_item_like_substitute() {
        // Fixture rows only; none ship. An any-aux `Hidden` row
        // for an item 1.21.50 already has removes that real item
        // at every aux, exactly what the any-aux `Substitute`
        // audit refusal exists to stop; it must not audit clean
        // just because the kind is `Hidden`. Scoping the row to
        // one (possibly new) aux, or hiding an item the old
        // client lacks, stays clean.
        const FIXTURE: Provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        assert!(old_client_knows_item("minecraft:cobblestone"));
        let rows = [
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:stone",
                    None,
                    "minecraft:cobblestone",
                    Some(0),
                    ItemMappingKind::Hidden,
                )
            },
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:stone",
                    Some(9),
                    "minecraft:cobblestone",
                    Some(0),
                    ItemMappingKind::Hidden,
                )
            },
            RawItemRule {
                provenance: FIXTURE,
                ..rule(
                    "minecraft:copper_chest",
                    None,
                    "minecraft:chest",
                    Some(0),
                    ItemMappingKind::Hidden,
                )
            },
        ];
        let audit = audit_seed_rules(&rows);
        assert_eq!(audit.valid_rows, 2);
        assert_eq!(
            audit.problems,
            vec![(0, ItemRowProblem::SourceAlreadyKnown)]
        );
        assert!(!audit.is_clean());
    }

    #[test]
    fn audit_flags_rows_the_builder_would_refuse() {
        // Fixture rows only; none ship. Each row below is
        // provenance-clean and table-clean (absent source, known
        // target), so the audit used to count it valid -- yet
        // `build` refuses every one: an empty protocol range
        // fires for no client, a Substitute/Hidden must state
        // the target aux and change the item, and Exact must
        // preserve aux. A clean audit must never promise a row
        // the builder then rejects.
        const FIXTURE: Provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let mut empty_range = rule(
            "minecraft:copper_chest",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        empty_range.applies_to = ProtocolRange::new(OLD, Some(OLD));
        let rows = [
            empty_range,
            // Substitute stating no target aux.
            rule(
                "minecraft:shelf",
                None,
                "minecraft:chest",
                None,
                ItemMappingKind::Substitute,
            ),
            // Exact-aux Substitute to the same (bare-spelled)
            // item: same item once namespaced, so no substitute.
            rule(
                "stone",
                Some(9),
                "minecraft:stone",
                Some(0),
                ItemMappingKind::Substitute,
            ),
            // Exact changing the aux it must preserve.
            rule(
                "minecraft:stone",
                Some(1),
                "minecraft:stone",
                Some(2),
                ItemMappingKind::Exact,
            ),
        ]
        .map(|row| RawItemRule {
            provenance: FIXTURE,
            ..row
        });
        // The builder really does refuse each row on its own.
        for row in rows {
            assert!(ItemMappingTable::build(&[row], &[]).is_err(), "{row:?}");
        }
        let audit = audit_seed_rules(&rows);
        assert_eq!(audit.valid_rows, 0);
        assert_eq!(
            audit.problems,
            vec![
                (0, ItemRowProblem::InvalidProtocolRange),
                (1, ItemRowProblem::KindTargetMismatch),
                (2, ItemRowProblem::KindTargetMismatch),
                (3, ItemRowProblem::KindTargetMismatch),
            ]
        );
        assert!(!audit.is_clean());
    }

    #[test]
    fn uncovered_absent_is_the_exact_owed_worklist() {
        let owed = uncovered_absent_items(
            [
                "minecraft:stone",
                "minecraft:shelf",
                "copper_chest",
                "minecraft:shelf",
                "velors:custom_item",
                "not valid",
            ],
            SEED_ITEM_RULES,
        );
        assert_eq!(owed, vec!["copper_chest", "minecraft:shelf"]);
    }

    #[test]
    fn uncovered_absent_order_ignores_bare_vs_namespaced_spelling() {
        // All three ids are really absent from the 1.21.50 table
        // (pinned above). The owed order is by namespaced id --
        // copper_chest < copper_spear < shelf -- whichever
        // spelling each input used; sorting by the raw spelling
        // put bare `copper_spear` ahead of
        // `minecraft:copper_chest` in the first list, so the
        // same owed set came back in two different orders.
        // First-seen spelling is still what each entry keeps.
        assert_eq!(
            uncovered_absent_items(
                ["copper_spear", "minecraft:copper_chest", "shelf"],
                SEED_ITEM_RULES,
            ),
            vec!["minecraft:copper_chest", "copper_spear", "shelf"]
        );
        assert_eq!(
            uncovered_absent_items(
                ["minecraft:shelf", "copper_chest", "minecraft:copper_spear"],
                SEED_ITEM_RULES,
            ),
            vec!["copper_chest", "minecraft:copper_spear", "minecraft:shelf"]
        );
    }

    #[test]
    fn uncovered_absent_borrowed_dedupe_keys_collapse_both_spellings() {
        // Regression for the borrowed (`Cow`) dedupe keys: an
        // owned key built from a bare spelling (`shelf` ->
        // `minecraft:shelf`) must still dedupe the borrowed
        // namespaced spelling of the same id, and vice versa,
        // however often either repeats. First-seen spelling is
        // kept and the order stays by namespaced id.
        assert_eq!(
            uncovered_absent_items(
                [
                    "shelf",
                    "minecraft:shelf",
                    "shelf",
                    "minecraft:copper_chest",
                    "copper_chest",
                    "minecraft:copper_chest",
                    "minecraft:shelf",
                ],
                SEED_ITEM_RULES,
            ),
            vec!["minecraft:copper_chest", "shelf"]
        );
    }

    #[test]
    fn exact_aux_row_does_not_cover_absent_item_worklist() {
        // Fixture rows only; none ship. An exact-aux substitute
        // covers one aux, so the absent id stays owed for its
        // other auxes in both worklist views.
        let exact_aux = rule(
            "minecraft:copper_chest",
            Some(9),
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        // Bare-spelled any-aux row covers the namespaced id, and
        // duplicate spellings of one owed id collapse to one entry.
        // Covering rows must be shippable, so this fixture carries
        // manual (non-synthetic) provenance; it still never ships.
        let mut bare_any_aux = rule(
            "shelf",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        bare_any_aux.provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let native = ["copper_chest", "minecraft:copper_chest", "minecraft:shelf"];
        assert_eq!(
            uncovered_absent_items(native, &[exact_aux, bare_any_aux]),
            vec!["copper_chest"]
        );
        let diff = diff_native_ids_against_old_client(native, &[exact_aux, bare_any_aux]);
        assert_eq!(diff.absent_uncovered, vec!["minecraft:copper_chest"]);
        assert_eq!(diff.absent_covered, vec!["minecraft:shelf"]);
        assert!(!diff.all_absent_covered());
    }

    #[test]
    fn invalid_covering_rows_do_not_shrink_absent_worklist() {
        // Fixture rows only; none ship. Each row is any-aux, so
        // the old coverage rule counted it, yet none gives a
        // 1.21.50 client a renderable item: Exact/AuxUpdate send
        // the absent id itself, the substitute target is absent
        // too, and the Hidden row states no target aux.
        let rows = [
            rule(
                "minecraft:copper_chest",
                None,
                "minecraft:copper_chest",
                None,
                ItemMappingKind::Exact,
            ),
            rule(
                "minecraft:shelf",
                None,
                "minecraft:shelf",
                Some(0),
                ItemMappingKind::AuxUpdate,
            ),
            rule(
                "minecraft:dried_ghast",
                None,
                "minecraft:shelf",
                Some(0),
                ItemMappingKind::Substitute,
            ),
            rule(
                "minecraft:copper_spear",
                None,
                "minecraft:chest",
                None,
                ItemMappingKind::Hidden,
            ),
        ];
        let native = [
            "minecraft:copper_chest",
            "minecraft:shelf",
            "minecraft:dried_ghast",
            "minecraft:copper_spear",
        ];
        assert_eq!(
            uncovered_absent_items(native, &rows),
            vec![
                "minecraft:copper_chest",
                "minecraft:copper_spear",
                "minecraft:dried_ghast",
                "minecraft:shelf",
            ]
        );
        let diff = diff_native_ids_against_old_client(native, &rows);
        assert!(diff.absent_covered.is_empty());
        assert_eq!(diff.absent_uncovered.len(), 4);
        assert!(!diff.all_absent_covered());
        // A well-formed, shippable Hidden row to a known target
        // does cover (manual provenance; fixture only).
        let mut hidden = rule(
            "minecraft:copper_chest",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Hidden,
        );
        hidden.provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let diff = diff_native_ids_against_old_client(native, &[hidden]);
        assert_eq!(diff.absent_covered, vec!["minecraft:copper_chest"]);
        assert_eq!(diff.absent_uncovered.len(), 3);
    }

    #[test]
    fn unshippable_covering_rows_do_not_shrink_absent_worklist() {
        // Fixture rows only; none ship. Each of the first three is
        // a structurally covering any-aux substitute to a known
        // target, yet none can land in a shipped table: synthetic
        // provenance (audit refuses it), missing provenance and an
        // empty protocol range (build refuses both). They must
        // cover nothing; only the shippable fourth row covers.
        const FIXTURE: Provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let synthetic = rule(
            "minecraft:copper_chest",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        let mut no_provenance = rule(
            "minecraft:shelf",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        no_provenance.provenance = Provenance::new(Origin::ManualDecision, "  ");
        let mut empty_range = rule(
            "minecraft:dried_ghast",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        empty_range.provenance = FIXTURE;
        empty_range.applies_to = ProtocolRange::new(OLD, Some(OLD));
        let mut shippable = rule(
            "minecraft:copper_spear",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        shippable.provenance = FIXTURE;
        let rows = [synthetic, no_provenance, empty_range, shippable];
        let native = [
            "minecraft:copper_chest",
            "minecraft:shelf",
            "minecraft:dried_ghast",
            "minecraft:copper_spear",
        ];
        assert_eq!(
            uncovered_absent_items(native, &rows),
            vec![
                "minecraft:copper_chest",
                "minecraft:dried_ghast",
                "minecraft:shelf",
            ]
        );
        let diff = diff_native_ids_against_old_client(native, &rows);
        assert_eq!(diff.absent_covered, vec!["minecraft:copper_spear"]);
        assert_eq!(diff.absent_uncovered.len(), 3);
        assert!(!diff.all_absent_covered());
    }

    // Registry-diff tests: synthetic `example:` tables for the
    // mechanics, the real data/item_table.txt for the pinned
    // self-diff. No native registry is invented.
    #[test]
    fn diff_item_tables_reports_added_removed_and_value_changes() {
        let old = "example:kept,1,0\nexample:renumbered,2,0\nexample:flagged,3,0\nexample:dropped,4,1\n";
        let native = "example:new_item,9,0\nexample:kept,1,0\nexample:renumbered,22,0\nexample:flagged,3,1\n";
        let diff = diff_item_tables(old, native).unwrap();
        assert_eq!(diff.added, vec![id("example:new_item")]);
        assert_eq!(diff.removed, vec![id("example:dropped")]);
        assert_eq!(
            diff.network_id_changed,
            vec![ItemTableValueChange {
                id: id("example:renumbered"),
                old_value: 2,
                new_value: 22,
            }]
        );
        assert_eq!(
            diff.flag_changed,
            vec![ItemTableValueChange {
                id: id("example:flagged"),
                old_value: 0,
                new_value: 1,
            }]
        );
        assert_eq!(diff.common_count, 3);
        assert!(!diff.is_empty());
        // A table diffed against itself is exactly empty.
        let same = diff_item_tables(old, old).unwrap();
        assert!(same.is_empty());
        assert_eq!(same.common_count, 4);
    }

    #[test]
    fn diff_item_tables_refuses_duplicates_and_malformed_rows() {
        assert_eq!(
            diff_item_tables("example:a,1,0\nexample:a,2,0\n", "example:a,1,0\n"),
            Err(ItemMappingError::DuplicateItemTableId(
                "example:a".into()
            ))
        );
        assert_eq!(
            diff_item_tables("example:a,1,0\n", "example:a,1\n"),
            Err(ItemMappingError::MalformedItemTableLine(1))
        );
        // The entry parser preserves order/duplicates; collapsing
        // stays known_old_ids_from_item_table's stated policy.
        let entries =
            parse_item_table_entries("example:b,-2,1\n\nexample:b,-2,1\n").unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].network_id, -2);
        assert_eq!(entries[0].flag, 1);
    }

    #[test]
    fn diff_item_tables_refuses_duplicate_in_native_table_too() {
        // Regression for the single-traversal `entry` indexing:
        // duplicate refusal must fire for the second (native)
        // table exactly as for the first, naming the duplicated
        // id, and a clean diff must still read both numeric
        // columns from the indexed values.
        assert_eq!(
            diff_item_tables(
                "example:a,1,0\n",
                "example:a,1,0\nexample:b,2,0\nexample:b,3,1\n",
            ),
            Err(ItemMappingError::DuplicateItemTableId(
                "example:b".into()
            ))
        );
        let diff = diff_item_tables("example:a,1,0\n", "example:a,2,1\n").unwrap();
        assert_eq!(diff.common_count, 1);
        assert_eq!(diff.network_id_changed[0].old_value, 1);
        assert_eq!(diff.network_id_changed[0].new_value, 2);
        assert_eq!(diff.flag_changed[0].old_value, 0);
        assert_eq!(diff.flag_changed[0].new_value, 1);
    }

    #[test]
    fn real_old_table_self_diff_is_empty_at_1789() {
        let entries = parse_item_table_entries(OLD_ITEM_TABLE_TXT).unwrap();
        assert_eq!(entries.len(), 1789);
        // First row as stored in the real file.
        assert_eq!(entries[0].id, id("minecraft:acacia_boat"));
        assert_eq!(entries[0].network_id, 405);
        assert_eq!(entries[0].flag, 0);
        let diff = diff_item_tables(OLD_ITEM_TABLE_TXT, OLD_ITEM_TABLE_TXT).unwrap();
        assert!(diff.is_empty());
        assert_eq!(diff.common_count, 1789);
    }

    #[test]
    fn diff_native_ids_against_real_old_client_buckets_everything() {
        let native = [
            "stone",
            "minecraft:stone",
            "minecraft:copper_chest",
            "shelf",
            "velors:custom_item",
            "not valid",
        ];
        let diff = diff_native_ids_against_old_client(native, SEED_ITEM_RULES);
        assert_eq!(diff.shared, vec!["minecraft:stone"]);
        assert_eq!(
            diff.absent_uncovered,
            vec!["minecraft:copper_chest", "minecraft:shelf"],
            "normalized, deduplicated, sorted worklist"
        );
        assert!(diff.absent_covered.is_empty());
        assert!(!diff.all_absent_covered());
        assert_eq!(diff.foreign, vec!["velors:custom_item"]);
        assert_eq!(diff.invalid, vec!["not valid"]);
        // Partial native list: old_only is everything not asked
        // about (1789 - 1 shared), stone excluded, sorted.
        assert_eq!(diff.old_only.len(), 1788);
        assert!(!diff.old_only.contains(&"minecraft:stone"));
        assert!(diff.old_only.contains(&"minecraft:diamond_sword"));
        assert!(diff.old_only.windows(2).all(|pair| pair[0] < pair[1]));

        // A covering row (fixture only, never shipped) moves its
        // id from the owed worklist to covered; the rest stays owed.
        let mut covering = rule(
            "minecraft:copper_chest",
            None,
            "minecraft:chest",
            Some(0),
            ItemMappingKind::Substitute,
        );
        covering.provenance = Provenance::new(
            Origin::ManualDecision,
            "mv_item_mapping test fixture (not shipped)",
        );
        let diff = diff_native_ids_against_old_client(native, &[covering]);
        assert_eq!(diff.absent_covered, vec!["minecraft:copper_chest"]);
        assert_eq!(diff.absent_uncovered, vec!["minecraft:shelf"]);
    }
}
