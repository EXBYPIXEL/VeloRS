module velors/bedrock-entity-sidecar

go 1.26.0

require github.com/bedrock-bedrock/entity v0.0.0

require github.com/bedrock-bedrock/bedrock-data v0.0.0-20261214202452-edfd48a87d11 // indirect

// Bedrock entity is imported as a library, never vendored into this
// repo. install.sh clones the pinned commit into ./.bedrock/entity
// (gitignored); local dev may symlink an existing clone there.
replace github.com/bedrock-bedrock/entity => ./.bedrock/entity
