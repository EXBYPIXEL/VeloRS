//! Bedrock Edition network protocol layer.
//!
//! The server core never touches raw packets directly: everything flows through
//! version-agnostic internal types, and concrete wire formats live behind protocol
//! adapters registered per protocol version (Velors ships the adapter for the version
//! in [`version`]). Packet definitions follow pmmp/BedrockProtocol, cross-checked
//! against Mojang's bedrock-protocol-docs and CloudburstMC/Protocol.
//!
//! Phase 0 ships only the version constants so that every other crate has a single
//! source of truth from day one; packet types and codecs arrive with Phase 2.

#![deny(missing_docs)]

pub mod version;
