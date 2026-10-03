//! Server admission-control tests at the sans-I/O level: MOTD pong, protocol
//! rejection, connection caps, per-IP caps, duplicate handshakes, cleanup.

use std::io::Cursor;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use velors_raknet::protocol::codec::RakCodec;
use velors_raknet::protocol::packets::open_connection_request_1::OpenConnectionRequest1;
use velors_raknet::protocol::packets::open_connection_request_2::OpenConnectionRequest2;
use velors_raknet::protocol::packets::unconnected_ping::UnconnectedPing;
use velors_raknet::protocol::packets::unconnected_pong::UnconnectedPong;
use velors_raknet::sans::Sans;
use velors_raknet::server::RakServer;
use velors_raknet::server::config::RakServerConfig;
use velors_raknet::server::input::RakServerInput;
use velors_raknet::server::output::RakServerOutput;

const SERVER: &str = "127.0.0.1:19132";

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000)
}

fn server(conf: impl FnOnce(&mut RakServerConfig)) -> RakServer {
    let mut config = RakServerConfig {
        guid: 42,
        ..RakServerConfig::default()
    };
    conf(&mut config);
    RakServer::new(config, SERVER.parse().unwrap())
}

fn encode<P: RakCodec>(packet: &P) -> Box<[u8]> {
    let mut buf = Vec::with_capacity(packet.size_hint());
    packet.serialize(&mut buf).unwrap();
    buf.into_boxed_slice()
}

fn datagram(server: &mut RakServer, bytes: Box<[u8]>, from: &str) {
    server
        .handle(RakServerInput::Datagram(
            bytes,
            from.parse().unwrap(),
            now(),
        ))
        .unwrap();
}

fn next_socket_reply(server: &mut RakServer) -> Option<(u8, Box<[u8]>)> {
    while let Some(out) = server.poll() {
        if let RakServerOutput::SocketDatagram(buf, _) = out {
            let id = buf[0];
            return Some((id, buf));
        }
    }
    None
}

/// Runs the offline handshake for `from`, asserting reply1/reply2 succeed.
fn handshake(server: &mut RakServer, from: &str) {
    datagram(
        server,
        encode(&OpenConnectionRequest1 {
            protocol: 11,
            mtu: 1200,
        }),
        from,
    );
    let (id, _) = next_socket_reply(server).expect("reply1");
    assert_eq!(id, 0x06, "expected OpenConnectionReply1, got {id:#04X}");

    let request2 = OpenConnectionRequest2 {
        cookie: None,
        addr: SERVER.parse().unwrap(),
        mtu: 1200,
        client: 7,
    };
    datagram(server, encode(&request2), from);
    let (id, _) = next_socket_reply(server).expect("reply2");
    assert_eq!(id, 0x08, "expected OpenConnectionReply2, got {id:#04X}");
}

#[test]
fn unconnected_ping_returns_the_motd() {
    let mut server = server(|c| {
        c.message = b"MCPE;Velors;766;1.21.50;0;100;42;sub;Survival;1;19132;19133;"
            .to_vec()
            .into();
    });
    datagram(
        &mut server,
        encode(&UnconnectedPing {
            timestamp: 55,
            client: 1,
        }),
        "127.0.0.1:5000",
    );

    let (id, buf) = next_socket_reply(&mut server).expect("pong");
    assert_eq!(id, 0x1C);
    let pong = UnconnectedPong::deserialize(&mut Cursor::new(buf.as_ref())).unwrap();
    assert_eq!(pong.timestamp, 55);
    assert_eq!(pong.guid, 42);
    assert!(pong.message.starts_with(b"MCPE;Velors;766;1.21.50;"));
}

#[test]
fn wrong_raknet_protocol_is_refused() {
    let mut server = server(|_| ());
    datagram(
        &mut server,
        encode(&OpenConnectionRequest1 {
            protocol: 9,
            mtu: 1200,
        }),
        "127.0.0.1:5000",
    );
    let (id, _) = next_socket_reply(&mut server).expect("reply");
    assert_eq!(id, 0x19, "expected IncompatibleProtocol");
}

