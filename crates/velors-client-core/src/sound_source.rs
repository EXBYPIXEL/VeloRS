//! Sound sources (`SoundSource`), by name.

/// SoundSource names in vanilla order.
pub const SOUND_SOURCES: [&str; 11] = [
    "master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient",
    "voice", "ui",
];

/// The vanilla ordinal of the source named `name`, or `None` if there is
/// no such source (`SoundSource.getByName`). The match is exact: the
/// enum-constant spellings (`records`, `blocks`, `players`), other cases
/// and the `/stopsound` `*` wildcard are not source names. Callers must
/// not fall back to `master` (0) for an unknown name, which would play
/// or stop a sound on the wrong source instead of refusing it.
#[inline]
pub fn index_of(name: &str) -> Option<usize> {
    // Dispatch on byte length first, so a lookup compares against at
    // most the four same-length names instead of scanning all eleven
    // sources (the common unknown-name and late-ordinal cases). The
    // round-trip test over `SOUND_SOURCES` guards this table against
    // drifting from the canonical order above.
    match name.len() {
        2 => match name {
            "ui" => Some(10),
            _ => None,
        },
        5 => match name {
            "music" => Some(1),
            "block" => Some(4),
            "voice" => Some(9),
            _ => None,
        },
        6 => match name {
            "master" => Some(0),
            "record" => Some(2),
            "player" => Some(7),
            _ => None,
        },
        7 => match name {
            "weather" => Some(3),
            "hostile" => Some(5),
            "neutral" => Some(6),
            "ambient" => Some(8),
            _ => None,
        },
        _ => None,
    }
}

/// The name of the source with vanilla ordinal `index`, or `None` if
/// `index` is past the last source. Bounds-checked so an ordinal read
/// from a packet or a command cannot panic the server by indexing
/// [`SOUND_SOURCES`] directly.
#[inline]
pub fn name_of(index: usize) -> Option<&'static str> {
    SOUND_SOURCES.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::{SOUND_SOURCES, index_of, name_of};

    #[test]
    fn lookup_is_exact_and_bounds_checked() {
        // Vanilla ordinals, as written to the sound packet.
        assert_eq!(index_of("master"), Some(0));
        assert_eq!(index_of("record"), Some(2));
        assert_eq!(index_of("block"), Some(4));
        assert_eq!(index_of("player"), Some(7));
        assert_eq!(index_of("ui"), Some(10));
        for (index, name) in SOUND_SOURCES.iter().enumerate() {
            assert_eq!(index_of(name), Some(index));
            assert_eq!(name_of(index), Some(*name));
        }
        // Not source names: enum-constant plurals, other cases, the
        // `/stopsound` wildcard and the empty string.
        for name in ["records", "blocks", "players", "Master", "UI", "*", ""] {
            assert_eq!(index_of(name), None, "{name:?}");
        }
        assert_eq!(name_of(SOUND_SOURCES.len()), None);
        assert_eq!(name_of(usize::MAX), None);
    }

    #[test]
    fn index_of_rejects_near_misses_in_each_length_group() {
        // Regression for the byte-length dispatch in `index_of`: a name
        // that merely shares a length (or a prefix) with a real source
        // must still be refused, never mapped onto that source. `ü` is
        // two bytes, so it lands in the `ui` group.
        for name in [
            "ü", "ux", // 2 bytes, like `ui`
            "musix", "blokc", "voise", // 5 bytes
            "mister", "recard", "playar", // 6 bytes
            "weathar", "hostila", "neutrel", "ambiebt", // 7 bytes
            "u", "uii", "maste", "masterx", " master", "master ", "music\n",
        ] {
            assert_eq!(index_of(name), None, "{name:?}");
        }
        // The exact names in each group still resolve.
        assert_eq!(index_of("ui"), Some(10));
        assert_eq!(index_of("voice"), Some(9));
        assert_eq!(index_of("player"), Some(7));
        assert_eq!(index_of("ambient"), Some(8));
    }
}
