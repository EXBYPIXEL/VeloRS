pub mod custom {
    //! Internal wire IDs for native data components. Installed once before
    //! networking. Semantics copied from upstream `item/custom.rs`
    //! (`install`/`id`/`name`); the stack-permission walk that needs the
    //! Java item codec is not part of the Bedrock shim surface.

    use std::sync::OnceLock;

    struct Types {
        first: i32,
        names: Vec<String>,
    }

    static TYPES: OnceLock<Types> = OnceLock::new();

    #[derive(Debug, PartialEq, Eq)]
    pub enum InstallError {
        InvalidRange,
        DuplicateName,
        InvalidName,
        AlreadyInstalled,
    }

    impl std::fmt::Display for InstallError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                Self::InvalidRange => "invalid component ID range",
                Self::DuplicateName => "duplicate component name",
                Self::InvalidName => "invalid component name",
                Self::AlreadyInstalled => "component types already installed",
            })
        }
    }
    impl std::error::Error for InstallError {}

    /// Whether `count` consecutive IDs starting at `first` all fit in
    /// `i32`. The assigned IDs are `first..=first + count - 1`, so a
    /// range ending exactly at `i32::MAX` is valid; checking
    /// `first + count` instead would wrongly reject it.
    fn range_is_valid(first: i32, count: usize) -> bool {
        if first < 0 {
            return false;
        }
        match count.checked_sub(1) {
            // No names: no IDs are assigned, any non-negative
            // starting point is in range.
            None => true,
            Some(last_offset) => i32::try_from(last_offset)
                .ok()
                .and_then(|last_offset| first.checked_add(last_offset))
                .is_some(),
        }
    }

    /// Validate component names and return them sorted for `id`'s
    /// binary search, rejecting duplicates.
    fn validate_and_sort(mut names: Vec<String>) -> Result<Vec<String>, InstallError> {
        if names.iter().any(|name| {
            horizon_core::identifier::Identifier::parse_namespaced(name)
                .is_none_or(|id| id.namespace() == "minecraft")
        }) {
            return Err(InstallError::InvalidName);
        }
        // Stability is unobservable here: equal `String`s are
        // identical and rejected as duplicates below, and distinct
        // names have one sorted order either way. `sort_unstable`
        // avoids the stable sort's temporary allocation.
        names.sort_unstable();
        if names.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(InstallError::DuplicateName);
        }
        Ok(names)
    }

    /// Install sorted component names after the built-in component IDs.
    /// This is an internal transport seam, not a native-mod API.
    #[doc(hidden)]
    pub fn install(first: i32, names: Vec<String>) -> Result<(), InstallError> {
        // Fail fast: once installed, no payload can ever be accepted,
        // so do not allocate per-name identifier parses or sort a
        // doomed list first (which also masked the real error behind
        // `InvalidRange`/`InvalidName`/`DuplicateName`). Concurrent
        // first installs both pass this check; `set` below still
        // arbitrates exactly one winner.
        if TYPES.get().is_some() {
            return Err(InstallError::AlreadyInstalled);
        }
        if !range_is_valid(first, names.len()) {
            return Err(InstallError::InvalidRange);
        }
        let names = validate_and_sort(names)?;
        TYPES
            .set(Types { first, names })
            .map_err(|_| InstallError::AlreadyInstalled)
    }

    #[doc(hidden)]
    pub fn name(id: i32) -> Option<&'static str> {
        let types = TYPES.get()?;
        let index = usize::try_from(id.checked_sub(types.first)?).ok()?;
        types.names.get(index).map(String::as_str)
    }

    #[doc(hidden)]
    pub fn id(name: &str) -> Option<i32> {
        let types = TYPES.get()?;
        let index = types
            .names
            .binary_search_by(|n| n.as_str().cmp(name))
            .ok()?;
        types.first.checked_add(i32::try_from(index).ok()?)
    }

    #[cfg(test)]
    mod tests {
        use super::{range_is_valid, validate_and_sort, InstallError};

        fn names(list: &[&str]) -> Vec<String> {
            list.iter().map(|name| (*name).to_owned()).collect()
        }

        #[test]
        fn validate_and_sort_sorts_unsorted_names() {
            // Regression for the `sort_unstable` switch: the order
            // `id` binary-searches must be exactly the sorted order.
            assert_eq!(
                validate_and_sort(names(&["other:mid", "example:zeta", "example:alpha"])),
                Ok(names(&["example:alpha", "example:zeta", "other:mid"])),
            );
            assert_eq!(validate_and_sort(Vec::new()), Ok(Vec::new()));
        }

        #[test]
        fn validate_and_sort_rejects_duplicates_and_bad_names() {
            assert_eq!(
                validate_and_sort(names(&["example:a", "other:b", "example:a"])),
                Err(InstallError::DuplicateName),
            );
            assert_eq!(
                validate_and_sort(names(&["minecraft:stone"])),
                Err(InstallError::InvalidName),
            );
            assert_eq!(
                validate_and_sort(names(&["stone"])),
                Err(InstallError::InvalidName),
            );
        }

        #[test]
        fn range_ending_exactly_at_i32_max_is_valid() {
            // Regression: the last assigned ID is `first + count - 1`,
            // so these ranges end at `i32::MAX` and must be accepted.
            assert!(range_is_valid(i32::MAX, 1));
            assert!(range_is_valid(i32::MAX - 1, 2));
            assert!(range_is_valid(0, i32::MAX as usize + 1));
        }

        #[test]
        fn range_past_i32_max_is_invalid() {
            assert!(!range_is_valid(i32::MAX, 2));
            assert!(!range_is_valid(i32::MAX - 1, 3));
            assert!(!range_is_valid(0, i32::MAX as usize + 2));
            assert!(!range_is_valid(1, i32::MAX as usize + 1));
        }

        #[test]
        fn negative_start_is_invalid_and_empty_range_is_valid() {
            assert!(!range_is_valid(-1, 1));
            assert!(!range_is_valid(i32::MIN, 0));
            assert!(range_is_valid(0, 0));
            assert!(range_is_valid(i32::MAX, 0));
        }
    }
}
