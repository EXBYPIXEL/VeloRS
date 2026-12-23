//! Bedrock adaptation shim for Horizon's `horizon-protocol` (Java Edition
//! 26.3 network protocol, 78,658 lines upstream).
//!
//! Bedrock Horizon speaks Bedrock protocol 766 from `src/`; it must not pull
//! the Java wire protocol in. This crate keeps the same crate name and only
//! the API surface the vendored Horizon crates actually name:
//!
//! * `packets::play::commands` — copied **verbatim** from Horizon
//!   (`packets/play/commands.rs`, 411 lines): `Commands`, `CommandNode`,
//!   `ARGUMENT_TYPES`, `ArgumentProperties`, used by `horizon-command`.
//! * `packets::play::MinecartStep` — field-for-field the upstream packet
//!   record, named by `horizon-gameplay`'s minecart lerp steps.
//! * `item::custom::{install, id, name}` — the upstream custom-component id
//!   registry semantics (sorted names after the built-in ids), used by
//!   `horizon-command` to recognise mod component types.
//! * `buf::{Reader, Writer, Codec}` — a minimal big-endian/varint buffer,
//!   only what the copied `commands.rs` and `horizon-command`'s tests use.
//!   It is **not** a Java protocol implementation and nothing here is sent
//!   on a Bedrock wire.
//!
//! Everything else upstream (packets, crypto, login, chunk codecs) is
//! deliberately absent; if a future vendored crate names more of it, extend
//! this shim from the upstream definition and record it in PROVENANCE.md.
#![forbid(unsafe_code)]

pub mod buf;
pub mod item;
pub mod packets;

/// Protocol decode error (upstream: `horizon_protocol::Error`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Upstream maps argument-type ids between protocol versions; the shim's
/// registry is the 26.3 one `commands.rs` already names, so it is identity.
pub mod adapter {
    pub mod ids {
        pub fn command_argument_type(id: i32) -> i32 {
            id
        }
    }
}

/// Retained-heap accounting the copied `commands.rs` implements against.
/// Upstream sums owned allocations; the shim reports the same shape
/// (heap bytes owned by the value) for the primitive/container types the
/// copied file names.
pub mod retained {
    pub trait OwnedHeap {
        fn owned_heap_bytes(&self) -> usize;
    }

    macro_rules! plain {
        ($($t:ty),* $(,)?) => {$(
            impl OwnedHeap for $t {
                fn owned_heap_bytes(&self) -> usize {
                    0
                }
            }
        )*};
    }
    plain!(bool, u8, i8, i32, i64, f32, f64, usize);

    impl OwnedHeap for String {
        fn owned_heap_bytes(&self) -> usize {
            self.capacity()
        }
    }
    impl<T: OwnedHeap> OwnedHeap for Vec<T> {
        fn owned_heap_bytes(&self) -> usize {
            self.capacity() * std::mem::size_of::<T>()
                + self.iter().map(OwnedHeap::owned_heap_bytes).sum::<usize>()
        }
    }
    impl<T: OwnedHeap> OwnedHeap for Option<T> {
        fn owned_heap_bytes(&self) -> usize {
            self.as_ref().map_or(0, OwnedHeap::owned_heap_bytes)
        }
    }
    impl<A: OwnedHeap, B: OwnedHeap> OwnedHeap for (A, B) {
        fn owned_heap_bytes(&self) -> usize {
            self.0.owned_heap_bytes() + self.1.owned_heap_bytes()
        }
    }
}
