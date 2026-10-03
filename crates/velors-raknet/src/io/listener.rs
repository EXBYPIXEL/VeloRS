//! UDP listener task: socket I/O, offline handshake, session admission.

use crate::io::connection::RakConnection;
use crate::sans::Sans;
use crate::server::RakServer;
use crate::server::config::RakServerConfig;
use crate::server::input::RakServerInput;
use crate::server::output::RakServerOutput;
use crate::session::RakSessionId;
use crate::session::input::RakSessionInput;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};
use thiserror::Error;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use tracing::debug;

#[derive(Debug, Error)]
pub enum RakListenerError {
    #[error("bind failed: {0}")]
    Bind(#[from] std::io::Error),
    #[error("listener is not running")]
    Closed,
}

enum ListenerMsg {
    SetMessage(Box<[u8]>),
    SetMaxConnections(usize),
}

/// A running RakNet listener. Accept connections via [`RakListener::accept`].
pub struct RakListener {
    local_addr: SocketAddr,
    handle: JoinHandle<()>,
    session_rx: UnboundedReceiver<RakConnection>,
    msg_tx: UnboundedSender<ListenerMsg>,
}

impl RakListener {
    /// Binds the socket and starts the listener task.
    pub async fn bind(
        addr: SocketAddr,
        conf: impl FnOnce(&mut RakServerConfig),
    ) -> Result<Self, RakListenerError> {
        let mut config = RakServerConfig::default();
        conf(&mut config);

        let socket = UdpSocket::bind(addr).await?;
        let local_addr = socket.local_addr()?;

        let (session_tx, session_rx) = unbounded_channel();
        let (msg_tx, mut msg_rx) = unbounded_channel::<ListenerMsg>();

        let handle = tokio::spawn(async move {
            let mut sessions: HashMap<RakSessionId, UnboundedSender<RakSessionInput>> =
                HashMap::new();

            let mut buf = vec![0u8; config.max_mtu_size as usize];
            let mut server = RakServer::new(config, local_addr);

            let (dgram_tx, mut dgram_rx) = unbounded_channel::<(Box<[u8]>, SocketAddr)>();
            let (closed_tx, mut closed_rx) = unbounded_channel::<(RakSessionId, SocketAddr)>();

            let mut maintenance = tokio::time::interval(Duration::from_secs(1));
            maintenance.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop {
                tokio::select! {
                    recv = socket.recv_from(&mut buf) => {
                        let Ok((len, addr)) = recv else { continue };
                        let now = SystemTime::now();

                        if let Err(e) = server.handle(RakServerInput::Datagram(buf[..len].into(), addr, now)) {
                            debug!("dropping datagram from {addr}: {e}");
                        }
                    }
                    Some((buf, addr)) = dgram_rx.recv() => {
                        let _ = socket.send_to(buf.as_ref(), addr).await;
                    }
                    Some((id, addr)) = closed_rx.recv() => {
                        sessions.remove(&id);
                        let _ = server.handle(RakServerInput::SessionClosed(addr));
                    }
                    Some(msg) = msg_rx.recv() => {
                        let input = match msg {
                            ListenerMsg::SetMessage(m) => RakServerInput::SetMessage(m),
                            ListenerMsg::SetMaxConnections(n) => RakServerInput::SetMaxConnections(n),
                        };
                        let _ = server.handle(input);
                    }
                    _ = maintenance.tick() => {
                        let _ = server.handle(RakServerInput::Update(SystemTime::now()));
                    }
                }

                while let Some(msg) = server.poll() {
                    match msg {
                        RakServerOutput::SocketDatagram(buf, addr) => {
                            let _ = socket.send_to(&buf, addr).await;
                        }
                        RakServerOutput::SessionDatagram(buf, id) => {
                            if let Some(session) = sessions.get_mut(&id) {
                                let now = SystemTime::now();
                                let _ = session.send(RakSessionInput::Datagram(buf, now));
                            } else {
                                debug!("no session found with id {id:?}");
                            }
                        }
                        RakServerOutput::SessionConnected(session) => {
                            let id = session.id;
                            debug!("session {id:?} connected");

                            let (connection, tx) =
                                RakConnection::spawn(*session, dgram_tx.clone(), closed_tx.clone());

                            sessions.insert(id, tx);
                            let _ = session_tx.send(connection);
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_addr,
            handle,
            session_rx,
            msg_tx,
        })
    }

    /// Waits for the next fully connected peer.
    pub async fn accept(&mut self) -> Result<RakConnection, RakListenerError> {
        self.session_rx.recv().await.ok_or(RakListenerError::Closed)
    }

    /// The bound socket address (useful when binding port 0).
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Replaces the UnconnectedPong payload (MOTD refresh).
    pub fn set_message(&self, message: impl Into<Box<[u8]>>) {
        let _ = self.msg_tx.send(ListenerMsg::SetMessage(message.into()));
    }

    /// Adjusts the connection cap at runtime.
    pub fn set_max_connections(&self, n: usize) {
        let _ = self.msg_tx.send(ListenerMsg::SetMaxConnections(n));
    }
}

impl Drop for RakListener {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
