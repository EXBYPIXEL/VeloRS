# horizon-client (assets only)

Not a crate. This directory holds only the language files copied verbatim
from Horizon's `crates/horizon-client/assets/horizon/lang/` (87 JSON files),
because the verbatim `horizon-client-core` includes them by relative path
(`../../horizon-client/assets/horizon/lang/*.json`). The Horizon client
itself (renderer, window, game state) is deliberately not vendored; see
`crates/horizon-client-lib` for the Bedrock adaptation shim and
PROVENANCE.md. Excluded from the workspace in the root Cargo.toml.
