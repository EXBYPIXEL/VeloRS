module velors/bedrock-sidecar

go 1.26.0

require github.com/helix-bedrock/worldgen v0.0.0

require (
	github.com/helix-bedrock/helix-data v0.0.0-20261214202452-edfd48a87d11 // indirect
	github.com/helix-bedrock/world v0.0.0-20261211230558-05f433b2e536 // indirect
)

// Bedrock is imported as a library, never vendored into this repo.
// install.sh clones the pinned Bedrock commit into ./.bedrock/worldgen
// (gitignored); for local development that path may be a symlink to an
// existing clone.
replace github.com/helix-bedrock/worldgen => ./.bedrock/worldgen
