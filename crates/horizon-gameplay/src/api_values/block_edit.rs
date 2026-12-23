//! Cold, all-or-nothing preparation of typed bulk edit values.
//!
//! Bedrock status: NOT live. `mod block_edit;` is private in
//! `api_values.rs` with no re-export, and grep of the live tree
//! (`crates/` + `src/`, excluding docs/snapshots) finds no caller of
//! `prepare`, `compile_filter`, `column_palette`, or
//! `PreparedBlockEdit` outside this file, so nothing here affects
//! Bedrock output today and nothing is phone-proven. The surface is
//! `pub(super)` for the parent `api_values` boundary; wiring a real
//! production caller (a mod bulk-edit dispatch that consumes
//! `PreparedBlockEdit`/`column_palette`) is integrator-owned shared
//! caller work outside this file. No duplicate predicate algorithm
//! exists here: filters compile into horizon-command's `BlockInput`
//! matcher. (`src/persistence.rs`'s `BlockEdit` is an unrelated
//! save-format record, not a duplicate of this conversion.)
use super::{TryIntoApi, TryIntoEngine, block_metadata_table};
use horizon_command::args::BlockInput;
use horizon_world::registry::BlockStateId;
use mod_api::BlockMetadata;

// Awaiting integrator wiring (see header); allow until a caller lands.
#[allow(dead_code)]
pub(super) struct PreparedBlockEdit {
    pub(super) palette: Vec<u32>,
    pub(super) filters: Vec<BlockInput>,
}

/// Resolve every palette state and compile every filter before a world mutation is possible.
///
/// Every run's palette/filter indices are checked first: a run naming
/// an entry that does not exist would otherwise only fail (or panic)
/// partway through applying the edit, after earlier runs had already
/// mutated the world, breaking the all-or-nothing preparation contract.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn prepare(edit: &mod_api::BlockEdit) -> Result<PreparedBlockEdit, String> {
    if edit.filters.len() > 65_536 {
        return Err("more than 65536 filters".into());
    }
    validate_runs(edit)?;
    let palette = edit
        .palette
        .iter()
        .enumerate()
        .map(|(index, state)| {
            let state: BlockStateId = state
                .try_into_engine(&())
                .map_err(|error| format!("palette entry {index}: {error:?}"))?;
            Ok(state.0)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let filters = edit
        .filters
        .iter()
        .enumerate()
        .map(|(index, predicate)| {
            compile_filter(predicate).map_err(|error| format!("filter {index}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PreparedBlockEdit { palette, filters })
}

/// Refuse any run whose `block`/`only` index names no palette/filter entry.
fn validate_runs(edit: &mod_api::BlockEdit) -> Result<(), String> {
    for (index, run) in edit.runs.iter().enumerate() {
        if u64::from(run.block) >= edit.palette.len() as u64 {
            return Err(format!(
                "run {index}: palette entry {} does not exist ({} entries)",
                run.block,
                edit.palette.len()
            ));
        }
        if let Some(only) = run.only
            && u64::from(only) >= edit.filters.len() as u64
        {
            return Err(format!(
                "run {index}: filter {only} does not exist ({} filters)",
                edit.filters.len()
            ));
        }
    }
    Ok(())
}

/// Compile into the existing command matcher; do not create a second predicate algorithm.
fn compile_filter(predicate: &mod_api::StatePredicate) -> Result<BlockInput, String> {
    let metadata = block_metadata_table().map_err(|error| format!("block metadata: {error:?}"))?;
    mod_api::__private::validate_state_predicate(metadata, predicate)
        .map_err(|error| format!("predicate: {error:?}"))?;
    let record = mod_api::StatePredicateRecord::from(predicate);
    let (id, tag) = match record.target {
        mod_api::StatePredicateTarget::Block(key) => (
            metadata
                .name(key)
                .map_err(|error| format!("block: {error:?}"))?
                .to_owned(),
            false,
        ),
        mod_api::StatePredicateTarget::Tag(key) => (
            mod_api::__private::with_tag_name(key, |name| name.map(str::to_owned))
                .ok_or("block tag is unavailable")?,
            true,
        ),
    };
    Ok(BlockInput {
        id,
        properties: record
            .constraints
            .into_iter()
            .map(|constraint| (constraint.name, constraint.value))
            .collect(),
        tag,
        nbt: None,
    })
}

/// Convert only the distinct numeric palette entries, preserving complete property states.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn column_palette(palette: Vec<BlockStateId>) -> Result<Vec<mod_api::BlockState>, String> {
    palette
        .try_into_api()
        .map_err(|error| format!("column palette: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(block: u32, only: Option<u32>) -> mod_api::BlockRun {
        mod_api::BlockRun {
            x: 0,
            z: 0,
            y: 64,
            height: 1,
            surface: None,
            block,
            only,
        }
    }

    #[test]
    fn prepare_refuses_runs_naming_missing_palette_or_filter_entries() {
        // No palette at all: run 0's block index dangles. Before the
        // run check this prepared successfully and would only fail
        // while applying the edit.
        let edit = mod_api::BlockEdit {
            runs: vec![run(0, None)],
            ..Default::default()
        };
        let error = prepare(&edit).err().expect("dangling palette index");
        assert!(error.contains("run 0: palette entry 0"), "{error}");

        // Palette index in range, filter index dangling. Run
        // validation precedes palette resolution, so no bound block
        // index/metadata is needed for this refusal.
        let key = mod_api::__private::block_key("minecraft:stone").expect("block key");
        let edit = mod_api::BlockEdit {
            palette: vec![mod_api::BlockStateRecord::new(key, 0).into()],
            runs: vec![run(0, Some(0))],
            ..Default::default()
        };
        let error = prepare(&edit).err().expect("dangling filter index");
        assert!(error.contains("run 0: filter 0"), "{error}");

        // A later dangling run is refused too, not just the first.
        let edit = mod_api::BlockEdit {
            palette: vec![mod_api::BlockStateRecord::new(key, 0).into()],
            runs: vec![run(0, None), run(1, None)],
            ..Default::default()
        };
        let error = prepare(&edit).err().expect("second run dangles");
        assert!(error.contains("run 1: palette entry 1"), "{error}");

        // An empty edit still prepares: the check refuses only
        // dangling indices, not run-less edits.
        assert!(prepare(&mod_api::BlockEdit::default()).is_ok());
    }
}
