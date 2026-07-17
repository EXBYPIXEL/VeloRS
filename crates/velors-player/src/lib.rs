//! Session lifecycle: the Bedrock login handshake, encryption negotiation, and
//! resource-pack sequence, ending where the game layer (Phase 3) takes over.
//!
//! Flow and reference attribution live in [`login`]. The public entry point is
//! [`Session`]: hand it inbound RakNet payloads, drain [`Session::poll_send`],
//! and act on the returned [`SessionOutcome`]. Supports both direct clients and
//! WaterdogPE-proxied clients ([`Session::new_proxied`]).

#![deny(missing_docs)]

pub mod codec;
pub mod login;
pub mod session;
pub mod spawn;

pub use login::{LoginConfig, LoginSequence};
pub use session::{Session, SessionOutcome};
pub use spawn::SpawnSequence;

// Re-exported so integration tests and the transport can drive the raw codec.
pub use velors_protocol;

pub use velors_protocol::login::VerifiedLogin;
