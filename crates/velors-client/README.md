# velors-client (assets only)

Not a crate. This directory holds only the language files copied verbatim
from Velors's `crates/velors-client/assets/velors/lang/` (87 JSON files),
because the verbatim `velors-client-core` includes them by relative path
(`../../velors-client/assets/velors/lang/*.json`). The Velors client
itself (renderer, window, game state) is deliberately not vendored; see
`crates/velors-client-lib` for the Bedrock adaptation shim and
PROVENANCE.md. Excluded from the workspace in the root Cargo.toml.
