//! RakNet 11 transport for the Velors server.
//!
//! Foundation vendored from the bedrock-crustaceans `raknet`/`raknet-tokio` crates
//! (Apache-2.0, commit `798654f`, see `LICENSE-APACHE`) per the project's bedrock-rs
//! usage policy, then fixed and hardened against pmmp/RakLib and go-raknet behavior.
//! Velors changes (each traced to RakLib unless noted):
//!
//! - ACK/NAK range decoding was exclusive, dropping the last sequence of every
//!   range; now inclusive with a total-count cap against decompression bombs.
//! - The keepalive `ConnectedPing` was serialized but never sent.
//! - The inbound datagram window no longer rewinds on late packets (which caused
//!   spurious NAK storms); duplicates are re-ACKed and dropped via a seen-window.
//! - Reliable frames are deduplicated by reliable-index window, sequenced frames
//!   drop stale indices, and the out-of-order queue is bounded.
//! - Split reassembly enforces part-count and concurrent-split caps (memory DoS).
//! - Retransmissions repackage frames into new datagrams with correct congestion
//!   accounting (the same-sequence resend double-counted in-flight bytes).
//! - The server enforces connection caps (`NoFreeIncomingConnections`),
//!   duplicate-address handshakes (`AlreadyConnected`), per-IP session limits,
//!   offline packet rate limiting with temporary blocking, handshake-timeout
//!   pruning, and — critically for WaterdogPE transfers — removes closed
//!   sessions from its address map so clients can reconnect (ghost sessions).
//!
//! Layering: this crate delivers reliable byte buffers only; it knows nothing of
//! Bedrock game packets. `io` holds the tokio drivers, everything else is sans-I/O
//! state machines (deterministic, fully testable without sockets).

pub mod client;
pub mod io;
pub mod motd;
pub mod protocol;
pub mod sans;
pub mod server;
pub mod session;
pub mod types;
pub mod util;

/// Convenience re-exports of the commonly used surface.
pub mod prelude {
    pub use crate::client::{
        RakClient, config::RakClientConfig, error::RakClientError, input::RakClientInput,
        output::RakClientOutput,
    };
    pub use crate::io;
    pub use crate::motd::Motd;
    pub use crate::sans::Sans;
    pub use crate::server::{
        RakServer, config::RakServerConfig, error::RakServerError, input::RakServerInput,
        output::RakServerOutput,
    };
    pub use crate::session::{
        RakSession, RakSessionId, config::RakSessionConfig, error::RakSessionError,
        input::RakSessionInput, output::RakSessionOutput, state::RakSessionState,
    };
    pub use crate::types::*;
}
