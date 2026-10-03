use std::net::SocketAddr;
use std::time::SystemTime;

pub enum RakServerInput {
    SetMessage(Box<[u8]>),
    SetMaxConnections(usize),
    Datagram(Box<[u8]>, SocketAddr, SystemTime),
    /// A connected session ended; frees its address for reconnects.
    SessionClosed(SocketAddr),
    /// Periodic maintenance: prune half-open handshakes and expired blocks.
    Update(SystemTime),
}
