//! RakNet server state machine: offline handshake, session admission, routing.
//!
//! Sans-I/O like the session layer. Admission control per RakLib: connection
//! caps answered with NoFreeIncomingConnections, duplicate addresses with
//! AlreadyConnected, per-IP caps, offline packet rate limiting with temporary
//! address blocks, and pruning of half-open handshakes. Closed sessions are
//! removed from the address map so the same address can reconnect — required
//! for WaterdogPE transfers.

pub mod config;
pub mod error;
pub mod input;
pub mod output;

use crate::protocol::codec::RakCodec;
use crate::protocol::packets::already_connected::AlreadyConnected;
use crate::protocol::packets::connection_request::ConnectionRequest;
use crate::protocol::packets::connection_request_accepted::ConnectionRequestAccepted;
use crate::protocol::packets::incompatible_protocol::IncompatibleProtocol;
use crate::protocol::packets::new_incoming_connection::NewIncomingConnection;
use crate::protocol::packets::no_free_incoming_connections::NoFreeIncomingConnections;
use crate::protocol::packets::open_connection_reply_1::OpenConnectionReply1;
use crate::protocol::packets::open_connection_reply_2::OpenConnectionReply2;
use crate::protocol::packets::open_connection_request_1::OpenConnectionRequest1;
use crate::protocol::packets::open_connection_request_2::OpenConnectionRequest2;
use crate::protocol::packets::unconnected_ping::UnconnectedPing;
use crate::protocol::packets::unconnected_pong::UnconnectedPong;
use crate::sans::Sans;
use crate::server::error::RakServerError;
use crate::server::input::RakServerInput;
use crate::server::output::RakServerOutput;
use crate::session::input::RakSessionInput;
use crate::session::output::RakSessionOutput;
use crate::session::state::RakSessionState;
use crate::session::{RakSession, RakSessionId};
use crate::types::priority::RakPriority;
use crate::types::reliability::RakReliability;
use crate::util::socket_addr::get_overhead;
use crate::util::{constants, flags, packet_id};
use config::RakServerConfig;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::net::{IpAddr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::debug;

pub struct RakServer {
    addr: SocketAddr,
    config: RakServerConfig,

    session_id: RakSessionId,
    session_map: HashMap<SocketAddr, RakSessionId>,
    session_temp: HashMap<SocketAddr, (RakSession, SystemTime)>,
    sessions_per_ip: HashMap<IpAddr, usize>,

    offline_counts: HashMap<IpAddr, (u32, SystemTime)>,
    blocked: HashMap<IpAddr, SystemTime>,

    output: VecDeque<RakServerOutput>,
}

impl Sans for RakServer {
    type Input = RakServerInput;
    type Output = RakServerOutput;
    type Error = RakServerError;

    fn handle(&mut self, msg: Self::Input) -> Result<(), Self::Error> {
        match msg {
            RakServerInput::Datagram(buf, addr, now) => {
                let Some(&header) = buf.first() else {
                    return Ok(());
                };

                match header & flags::VALID {
                    0 => self.handle_offline_datagram(&buf, addr, now)?,
                    _ => self.handle_online_datagram(buf, addr, now)?,
                }
            }
            RakServerInput::SetMaxConnections(n) => {
                self.config.max_connections = n;
            }
            RakServerInput::SetMessage(msg) => {
                self.config.message = msg;
            }
            RakServerInput::SessionClosed(addr) => self.remove_session(addr),
            RakServerInput::Update(now) => self.prune(now),
        }
        Ok(())
    }

    fn poll(&mut self) -> Option<Self::Output> {
        self.output.pop_front()
    }
}

impl RakServer {
    pub fn new(config: RakServerConfig, addr: SocketAddr) -> Self {
        Self {
            config,
            addr,

            session_id: RakSessionId(0),
            session_map: HashMap::new(),
            session_temp: HashMap::new(),
            sessions_per_ip: HashMap::new(),

            offline_counts: HashMap::new(),
            blocked: HashMap::new(),

            output: VecDeque::new(),
        }
    }

    pub fn session_count(&self) -> usize {
        self.session_map.len()
    }

    fn remove_session(&mut self, addr: SocketAddr) {
        if self.session_map.remove(&addr).is_some() {
            self.session_temp.remove(&addr);
            if let Some(count) = self.sessions_per_ip.get_mut(&addr.ip()) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.sessions_per_ip.remove(&addr.ip());
                }
            }
        }
    }

    /// Drops half-open handshakes that never completed and expired IP blocks.
    fn prune(&mut self, now: SystemTime) {
        let timeout = self.config.handshake_timeout;
        let stale: Vec<SocketAddr> = self
            .session_temp
            .iter()
            .filter(|(_, (_, created))| now.duration_since(*created).unwrap_or_default() > timeout)
            .map(|(addr, _)| *addr)
            .collect();
        for addr in stale {
            debug!("pruning half-open handshake from {addr}");
            self.remove_session(addr);
        }

        self.blocked.retain(|_, until| *until > now);
        self.offline_counts
            .retain(|_, (_, window)| now.duration_since(*window).unwrap_or_default().as_secs() < 2);
    }

    /// Per-address offline packet budget; flooders get blocked for a while
    /// (RakLib's packets-per-second address blocking).
    fn offline_rate_ok(&mut self, ip: IpAddr, now: SystemTime) -> bool {
        if let Some(until) = self.blocked.get(&ip) {
            if *until > now {
                return false;
            }
            self.blocked.remove(&ip);
        }

        let (count, window_start) = self.offline_counts.entry(ip).or_insert((0, now));
        if now
            .duration_since(*window_start)
            .unwrap_or_default()
            .as_secs()
            >= 1
        {
            *count = 0;
            *window_start = now;
        }
        *count += 1;
        if *count > self.config.offline_packet_limit {
            debug!("blocking {ip} for offline packet flooding");
            self.blocked
                .insert(ip, now + self.config.offline_block_duration);
            self.offline_counts.remove(&ip);
            return false;
        }
        true
    }

    fn send<P: RakCodec>(&mut self, packet: &P, addr: SocketAddr) -> Result<(), RakServerError> {
        let mut buf = Vec::with_capacity(packet.size_hint());
        packet.serialize(&mut buf)?;
        self.output.push_back(RakServerOutput::SocketDatagram(
            buf.into_boxed_slice(),
            addr,
        ));
        Ok(())
    }

    fn handle_offline_datagram(
        &mut self,
        buf: &[u8],
        addr: SocketAddr,
        now: SystemTime,
    ) -> Result<(), RakServerError> {
        if !self.offline_rate_ok(addr.ip(), now) {
            return Ok(());
        }

        if let Some(&id) = buf.first() {
            let mut cursor = Cursor::new(buf);
            match id {
                packet_id::UNCONNECTED_PING => self.handle_unconnected_ping(&mut cursor, addr)?,
                packet_id::OPEN_CONNECTION_REQUEST_1 => {
                    self.handle_open_connection_request_1(&mut cursor, addr)?;
                }
                packet_id::OPEN_CONNECTION_REQUEST_2 => {
                    self.handle_open_connection_request_2(&mut cursor, addr)?;
                }
                _ => debug!(
                    "received unknown offline packet from {}, id: {:#04X}",
                    addr, id
                ),
            }
        }
        Ok(())
    }

    fn handle_online_datagram(
        &mut self,
        buf: Box<[u8]>,
        addr: SocketAddr,
        now: SystemTime,
    ) -> Result<(), RakServerError> {
        if let Entry::Occupied(mut entry) = self.session_temp.entry(addr) {
            let mut success = false;

            let (session, _) = entry.get_mut();

            session.handle(RakSessionInput::Datagram(buf, now))?;

            while let Some(msg) = session.poll() {
                match msg {
                    RakSessionOutput::Datagram(buf, addr) => self
                        .output
                        .push_back(RakServerOutput::SocketDatagram(buf, addr)),
                    RakSessionOutput::Packet(buf) => {
                        if let Some(&b) = buf.first() {
                            let mut cursor = Cursor::new(buf.as_ref());
                            match b {
                                packet_id::CONNECTION_REQUEST => Self::handle_connection_request(
                                    session,
                                    addr,
                                    &mut cursor,
                                    now,
                                )?,
                                packet_id::NEW_INCOMING_CONNECTION => {
                                    Self::handle_new_incoming_connection(
                                        session,
                                        addr,
                                        &mut cursor,
                                    )?;

                                    success = true;
                                    break;
                                }
                                _ => {
                                    debug!(
                                        "unexpected packet {:02X} received from {} during connection phase",
                                        b, addr
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            if success {
                let (session, _) = entry.remove();
                self.output
                    .push_back(RakServerOutput::SessionConnected(Box::new(session)));
            }

            return Ok(());
        }

        if let Some(&id) = self.session_map.get(&addr) {
            self.output
                .push_back(RakServerOutput::SessionDatagram(buf, id));
        }
        Ok(())
    }

    fn handle_unconnected_ping(
        &mut self,
        cursor: &mut Cursor<&[u8]>,
        addr: SocketAddr,
    ) -> Result<(), RakServerError> {
        let ping = UnconnectedPing::deserialize(cursor)?;

        let reply = UnconnectedPong {
            timestamp: ping.timestamp,
            guid: self.config.guid,
            message: self.config.message.clone(),
        };
        self.send(&reply, addr)
    }

    fn handle_open_connection_request_1(
        &mut self,
        cursor: &mut Cursor<&[u8]>,
        addr: SocketAddr,
    ) -> Result<(), RakServerError> {
        let request = OpenConnectionRequest1::deserialize(cursor)?;

        if !self.config.protocols.contains(&request.protocol) {
            debug!(
                "refusing connection from {} due to incompatible protocol {}, expected {}",
                addr,
                request.protocol,
                constants::PROTOCOL
            );
            let incompatible = IncompatibleProtocol {
                protocol: constants::PROTOCOL,
                guid: self.config.guid,
            };
            return self.send(&incompatible, addr);
        }

        let reply = OpenConnectionReply1 {
            guid: self.config.guid,
            cookie: None,
            mtu: (request.mtu + constants::UDP_HEADER_SIZE + get_overhead(&addr))
                .clamp(self.config.min_mtu_size, self.config.max_mtu_size),
        };
        self.send(&reply, addr)
    }

    fn handle_open_connection_request_2(
        &mut self,
        cursor: &mut Cursor<&[u8]>,
        addr: SocketAddr,
    ) -> Result<(), RakServerError> {
        let request = OpenConnectionRequest2::deserialize(cursor)?;

        if request.addr.port() != self.addr.port() {
            return Err(RakServerError::RefusingConnection(format!(
                "refusing connection from {addr} due to port mismatch"
            )));
        }

        let mtu = request.mtu;

        if !(self.config.min_mtu_size..=self.config.max_mtu_size).contains(&mtu) {
            return Err(RakServerError::RefusingConnection(format!(
                "refusing connection from {addr} due to invalid mtu size"
            )));
        }

        if self.session_temp.contains_key(&addr) {
            // Half-open handshake retrying because our reply got lost: resend
            // reply2 idempotently instead of punishing the retry (RakLib does
            // the same); AlreadyConnected is only for fully connected peers.
            let reply = OpenConnectionReply2::new(self.config.guid, addr, mtu, false);
            return self.send(&reply, addr);
        }

        if self.session_map.contains_key(&addr) {
            let already = AlreadyConnected {
                guid: self.config.guid,
            };
            return self.send(&already, addr);
        }

        if self.session_map.len() >= self.config.max_connections {
            debug!("refusing connection from {addr}: server full");
            let full = NoFreeIncomingConnections {
                guid: self.config.guid,
            };
            return self.send(&full, addr);
        }

        if self.config.max_sessions_per_ip > 0
            && self.sessions_per_ip.get(&addr.ip()).copied().unwrap_or(0)
                >= self.config.max_sessions_per_ip
        {
            debug!("refusing connection from {addr}: per-IP session cap reached");
            let full = NoFreeIncomingConnections {
                guid: self.config.guid,
            };
            return self.send(&full, addr);
        }

        debug!("establishing connection from {addr} with mtu size of {mtu}");

        let reply = OpenConnectionReply2::new(self.config.guid, addr, mtu, false);
        self.send(&reply, addr)?;

        let id = self.session_id;
        self.session_id.0 += 1;

        self.session_map.insert(addr, id);
        *self.sessions_per_ip.entry(addr.ip()).or_insert(0) += 1;

        let timeout = self.config.session_timeout;
        let session = RakSession::new(id, addr, request.client, request.mtu, |config| {
            config.timeout = timeout;
        });
        self.session_temp.insert(addr, (session, SystemTime::now()));
        Ok(())
    }

    fn handle_connection_request(
        session: &mut RakSession,
        addr: SocketAddr,
        buf: &mut Cursor<&[u8]>,
        now: SystemTime,
    ) -> Result<(), RakServerError> {
        let request = ConnectionRequest::deserialize(buf)?;

        debug!("handling connection request from {}", addr);

        let accepted = ConnectionRequestAccepted {
            client_address: addr,
            system_index: 0,
            system_addresses: vec![],
            request_timestamp: request.client_timestamp,
            timestamp: now.duration_since(UNIX_EPOCH)?.as_millis() as u64,
        };

        let mut buf = Vec::with_capacity(ConnectionRequestAccepted::size_hint(&accepted));
        ConnectionRequestAccepted::serialize(&accepted, &mut buf)?;
        let buf = buf.into_boxed_slice();

        let reliability = RakReliability::ReliableOrdered;
        let priority = RakPriority::Immediate;
        session.handle(RakSessionInput::Send(buf, reliability, priority, now))?;
        Ok(())
    }

    fn handle_new_incoming_connection(
        session: &mut RakSession,
        addr: SocketAddr,
        buf: &mut Cursor<&[u8]>,
    ) -> Result<(), RakServerError> {
        let _ = NewIncomingConnection::deserialize(buf)?;

        debug!("handling new incoming connection from {}", addr);

        session.state = RakSessionState::Connected;

        Ok(())
    }
}
