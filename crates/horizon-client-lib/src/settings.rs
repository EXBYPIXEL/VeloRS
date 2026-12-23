//! Bedrock shim for `horizon_client::settings`: only the sound-source
//! table vendored gameplay names (upstream re-exports it from
//! `horizon-client-core` the same way). No client settings in a server.
pub use horizon_client_core::sound_source::SOUND_SOURCES;
/// The vanilla ordinal of the source named `name`, or `None` if there is
/// no such source. Re-exported alongside [`SOUND_SOURCES`] so callers
/// going through this shim do not have to hand-roll the lookup (and its
/// exact-match rules) with `SOUND_SOURCES.iter().position(..)`.
pub use horizon_client_core::sound_source::index_of as sound_source_index;
/// The name of the source with vanilla ordinal `index`, or `None` if
/// `index` is past the last source. Bounds-checked, unlike indexing
/// [`SOUND_SOURCES`] directly, so an ordinal from a packet or a command
/// cannot panic the server.
pub use horizon_client_core::sound_source::name_of as sound_source_name;

#[cfg(test)]
mod tests {
    use super::{SOUND_SOURCES, sound_source_index, sound_source_name};

    #[test]
    fn shim_exposes_bounds_checked_sound_source_lookup() {
        // Every name in the table round-trips through the shim helpers
        // at its vanilla ordinal.
        for (index, name) in SOUND_SOURCES.iter().enumerate() {
            assert_eq!(sound_source_index(name), Some(index));
            assert_eq!(sound_source_name(index), Some(*name));
        }
        assert_eq!(sound_source_index("master"), Some(0));
        assert_eq!(sound_source_index("ui"), Some(10));
        // Exact match only: enum-constant plurals, other cases and the
        // `/stopsound` wildcard are not source names, and must not fall
        // back to `master` (0).
        for name in ["records", "blocks", "players", "Master", "UI", "*", ""] {
            assert_eq!(sound_source_index(name), None, "{name:?}");
        }
        // Out-of-range ordinals are refused, not a panic.
        assert_eq!(sound_source_name(SOUND_SOURCES.len()), None);
        assert_eq!(sound_source_name(usize::MAX), None);
    }
}
