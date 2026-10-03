//! Tokio drivers around the sans-I/O state machines: a UDP listener that owns
//! the socket and server state, and per-connection tasks owning each session.
//!
//! Thread safety: the listener task exclusively owns the `RakServer` state
//! machine and the socket recv path; each connection task exclusively owns its
//! `RakSession`. Cross-task communication is message passing only (unbounded
//! mpsc), so no locks are held anywhere in the transport.

mod connection;
mod listener;

pub use connection::RakConnection;
pub use listener::{RakListener, RakListenerError};
