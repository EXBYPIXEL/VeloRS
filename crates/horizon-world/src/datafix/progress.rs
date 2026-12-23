//! `net.minecraft.util.worldupdate.UpgradeProgress`: what a world upgrade has
//! done so far, read by `FileFixerProgressScreen` while another thread works.
//!
//! Bedrock harmonization: velors has no Java file-fixer screen and its
//! startup refuses a native Horizon world instead of upgrading it in place
//! (`world_storage::require_bedrock_world`), so this state is not wired to a
//! synthetic Bedrock caller. The boundary below is the plain snapshot a
//! Bedrock log/plugin/CLI consumer reads when an offline upgrade is run,
//! with Bedrock's numeric dimension ids mapped to Horizon's dimension ids
//! (delegated to `horizon_core::dimension::Dimension`). Progress fractions are
//! sanitized at this boundary: a zero-file dimension/type must report 0,
//! never the NaN/infinity a raw done/total division would store.
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};

/// `UpgradeProgress.FileFixStats`.
#[derive(Debug, Default)]
pub struct FileFixStats {
    finished_operations: AtomicI32,
    total_operations: AtomicI32,
}

impl FileFixStats {
    pub fn finished_operations(&self) -> i32 {
        self.finished_operations.load(Ordering::Relaxed)
    }
    pub fn total_operations(&self) -> i32 {
        self.total_operations.load(Ordering::Relaxed)
    }
    pub fn reset(&self) {
        self.finished_operations.store(0, Ordering::Relaxed);
        self.total_operations.store(0, Ordering::Relaxed);
    }
    /// `getProgress`: finished over total, 0 without operations, in 0..=1.
    pub fn progress(&self) -> f32 {
        if self.total_operations() <= 0 {
            0.0
        } else {
            sanitize_progress(
                self.finished_operations() as f32 / self.total_operations() as f32,
            )
        }
    }
}

/// `UpgradeProgress.Type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeType {
    Files,
    LegacyStructures,
    Regions,
}

impl UpgradeType {
    /// `getSerializedName`.
    pub fn serialized_name(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::LegacyStructures => "legacy_structures",
            Self::Regions => "regions",
        }
    }
    /// The key of `label()`: `upgradeWorld.progress.type.` + the serialized name.
    pub fn label_key(self) -> String {
        format!("upgradeWorld.progress.type.{}", self.serialized_name())
    }
    fn code(self) -> u8 {
        match self {
            Self::Files => 1,
            Self::LegacyStructures => 2,
            Self::Regions => 3,
        }
    }
    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Files),
            2 => Some(Self::LegacyStructures),
            3 => Some(Self::Regions),
            _ => None,
        }
    }
}

/// `UpgradeProgress`, as far as the file fixer's screen reads it.
#[derive(Debug, Default)]
pub struct UpgradeProgress {
    total: FileFixStats,
    of_type: FileFixStats,
    running_fixer: FileFixStats,
    canceled: AtomicBool,
    /// `UpgradeProgress.type`: 0 for none.
    ty: AtomicU8,
    /// The upgrade runs the file fixers (`requiresFileFixing`), which is what
    /// opens `FileFixerProgressScreen` (`WorldOpenFlows.upgradeAndOpenWorld`).
    file_fixing: AtomicBool,
    // What `WorldUpgrader` (Optimize World) adds.
    finished: AtomicBool,
    total_progress: AtomicU32,
    total_chunks: AtomicI32,
    converted: AtomicI32,
    skipped: AtomicI32,
    /// `progressMap`: the dimension's id to its progress.
    dimension_progress: Mutex<HashMap<String, f32>>,
    status: AtomicU8,
    /// `dataFixType`: 0 for none.
    data_fix_type: AtomicU8,
}

/// `UpgradeProgress.Status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeStatus {
    Counting,
    Failed,
    Finished,
    Upgrading,
}

