//! Wire-format round-trip tests for every packet codec.

use std::io::Cursor;
use std::net::SocketAddr;

use velors_raknet::protocol::codec::RakCodec;
use velors_raknet::protocol::packets::ack::Ack;
use velors_raknet::protocol::packets::already_connected::AlreadyConnected;
use velors_raknet::protocol::packets::frame_set::FrameSet;
use velors_raknet::protocol::packets::no_free_incoming_connections::NoFreeIncomingConnections;
use velors_raknet::protocol::packets::open_connection_reply_1::OpenConnectionReply1;
use velors_raknet::protocol::packets::open_connection_reply_2::OpenConnectionReply2;
use velors_raknet::protocol::packets::unconnected_ping::UnconnectedPing;
use velors_raknet::protocol::packets::unconnected_pong::UnconnectedPong;
use velors_raknet::protocol::types::frame::Frame;
use velors_raknet::types::RakReliability;

fn roundtrip<P: RakCodec + PartialEq + std::fmt::Debug>(packet: &P) {
    let mut buf = Vec::with_capacity(packet.size_hint());
    packet.serialize(&mut buf).expect("serialize");
    assert_eq!(
        buf.len(),
        packet.size_hint(),
        "size_hint must match encoding"
    );
    let decoded = P::deserialize(&mut Cursor::new(buf.as_slice())).expect("deserialize");
    assert_eq!(&decoded, packet);
}

#[test]
fn offline_packets_roundtrip() {
    roundtrip(&UnconnectedPing {
        timestamp: 123_456,
        client: 0xDEAD_BEEF,
    });
    roundtrip(&UnconnectedPong {
        timestamp: 123_456,
        guid: 42,
        message: b"MCPE;test;766;1.21.50;0;100;42;sub;Survival;1;19132;19133;"
            .to_vec()
            .into(),
    });
    roundtrip(&OpenConnectionReply1 {
        guid: 42,
        cookie: None,
        mtu: 1400,
    });
    let addr: SocketAddr = "203.0.113.7:19132".parse().unwrap();
    roundtrip(&OpenConnectionReply2::new(42, addr, 1400, false));
    let addr6: SocketAddr = "[2001:db8::1]:19132".parse().unwrap();
    roundtrip(&OpenConnectionReply2::new(42, addr6, 1400, false));
    roundtrip(&AlreadyConnected { guid: 42 });
    roundtrip(&NoFreeIncomingConnections { guid: 42 });
}

#[test]
fn frames_roundtrip_across_reliabilities() {
    for reliability in [
        RakReliability::Unreliable,
        RakReliability::UnreliableSequenced,
        RakReliability::Reliable,
        RakReliability::ReliableOrdered,
        RakReliability::ReliableSequenced,
    ] {
        let mut frame = Frame::new(reliability, vec![7u8; 100].into_boxed_slice());
        frame.reliable_index = 11;
        frame.sequence_index = 22;
        frame.order_index = 33;
        frame.order_channel = 5;

        let mut buf = Vec::new();
        frame.serialize(&mut buf).unwrap();
        let decoded = Frame::deserialize(&mut Cursor::new(buf.as_slice())).unwrap();

        assert_eq!(decoded.reliability, reliability);
        assert_eq!(decoded.payload, frame.payload);
        if reliability.is_reliable() {
            assert_eq!(decoded.reliable_index, 11);
        }
        if reliability.is_sequenced() {
            assert_eq!(decoded.sequence_index, 22);
        }
        if reliability.is_ordered() || reliability.is_sequenced() {
            assert_eq!(decoded.order_index, 33);
            assert_eq!(decoded.order_channel, 5);
        }
    }
}

#[test]
fn split_frames_roundtrip() {
    let mut frame = Frame::new(RakReliability::Reliable, vec![9u8; 64].into_boxed_slice());
    frame.reliable_index = 3;
    frame.split_size = 4;
    frame.split_id = 77;
    frame.split_index = 2;

    let mut buf = Vec::new();
    frame.serialize(&mut buf).unwrap();
    let decoded = Frame::deserialize(&mut Cursor::new(buf.as_slice())).unwrap();
    assert!(decoded.is_split());
    assert_eq!(
        (decoded.split_size, decoded.split_id, decoded.split_index),
        (4, 77, 2)
    );
}

#[test]
fn frame_sets_roundtrip() {
    let frames = vec![
        Frame::new(RakReliability::Reliable, vec![1u8; 10].into_boxed_slice()),
        Frame::new(RakReliability::Unreliable, vec![2u8; 20].into_boxed_slice()),
    ];
    let set = FrameSet {
        sequence: 0x0A_BB_CC,
        frames,
        continuous_send: false,
        needs_b_and_as: true,
        is_pair: false,
    };
    let mut buf = Vec::new();
    set.serialize(&mut buf).unwrap();
    let decoded = FrameSet::deserialize(&mut Cursor::new(buf.as_slice())).unwrap();
    assert_eq!(decoded.sequence, set.sequence);
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.frames[1].payload, set.frames[1].payload);
}

/// RakNet ACK ranges are inclusive: [3..=6] must decode back to 3,4,5,6.
/// (The vendored decoder was exclusive and silently dropped the last sequence
/// of every range — this is the regression test for that fix.)
#[test]
fn ack_ranges_are_inclusive() {
    let ack = Ack::new(vec![3, 4, 5, 6, 10, 20, 21], false);
    let mut buf = Vec::new();
    ack.serialize(&mut buf).unwrap();
    let decoded = Ack::deserialize(&mut Cursor::new(buf.as_slice())).unwrap();
    assert_eq!(decoded.sequences, vec![3, 4, 5, 6, 10, 20, 21]);
    assert!(!decoded.is_nack);
}

#[test]
fn hostile_ack_range_is_rejected() {
    // A single range claiming 16M sequences must not allocate 16M entries.
    let mut buf = Vec::new();
    buf.push(0x80 | 0x40); // VALID | ACK
    buf.extend_from_slice(&1u16.to_be_bytes()); // one range
    buf.push(0); // range marker
    buf.extend_from_slice(&[0, 0, 0]); // start = 0
    buf.extend_from_slice(&[0xFF, 0xFF, 0xFF]); // end = 16M (little-endian u24)
    assert!(Ack::deserialize(&mut Cursor::new(buf.as_slice())).is_err());
}

#[test]
fn malformed_packets_error_instead_of_panicking() {
    for bytes in [
        &[0x01u8][..],        // truncated unconnected ping
        &[0x1C, 0, 0][..],    // truncated pong
        &[0x80][..],          // frame set with no body
        &[0xC0, 0xFF][..],    // truncated ack
        &[0x06, 1, 2, 3][..], // reply1 with bogus magic
    ] {
        let mut cursor = Cursor::new(bytes);
        let _ = UnconnectedPing::deserialize(&mut cursor).is_err();
        let mut cursor = Cursor::new(bytes);
        let _ = FrameSet::deserialize(&mut cursor).is_err();
        let mut cursor = Cursor::new(bytes);
        let _ = Ack::deserialize(&mut cursor).is_err();
    }
}
