//! One connected RakNet peer, driven by a dedicated task.

use crate::sans::Sans;
use crate::session::input::RakSessionInput;
use crate::session::output::RakSessionOutput;
use crate::session::state::RakSessionState;
use crate::session::{RakSession, RakSessionId, error::RakSessionError};
use crate::types::priority::RakPriority;
use crate::types::reliability::RakReliability;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep};

enum ConnectionMsg {
    Send(
        Box<[u8]>,
        RakReliability,
        RakPriority,
        oneshot::Sender<Result<(), RakSessionError>>,
    ),
    Close(oneshot::Sender<Result<(), RakSessionError>>),
    IsClosed(oneshot::Sender<bool>),
}

/// Handle to a connected peer. Dropping it eventually tears the session down
/// (the task errors out on the closed channel or times out the peer).
pub struct RakConnection {
    msg_tx: UnboundedSender<ConnectionMsg>,
    buf_rx: UnboundedReceiver<Box<[u8]>>,
    addr: SocketAddr,
    guid: u64,
}

impl RakConnection {
    pub(crate) fn spawn(
        session: RakSession,
        datagram_tx: UnboundedSender<(Box<[u8]>, SocketAddr)>,
        closed_tx: UnboundedSender<(RakSessionId, SocketAddr)>,
    ) -> (Self, UnboundedSender<RakSessionInput>) {
        let (msg_tx, mut msg_rx) = unbounded_channel();
        let (buf_tx, buf_rx) = unbounded_channel();
        let (tx, mut rx) = unbounded_channel();

        let addr = session.addr;
        let guid = session.get_guid();
        let id = session.id;

        tokio::spawn(async move {
            let mut session = session;

            let timer = sleep(Duration::ZERO);
            tokio::pin!(timer);

            'outer: loop {
                tokio::select! {
                    Some(msg) = msg_rx.recv() => {
                        match msg {
                            ConnectionMsg::Send(buf, reliability, priority, sender) => {
                                let now = SystemTime::now();
                                let res = session.handle(RakSessionInput::Send(buf, reliability, priority, now));
                                let _ = sender.send(res);
                            }
                            ConnectionMsg::Close(sender) => {
                                let now = SystemTime::now();
                                let res = session.handle(RakSessionInput::Disconnect(now));
                                let _ = sender.send(res);
                            }
                            ConnectionMsg::IsClosed(sender) => {
                                let closed = matches!(session.get_state(), RakSessionState::Disconnected);
                                let _ = sender.send(closed);
                            },
                        }
                    }
                    Some(input) = rx.recv() => {
                        let _ = session.handle(input);
                    }
                    () = &mut timer => {
                        let now = SystemTime::now();
                        let _ = session.handle(RakSessionInput::Update(now));
                    }
                }

                while let Some(out) = session.poll() {
                    match out {
                        RakSessionOutput::Wait(when) => timer.as_mut().reset(Instant::now() + when),
                        RakSessionOutput::Datagram(buf, addr) => {
                            let _ = datagram_tx.send((buf, addr));
                        }
                        RakSessionOutput::Packet(buf) => {
                            if buf.is_empty() {
                                continue;
                            }
                            let _ = buf_tx.send(buf);
                        }
                        RakSessionOutput::Disconnected(..) => break 'outer,
                    }
                }
            }

            // Flush any datagrams produced during disconnect (the Disconnect
            // packet itself), then free the address for reconnects.
            while let Some(out) = session.poll() {
                if let RakSessionOutput::Datagram(buf, addr) = out {
                    let _ = datagram_tx.send((buf, addr));
                }
            }
            let _ = closed_tx.send((id, addr));
        });

        (
            Self {
                msg_tx,
                buf_rx,
                addr,
                guid,
            },
            tx,
        )
    }

    /// Receives the next application packet (a reassembled, ordered payload).
    pub async fn recv(&mut self) -> Result<Box<[u8]>, RakSessionError> {
        self.buf_rx.recv().await.ok_or(RakSessionError::Closed)
    }

    /// Sends an application payload with the given reliability and priority.
    pub async fn send(
        &self,
        buf: impl Into<Box<[u8]>>,
        reliability: RakReliability,
        priority: RakPriority,
    ) -> Result<(), RakSessionError> {
        let (tx, rx) = oneshot::channel();

        self.msg_tx
            .send(ConnectionMsg::Send(buf.into(), reliability, priority, tx))
            .map_err(|_| RakSessionError::Closed)?;
        rx.await.map_err(|_| RakSessionError::Closed)?
    }

    /// Sends the RakNet Disconnect notification and closes the session.
    pub async fn close(&self) -> Result<(), RakSessionError> {
        let (tx, rx) = oneshot::channel();

        self.msg_tx
            .send(ConnectionMsg::Close(tx))
            .map_err(|_| RakSessionError::Closed)?;
        rx.await.map_err(|_| RakSessionError::Closed)?
    }

    pub async fn is_closed(&self) -> bool {
        let (tx, rx) = oneshot::channel();
        let _ = self.msg_tx.send(ConnectionMsg::IsClosed(tx));
        rx.await.unwrap_or(true)
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The client's RakNet GUID from the handshake.
    pub fn guid(&self) -> u64 {
        self.guid
    }
}