impl UpgradeStatus {
    fn code(self) -> u8 {
        match self {
            Self::Counting => 0,
            Self::Failed => 1,
            Self::Finished => 2,
            Self::Upgrading => 3,
        }
    }
    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Failed,
            2 => Self::Finished,
            3 => Self::Upgrading,
            _ => Self::Counting,
        }
    }
}

/// The `DataFixTypes` a `WorldUpgrader` run goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeDataFixType {
    Chunk,
    EntityChunk,
    PoiChunk,
}

impl UpgradeDataFixType {
    fn code(self) -> u8 {
        match self {
            Self::Chunk => 1,
            Self::EntityChunk => 2,
            Self::PoiChunk => 3,
        }
    }
    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Chunk),
            2 => Some(Self::EntityChunk),
            3 => Some(Self::PoiChunk),
            _ => None,
        }
    }
}

/// Add a count of operations/chunks. Callers feed these counters
/// `len() as i32` casts, so a wrapped or otherwise negative count must
/// not drive a total negative (progress then reads 0 forever and the
/// snapshot reports negative operations), and a huge count must
/// saturate instead of overflowing `fetch_add` (a debug panic, a
/// release wrap back through zero).
fn add_count(counter: &AtomicI32, additional: i32) {
    let additional = additional.max(0);
    let _ = counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        Some(current.saturating_add(additional))
    });
}

/// A progress fraction as a Bedrock consumer may display it: finite and
/// in `0..=1`. Non-finite input (the zero-total division) reads as 0.
fn sanitize_progress(progress: f32) -> f32 {
    if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Horizon's dimension id for a Bedrock dimension id
/// (0 overworld, 1 nether, 2 end); anything else has no Horizon dimension.
/// Delegated to `horizon_core::dimension::Dimension`, the single owner
/// of the Bedrock id / level-id table.
pub fn bedrock_dimension_name(dimension: i32) -> Option<&'static str> {
    horizon_core::dimension::Dimension::from_bedrock_id(dimension)
        .map(horizon_core::dimension::Dimension::id)
}

/// The Bedrock dimension id of a Horizon dimension id, the inverse of
/// [`bedrock_dimension_name`]. A datapack dimension has no Bedrock id.
/// Strict full level ids only, as before: matched against
/// `Dimension::VANILLA`'s ids, never the Bedrock command aliases
/// (`nether`/`end`/bare paths) `Dimension::from_bedrock_name` accepts.
pub fn bedrock_dimension_id(dimension: &str) -> Option<i32> {
    horizon_core::dimension::Dimension::VANILLA
        .into_iter()
        .find(|level| level.id() == dimension)
        .and_then(horizon_core::dimension::Dimension::bedrock_id)
}

/// Plain-data snapshot of [`UpgradeProgress`] for a Bedrock consumer
/// (server log, plugin event, offline CLI): every fraction sanitized,
/// dimension progress indexed by Bedrock dimension id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockUpgradeProgress {
    pub status: UpgradeStatus,
    pub data_fix_type: Option<UpgradeDataFixType>,
    pub upgrade_type: Option<UpgradeType>,
    pub canceled: bool,
    pub finished: bool,
    pub file_fixing: bool,
    pub total_progress: f32,
    pub total_operations: i32,
    pub finished_operations: i32,
    pub type_total_operations: i32,
    pub type_finished_operations: i32,
    pub running_total_operations: i32,
    pub running_finished_operations: i32,
    pub total_chunks: i32,
    pub converted: i32,
    pub skipped: i32,
    /// Indexed by Bedrock dimension id: overworld, nether, end.
    pub dimension_progress: [f32; 3],
}

