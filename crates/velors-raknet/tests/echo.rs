//! End-to-end acceptance: a real UDP client performs the full RakNet handshake
//! against the tokio listener, exchanges reliable payloads (echo), and the
//! unconnected ping returns the MOTD — all over 127.0.0.1 sockets.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use tokio::net::UdpSocket;
use tokio::time::timeout;

use velors_raknet::client::RakClient;
use velors_raknet::client::config::RakClientConfig;
use velors_raknet::client::input::RakClientInput;
use velors_raknet::client::output::RakClientOutput;
use velors_raknet::io::RakListener;
use velors_raknet::motd::Motd;
use velors_raknet::sans::Sans;
use velors_raknet::session::RakSession;
use velors_raknet::session::input::RakSessionInput;
use velors_raknet::session::output::RakSessionOutput;
use velors_raknet::types::{RakPriority, RakReliability};

fn test_motd(guid: u64) -> String {
    Motd {
        motd: "Velors Echo".into(),
        sub_motd: "test".into(),
        online_players: 0,
        max_players: 10,
        guid,
        gamemode: "Survival".into(),
        port_v4: 0,
        port_v6: 0,
    }
    .render()
}

/// Drives the sans-I/O RakClient over a real UDP socket until connected,
/// returning the connected client-side session.
async fn connect(socket: &UdpSocket, server: SocketAddr) -> RakSession {
    let mut client = RakClient::new(RakClientConfig::default());
    client
        .handle(RakClientInput::Connect(server, SystemTime::now()))
        .unwrap();

    let mut buf = vec![0u8; 1500];
    loop {
        while let Some(out) = client.poll() {
            match out {
                RakClientOutput::SocketDatagram(bytes, addr) => {
                    socket.send_to(&bytes, addr).await.unwrap();
                }
                RakClientOutput::SessionConnected(session) => return *session,
                _ => {}
            }
        }

        match timeout(Duration::from_millis(50), socket.recv_from(&mut buf)).await {
            Ok(Ok((len, addr))) => {
                client
                    .handle(RakClientInput::Datagram(
                        buf[..len].into(),
                        addr,
                        SystemTime::now(),
                    ))
                    .unwrap();
            }
            _ => {
                client
                    .handle(RakClientInput::Update(SystemTime::now()))
                    .unwrap();
            }
        }
    }
}

/// Pumps a connected client session: sends `payloads`, returns the first
/// `expected` packets received back.
async fn pump_session(
    socket: &UdpSocket,
    mut session: RakSession,
    payloads: Vec<Box<[u8]>>,
    expected: usize,
) -> Vec<Box<[u8]>> {
    for payload in payloads {
        session
            .handle(RakSessionInput::Send(
                payload,
                RakReliability::ReliableOrdered,
                RakPriority::Normal,
                SystemTime::now(),
            ))
            .unwrap();
    }

    let mut received = Vec::new();
    let mut buf = vec![0u8; 1500];
    while received.len() < expected {
        while let Some(out) = session.poll() {
            match out {
                RakSessionOutput::Datagram(bytes, addr) => {
                    socket.send_to(&bytes, addr).await.unwrap();
                }
                RakSessionOutput::Packet(bytes) => received.push(bytes),
                _ => {}
            }
        }
        match timeout(Duration::from_millis(20), socket.recv_from(&mut buf)).await {
            Ok(Ok((len, _))) => {
                let _ = session.handle(RakSessionInput::Datagram(
                    buf[..len].into(),
                    SystemTime::now(),
                ));
            }
            _ => {
                let _ = session.handle(RakSessionInput::Update(SystemTime::now()));
            }
        }
    }
    received
}

#[tokio::test]
async fn full_handshake_and_reliable_echo_over_udp() {
    let mut listener = RakListener::bind("127.0.0.1:0".parse().unwrap(), |c| {
        c.guid = 4242;
        c.message = test_motd(4242).into_bytes().into_boxed_slice();
    })
    .await
    .expect("bind");
    let server_addr = listener.local_addr();

    // Echo server: every received payload is sent straight back.
    tokio::spawn(async move {
        while let Ok(mut connection) = listener.accept().await {
            tokio::spawn(async move {
                while let Ok(payload) = connection.recv().await {
                    if connection
                        .send(
                            payload,
                            RakReliability::ReliableOrdered,
                            RakPriority::Normal,
                        )
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
    });

    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let session = timeout(Duration::from_secs(10), connect(&socket, server_addr))
        .await
        .expect("handshake timed out");

    // Small payloads plus one large enough to force split reassembly both ways.
    let payloads: Vec<Box<[u8]>> = vec![
        b"hello velors".to_vec().into_boxed_slice(),
        vec![0xAB; 64].into_boxed_slice(),
        vec![0xCD; 8000].into_boxed_slice(),
    ];
    let expected = payloads.clone();

    let received = timeout(
        Duration::from_secs(10),
        pump_session(&socket, session, payloads, expected.len()),
    )
    .await
    .expect("echo timed out");

    assert_eq!(received.len(), expected.len());
    for (got, want) in received.iter().zip(&expected) {
        assert_eq!(got, want, "echoed payload must match byte-for-byte");
    }
}

#[tokio::test]
async fn unconnected_ping_pong_over_udp() {
    use std::io::Cursor;
    use velors_raknet::protocol::codec::RakCodec;
    use velors_raknet::protocol::packets::unconnected_ping::UnconnectedPing;
    use velors_raknet::protocol::packets::unconnected_pong::UnconnectedPong;

    let listener = RakListener::bind("127.0.0.1:0".parse().unwrap(), |c| {
        c.guid = 777;
        c.message = test_motd(777).into_bytes().into_boxed_slice();
    })
    .await
    .expect("bind");
    let server_addr = listener.local_addr();

    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ping = UnconnectedPing {
        timestamp: 9,
        client: 1,
    };
    let mut buf = Vec::with_capacity(ping.size_hint());
    ping.serialize(&mut buf).unwrap();
    socket.send_to(&buf, server_addr).await.unwrap();

    let mut recv_buf = vec![0u8; 1500];
    let (len, _) = timeout(Duration::from_secs(5), socket.recv_from(&mut recv_buf))
        .await
        .expect("pong timed out")
        .unwrap();

    let reply = UnconnectedPong::deserialize(&mut Cursor::new(&recv_buf[..len])).unwrap();
    assert_eq!(reply.timestamp, 9);
    assert_eq!(reply.guid, 777);
    let message = String::from_utf8(reply.message.to_vec()).unwrap();
    assert!(
        message.starts_with("MCPE;Velors Echo;766;1.21.50;0;10;777;"),
        "was: {message}"
    );
}
