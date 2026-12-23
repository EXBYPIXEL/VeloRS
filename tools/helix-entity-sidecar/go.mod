module velors/helix-entity-sidecar

go 1.26.0

require github.com/helix-bedrock/entity v0.0.0

require github.com/helix-bedrock/helix-data v0.0.0-20261214202452-edfd48a87d11 // indirect

// Helix entity is imported as a library, never vendored into this
// repo. install.sh clones the pinned commit into ./.helix/entity
// (gitignored); local dev may symlink an existing clone there.
replace github.com/helix-bedrock/entity => ./.helix/entity