impl UpgradeProgress {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn total_file_fix_stats(&self) -> &FileFixStats {
        &self.total
    }
    pub fn type_file_fix_stats(&self) -> &FileFixStats {
        &self.of_type
    }
    pub fn running_file_fixer_stats(&self) -> &FileFixStats {
        &self.running_fixer
    }
    pub fn add_total_file_fix_operations(&self, additional: i32) {
        add_count(&self.total.total_operations, additional);
        add_count(&self.of_type.total_operations, additional);
    }
    pub fn increment_finished_operations(&self) {
        self.increment_finished_operations_by(1);
    }
    pub fn increment_finished_operations_by(&self, count: i32) {
        add_count(&self.total.finished_operations, count);
        add_count(&self.of_type.finished_operations, count);
    }
    pub fn set_canceled(&self) {
        self.canceled.store(true, Ordering::Relaxed);
    }
    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Relaxed)
    }
    /// `setType`: the type's own stats start over.
    pub fn set_type(&self, ty: UpgradeType) {
        self.ty.store(ty.code(), Ordering::Relaxed);
        self.of_type.reset();
    }
    pub fn upgrade_type(&self) -> Option<UpgradeType> {
        UpgradeType::from_code(self.ty.load(Ordering::Relaxed))
    }
    pub fn set_applicable_fixer_amount(&self, amount: i32) {
        // A new file-fixing pass starts its running-fixer count over:
        // keeping a previous pass's finished count would report the
        // running fixer complete before its first fixer ran.
        self.running_fixer.reset();
        self.running_fixer
            .total_operations
            .store(amount.max(0), Ordering::Relaxed);
    }
    pub fn increment_running_file_fixer(&self) {
        add_count(&self.running_fixer.finished_operations, 1);
    }
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Relaxed)
    }
    pub fn set_finished(&self, finished: bool) {
        self.finished.store(finished, Ordering::Relaxed);
    }
    pub fn total_progress(&self) -> f32 {
        f32::from_bits(self.total_progress.load(Ordering::Relaxed))
    }
    pub fn set_total_progress(&self, progress: f32) {
        self.total_progress
            .store(sanitize_progress(progress).to_bits(), Ordering::Relaxed);
    }
    pub fn total_chunks(&self) -> i32 {
        self.total_chunks.load(Ordering::Relaxed)
    }
    pub fn add_total_chunks(&self, additional: i32) {
        add_count(&self.total_chunks, additional);
    }
    pub fn converted(&self) -> i32 {
        self.converted.load(Ordering::Relaxed)
    }
    pub fn increment_converted(&self) {
        add_count(&self.converted, 1);
    }
    pub fn skipped(&self) -> i32 {
        self.skipped.load(Ordering::Relaxed)
    }
    pub fn increment_skipped(&self) {
        add_count(&self.skipped, 1);
    }
    pub fn set_dimension_progress(&self, dimension: &str, progress: f32) {
        if let Ok(mut map) = self.dimension_progress.lock() {
            map.insert(dimension.to_owned(), sanitize_progress(progress));
        }
    }
    /// [`set_dimension_progress`](Self::set_dimension_progress) by Bedrock
    /// dimension id; an id with no Horizon dimension reports `false` and
    /// records nothing rather than guessing the overworld.
    pub fn set_bedrock_dimension_progress(&self, dimension: i32, progress: f32) -> bool {
        match bedrock_dimension_name(dimension) {
            Some(name) => {
                self.set_dimension_progress(name, progress);
                true
            }
            None => false,
        }
    }
    /// [`dimension_progress`](Self::dimension_progress) by Bedrock
    /// dimension id; `None` for an id with no Horizon dimension.
    pub fn bedrock_dimension_progress(&self, dimension: i32) -> Option<f32> {
        bedrock_dimension_name(dimension).map(|name| self.dimension_progress(name))
    }
    /// `getDimensionProgress`: 0 for a dimension nothing was reported for.
    pub fn dimension_progress(&self, dimension: &str) -> f32 {
        self.dimension_progress
            .lock()
            .ok()
            .and_then(|map| map.get(dimension).copied())
            .map_or(0.0, sanitize_progress)
    }
    pub fn status(&self) -> UpgradeStatus {
        UpgradeStatus::from_code(self.status.load(Ordering::Relaxed))
    }
    pub fn set_status(&self, status: UpgradeStatus) {
        self.status.store(status.code(), Ordering::Relaxed);
    }
    pub fn data_fix_type(&self) -> Option<UpgradeDataFixType> {
        UpgradeDataFixType::from_code(self.data_fix_type.load(Ordering::Relaxed))
    }
    /// `reset(DataFixTypes)`: the counts of the next data type start over.
    pub fn reset(&self, data_fix_type: UpgradeDataFixType) {
        self.total.reset();
        self.of_type.reset();
        self.running_fixer.reset();
        self.finished.store(false, Ordering::Relaxed);
        self.total_chunks.store(0, Ordering::Relaxed);
        self.converted.store(0, Ordering::Relaxed);
        self.skipped.store(0, Ordering::Relaxed);
        // The next data type starts from no progress anywhere: a stale
        // per-dimension/total fraction or a previous type's Finished
        // status would otherwise show while this type is still counting
        // (or forever, when it has no files at all).
        self.total_progress.store(0.0f32.to_bits(), Ordering::Relaxed);
        if let Ok(mut map) = self.dimension_progress.lock() {
            map.clear();
        }
        self.set_status(UpgradeStatus::Counting);
        self.data_fix_type
            .store(data_fix_type.code(), Ordering::Relaxed);
    }
    /// The plain-data Bedrock snapshot of this progress.
    pub fn bedrock_snapshot(&self) -> BedrockUpgradeProgress {
        BedrockUpgradeProgress {
            status: self.status(),
            data_fix_type: self.data_fix_type(),
            upgrade_type: self.upgrade_type(),
            canceled: self.is_canceled(),
            finished: self.is_finished(),
            file_fixing: self.is_file_fixing(),
            total_progress: sanitize_progress(self.total_progress()),
            total_operations: self.total.total_operations(),
            finished_operations: self.total.finished_operations(),
            type_total_operations: self.of_type.total_operations(),
            type_finished_operations: self.of_type.finished_operations(),
            running_total_operations: self.running_fixer.total_operations(),
            running_finished_operations: self.running_fixer.finished_operations(),
            total_chunks: self.total_chunks(),
            converted: self.converted(),
            skipped: self.skipped(),
            dimension_progress: [
                self.bedrock_dimension_progress(0).unwrap_or(0.0),
                self.bedrock_dimension_progress(1).unwrap_or(0.0),
                self.bedrock_dimension_progress(2).unwrap_or(0.0),
            ],
        }
    }
    pub fn set_file_fixing(&self) {
        self.file_fixing.store(true, Ordering::Relaxed);
    }
    pub fn is_file_fixing(&self) -> bool {
        self.file_fixing.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_follow_the_operations_and_the_type_starts_over() {
        let p = UpgradeProgress::new();
        assert_eq!(p.total_file_fix_stats().progress(), 0.0);
        p.set_type(UpgradeType::Files);
        p.add_total_file_fix_operations(4);
        p.increment_finished_operations();
        assert_eq!(p.total_file_fix_stats().progress(), 0.25);
        p.set_type(UpgradeType::Regions);
        assert_eq!(p.type_file_fix_stats().total_operations(), 0);
        assert_eq!(p.total_file_fix_stats().total_operations(), 4);
        p.increment_finished_operations_by(9);
        assert_eq!(p.type_file_fix_stats().progress(), 0.0);
        assert_eq!(p.total_file_fix_stats().progress(), 1.0);
        assert_eq!(
            p.upgrade_type().unwrap().label_key(),
            "upgradeWorld.progress.type.regions"
        );
    }

    #[test]
    fn bedrock_dimensions_and_snapshot_are_sanitized() {
        assert_eq!(bedrock_dimension_name(0), Some("minecraft:overworld"));
        assert_eq!(bedrock_dimension_name(1), Some("minecraft:the_nether"));
        assert_eq!(bedrock_dimension_name(2), Some("minecraft:the_end"));
        assert_eq!(bedrock_dimension_name(3), None);
        assert_eq!(bedrock_dimension_id("minecraft:the_nether"), Some(1));
        assert_eq!(bedrock_dimension_id("mod:sky"), None);

        let p = UpgradeProgress::new();
        assert!(p.set_bedrock_dimension_progress(1, 0.5));
        assert!(!p.set_bedrock_dimension_progress(7, 0.5));
        assert_eq!(p.bedrock_dimension_progress(1), Some(0.5));
        assert_eq!(p.bedrock_dimension_progress(7), None);
        // The zero-total division a zero-file type would store.
        p.set_total_progress(f32::NAN);
        p.set_dimension_progress("minecraft:overworld", f32::INFINITY);
        p.set_bedrock_dimension_progress(2, 1.5);
        let snap = p.bedrock_snapshot();
        assert_eq!(snap.total_progress, 0.0);
        assert_eq!(snap.dimension_progress, [0.0, 0.5, 1.0]);
    }

    #[test]
    fn reset_clears_the_previous_types_progress() {
        let p = UpgradeProgress::new();
        p.set_type(UpgradeType::Regions);
        p.add_total_file_fix_operations(2);
        p.increment_finished_operations_by(2);
        p.set_total_progress(1.0);
        p.set_bedrock_dimension_progress(0, 1.0);
        p.set_status(UpgradeStatus::Finished);
        p.set_applicable_fixer_amount(3);
        p.increment_running_file_fixer();
        p.set_finished(true);
        p.reset(UpgradeDataFixType::Chunk);
        let snap = p.bedrock_snapshot();
        assert_eq!(snap.status, UpgradeStatus::Counting);
        assert_eq!(snap.data_fix_type, Some(UpgradeDataFixType::Chunk));
        assert_eq!(snap.total_progress, 0.0);
        assert_eq!(snap.dimension_progress, [0.0, 0.0, 0.0]);
        assert_eq!(snap.total_operations, 0);
        assert_eq!(snap.running_total_operations, 0);
        assert_eq!(snap.running_finished_operations, 0);
        assert!(!snap.finished);
        // A second file-fixing pass likewise restarts the running count
        // instead of inheriting the previous pass's finished fixers.
        p.set_applicable_fixer_amount(2);
        p.increment_running_file_fixer();
        p.increment_running_file_fixer();
        p.set_applicable_fixer_amount(2);
        let snap = p.bedrock_snapshot();
        assert_eq!(snap.running_total_operations, 2);
        assert_eq!(snap.running_finished_operations, 0);
    }

    #[test]
    fn counts_never_go_negative_or_wrap() {
        let p = UpgradeProgress::new();
        // A wrapped `len() as i32` count must not drive a total
        // negative: progress would read 0 however much then finished,
        // and the snapshot would report negative operations.
        p.add_total_file_fix_operations(-3);
        p.increment_finished_operations_by(-1);
        p.set_applicable_fixer_amount(-2);
        p.add_total_chunks(-4);
        let snap = p.bedrock_snapshot();
        assert_eq!(snap.total_operations, 0);
        assert_eq!(snap.type_total_operations, 0);
        assert_eq!(snap.finished_operations, 0);
        assert_eq!(snap.running_total_operations, 0);
        assert_eq!(snap.total_chunks, 0);
        // Nor may a huge count overflow: it saturates at i32::MAX
        // instead of panicking (debug) or wrapping negative (release).
        p.add_total_file_fix_operations(i32::MAX);
        p.add_total_file_fix_operations(1);
        p.increment_finished_operations_by(i32::MAX);
        p.increment_finished_operations();
        let snap = p.bedrock_snapshot();
        assert_eq!(snap.total_operations, i32::MAX);
        assert_eq!(snap.type_total_operations, i32::MAX);
        assert_eq!(snap.finished_operations, i32::MAX);
        assert_eq!(p.total_file_fix_stats().progress(), 1.0);
    }
}