#[test]
fn full_server_refuses_with_no_free_incoming_connections() {
    let mut server = server(|c| c.max_connections = 1);
    handshake(&mut server, "127.0.0.1:5000");
    assert_eq!(server.session_count(), 1);

    datagram(
        &mut server,
        encode(&OpenConnectionRequest2 {
            cookie: None,
            addr: SERVER.parse().unwrap(),
            mtu: 1200,
            client: 8,
        }),
        "127.0.0.2:5001",
    );
    let (id, _) = next_socket_reply(&mut server).expect("reply");
    assert_eq!(id, 0x14, "expected NoFreeIncomingConnections");
}

#[test]
fn per_ip_session_cap_is_enforced() {
    let mut server = server(|c| c.max_sessions_per_ip = 1);
    handshake(&mut server, "127.0.0.1:5000");

    datagram(
        &mut server,
        encode(&OpenConnectionRequest2 {
            cookie: None,
            addr: SERVER.parse().unwrap(),
            mtu: 1200,
            client: 8,
        }),
        "127.0.0.1:5001", // same IP, different port
    );
    let (id, _) = next_socket_reply(&mut server).expect("reply");
    assert_eq!(
        id, 0x14,
        "expected NoFreeIncomingConnections for per-IP cap"
    );
}

#[test]
fn half_open_retry_gets_reply2_again_not_already_connected() {
    let mut server = server(|_| ());
    handshake(&mut server, "127.0.0.1:5000");

    // Client didn't get reply2 and retries request2: must be answered
    // idempotently so the handshake can complete.
    datagram(
        &mut server,
        encode(&OpenConnectionRequest2 {
            cookie: None,
            addr: SERVER.parse().unwrap(),
            mtu: 1200,
            client: 7,
        }),
        "127.0.0.1:5000",
    );
    let (id, _) = next_socket_reply(&mut server).expect("reply");
    assert_eq!(id, 0x08, "expected OpenConnectionReply2 resend");
    assert_eq!(server.session_count(), 1, "no duplicate session created");
}

#[test]
fn closed_sessions_free_the_address_for_reconnects() {
    let mut server = server(|_| ());
    handshake(&mut server, "127.0.0.1:5000");
    assert_eq!(server.session_count(), 1);

    server
        .handle(RakServerInput::SessionClosed(
            "127.0.0.1:5000".parse().unwrap(),
        ))
        .unwrap();
    assert_eq!(server.session_count(), 0);

    // The same address can immediately connect again (WaterdogPE transfer path).
    handshake(&mut server, "127.0.0.1:5000");
    assert_eq!(server.session_count(), 1);
}

#[test]
fn stale_half_open_handshakes_are_pruned() {
    let mut server = server(|_| ());
    handshake(&mut server, "127.0.0.1:5000");
    assert_eq!(server.session_count(), 1);

    // Well past the handshake timeout, with the session never completing.
    server
        .handle(RakServerInput::Update(
            SystemTime::now() + Duration::from_secs(60),
        ))
        .unwrap();
    assert_eq!(
        server.session_count(),
        0,
        "half-open handshake must be pruned"
    );
}

#[test]
fn offline_flooding_gets_the_address_blocked() {
    let mut server = server(|c| c.offline_packet_limit = 5);
    for _ in 0..20 {
        datagram(
            &mut server,
            encode(&UnconnectedPing {
                timestamp: 1,
                client: 1,
            }),
            "127.0.0.9:6000",
        );
    }
    let mut replies = 0;
    while let Some(out) = server.poll() {
        if matches!(out, RakServerOutput::SocketDatagram(..)) {
            replies += 1;
        }
    }
    assert!(
        replies <= 5,
        "flooder must be blocked after the limit, got {replies} replies"
    );
}
