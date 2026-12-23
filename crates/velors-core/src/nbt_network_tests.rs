use super::*;

#[test]
fn network_methods_match_engine_bytes_and_leave_trailing_data() {
    let tag = Tag::compound([
        ("a", Tag::Byte(1)),
        ("b", Tag::String("x".into())),
        ("c", Tag::IntArray(vec![1, 2])),
    ]);
    let mut bytes = tag.to_network_bytes().unwrap();
    assert_eq!(
        bytes,
        [
            10, 1, 0, 1, b'a', 1, 8, 0, 1, b'b', 0, 1, b'x', 11, 0, 1, b'c', 0, 0, 0, 2, 0, 0, 0,
            1, 0, 0, 0, 2, 0
        ]
    );
    assert_eq!(bytes, write_network(&tag, Limits::default()).unwrap());
    // Vanilla 26.3 NbtIo.readAnyTag reports 325: 48 compound +
    // 3*(28 + 2*1 + 36) keys/entries + 9 byte + (36+2) string + (24+8) array.
    assert!(Tag::from_network_bytes(&bytes, Some(325)).is_ok());
    assert!(Tag::from_network_bytes(&bytes, Some(324)).is_err());
    let len = bytes.len();
    let (decoded, consumed) = Tag::from_network_bytes(&bytes, None).unwrap();
    assert_eq!((&decoded, consumed), (&tag, len));
    for end in 0..len {
        assert!(Tag::from_network_bytes(&bytes[..end], None).is_err());
    }
    bytes.extend([0xab, 0xcd]);
    assert_eq!(Tag::from_network_bytes(&bytes, None).unwrap(), (tag, len));
    assert_eq!(Tag::End.to_network_bytes().unwrap(), [0]);
    assert_eq!(
        Tag::from_network_bytes(&[0, 123], Some(0)).unwrap(),
        (Tag::End, 1)
    );
}

#[test]
fn network_quota_counts_heap_not_wire_bytes() {
    // ByteArrayTag: 24 bytes overhead + n bytes; exactly default quota + 1.
    // Build the wire form directly and reuse it for the over/exact cases:
    // the reader quota is under test here, so no source tag or writer pass
    // needs a second 2 MiB copy. Sentinels at both ends prove the payload
    // was copied, not merely zero-filled to the declared length.
    let payload_len = NETWORK_NBT_QUOTA as usize - 24 + 1;
    let mut bytes = vec![0; 5 + payload_len];
    bytes[0] = 7;
    bytes[1..5].copy_from_slice(&(payload_len as i32).to_be_bytes());
    bytes[5] = 0xab;
    *bytes.last_mut().unwrap() = 0xcd;
    assert_eq!(
        Tag::from_network_bytes(&bytes, None).unwrap_err().reason,
        "heap quota exceeded"
    );
    let (decoded, consumed) =
        Tag::from_network_bytes(&bytes, Some(NETWORK_NBT_QUOTA + 1)).unwrap();
    assert_eq!(consumed, bytes.len());
    assert!(matches!(
        decoded,
        Tag::ByteArray(ref values)
            if values.len() == payload_len
                && values.first() == Some(&0xab)
                && values.last() == Some(&0xcd)
                && values[1..payload_len - 1].iter().all(|&value| value == 0)
    ));
    drop(decoded);
    bytes.pop();
    bytes[1..5].copy_from_slice(&((payload_len - 1) as i32).to_be_bytes());
    let (decoded, consumed) = Tag::from_network_bytes(&bytes, None).unwrap();
    assert_eq!(consumed, bytes.len());
    assert!(matches!(
        decoded,
        Tag::ByteArray(ref values)
            if values.len() == payload_len - 1 && values.first() == Some(&0xab)
    ));
    // Compound 48 + key (28 + 2 UTF-16 units) + entry 36 + String (36 + 2).
    let bytes = Tag::compound([("a", Tag::String("x".into()))])
        .to_network_bytes()
        .unwrap();
    assert!(Tag::from_network_bytes(&bytes, Some(152)).is_ok());
    assert!(Tag::from_network_bytes(&bytes, Some(151)).is_err());
}

#[test]
fn network_depth_512_and_malformed_inputs() {
    for compound in [false, true] {
        let mut tag = Tag::Int(1);
        for _ in 0..512 {
            tag = if compound {
                Tag::compound([("x", tag)])
            } else {
                Tag::List(vec![tag])
            };
        }
        let bytes = tag.to_network_bytes().unwrap();
        assert_eq!(Tag::from_network_bytes(&bytes, None).unwrap().0, tag);
        let deeper = if compound {
            Tag::compound([("x", tag)])
        } else {
            Tag::List(vec![tag])
        };
        assert!(deeper.to_network_bytes().is_err());
        let bytes = write_network(
            &deeper,
            Limits {
                max_depth: 513,
                ..Limits::default()
            },
        )
        .unwrap();
        assert_eq!(
            Tag::from_network_bytes(&bytes, None).unwrap_err().reason,
            "depth limit exceeded"
        );
    }
    for bytes in [
        &[13][..],
        &[7, 255, 255, 255, 255],
        &[8, 0, 1, 192],
        &[9, 0, 0, 0, 0, 1],
    ] {
        assert!(Tag::from_network_bytes(bytes, None).is_err());
    }
}

#[test]
fn network_all_variants_and_java_strings_reuse_engine_codec() {
    let tags = [
        Tag::End,
        Tag::Byte(-1),
        Tag::Short(-2),
        Tag::Int(-3),
        Tag::Long(-4),
        Tag::Float(0xff80_0001),
        Tag::Double(0x7ff0_0000_0000_0001),
        Tag::ByteArray(vec![1, 2]),
        Tag::IntArray(vec![-1, 2]),
        Tag::LongArray(vec![-1, 2]),
        Tag::String(JavaString(vec![0, 0xd800, 0xdc00, 0xdfff])),
        Tag::List(vec![Tag::Int(1), Tag::Byte(2)]),
        Tag::compound([("x", Tag::Int(7))]),
    ];
    for tag in tags {
        let bytes = tag.to_network_bytes().unwrap();
        assert_eq!(bytes, write_network(&tag, Limits::default()).unwrap());
        assert_eq!(
            Tag::from_network_bytes(&bytes, None).unwrap(),
            (tag, bytes.len())
        );
    }
    let bytes = [10, 1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0];
    // 48 compound + 2 * (28 + 2 key + 9 byte) + 36 for one distinct key.
    assert_eq!(
        Tag::from_network_bytes(&bytes, Some(162)).unwrap().0,
        Tag::compound([("x", Tag::Byte(2))])
    );
    assert!(Tag::from_network_bytes(&bytes, Some(161)).is_err());
    let bytes = Tag::String(JavaString(vec![0, 0xd800]))
        .to_network_bytes()
        .unwrap();
    // UTF-16 units, not the 5 modified UTF-8 bytes: 36 + 2 * 2.
    assert!(Tag::from_network_bytes(&bytes, Some(40)).is_ok());
    assert!(Tag::from_network_bytes(&bytes, Some(39)).is_err());
    assert!(
        Tag::String(JavaString(vec![0; 32768]))
            .to_network_bytes()
            .is_err()
    );
    // Exactly 65535 modified-UTF-8 bytes is representable: each NUL takes
    // two bytes and the final ASCII unit one. Its heap charge counts the
    // 32768 UTF-16 units, not the 65535 wire bytes.
    let mut units = vec![0; 32767];
    units.push(u16::from(b'a'));
    let tag = Tag::String(JavaString(units));
    let bytes = tag.to_network_bytes().unwrap();
    assert_eq!(&bytes[..3], [8, 0xff, 0xff]);
    assert_eq!(bytes.len(), 1 + 2 + 65535);
    assert_eq!(
        Tag::from_network_bytes(&bytes, Some(36 + 2 * 32768)).unwrap(),
        (tag, bytes.len())
    );
    assert_eq!(
        Tag::from_network_bytes(&bytes, Some(36 + 2 * 32768 - 1))
            .unwrap_err()
            .reason,
        "heap quota exceeded"
    );
}

#[test]
fn network_wrapper_shaped_compounds_survive_lists_and_end_is_refused() {
    // A genuine compound holding only the empty key has the same shape as
    // the synthetic wrapper a mixed list uses; neither a homogeneous nor a
    // mixed list may lose that layer on the round trip.
    let wrapper_shaped = Tag::compound([("", Tag::Int(7))]);
    for tag in [
        Tag::List(vec![wrapper_shaped.clone(), wrapper_shaped.clone()]),
        Tag::List(vec![Tag::Int(1), wrapper_shaped.clone()]),
        Tag::List(vec![Tag::compound([("", wrapper_shaped)])]),
    ] {
        let bytes = tag.to_network_bytes().unwrap();
        assert_eq!(
            Tag::from_network_bytes(&bytes, None).unwrap(),
            (tag, bytes.len())
        );
    }
    // End is only the root null marker / compound terminator, never a value.
    assert_eq!(
        Tag::List(vec![Tag::End]).to_network_bytes().unwrap_err().reason,
        "End cannot be a list element"
    );
    assert_eq!(
        Tag::List(vec![Tag::Int(1), Tag::End])
            .to_network_bytes()
            .unwrap_err()
            .reason,
        "End cannot be a list element"
    );
    assert_eq!(
        Tag::compound([("x", Tag::End)])
            .to_network_bytes()
            .unwrap_err()
            .reason,
        "End cannot be a named value"
    );
}

#[test]
fn network_collection_lengths_types_and_heap_charges_are_exact() {
    // Negative lengths are refused for every collection kind, before any
    // allocation sized by the declared length.
    for id in [7, 11, 12] {
        for count in [-1_i32, i32::MIN] {
            let mut bytes = vec![id];
            bytes.extend_from_slice(&count.to_be_bytes());
            assert_eq!(
                Tag::from_network_bytes(&bytes, None).unwrap_err().reason,
                "negative collection length"
            );
        }
    }
    for count in [-1_i32, i32::MIN] {
        let mut bytes = vec![9, 1];
        bytes.extend_from_slice(&count.to_be_bytes());
        assert_eq!(
            Tag::from_network_bytes(&bytes, None).unwrap_err().reason,
            "negative collection length"
        );
    }
    // Positive lengths whose fixed charge alone exceeds the default
    // quota are refused from the header, with no body present and no
    // allocation sized by the declared count. The charges also exceed
    // i32, so a wrapping 32-bit charge computation cannot slip through:
    // IntArray 24 + 4*n, LongArray 24 + 8*n, List 36 + 4*n slots.
    for bytes in [
        &[11, 0x7f, 0xff, 0xff, 0xff][..],
        &[12, 0x7f, 0xff, 0xff, 0xff][..],
        &[9, 1, 0x7f, 0xff, 0xff, 0xff][..],
    ] {
        assert_eq!(
            Tag::from_network_bytes(bytes, None).unwrap_err().reason,
            "heap quota exceeded",
            "{bytes:?}"
        );
    }
    // Declared bodies that the input cannot hold, invalid list element
    // types (including End with elements, and an unknown type even when
    // empty), an unknown compound entry, and unterminated compounds.
    for bytes in [
        &[7, 0x7f, 0xff, 0xff, 0xff][..],
        &[7, 0, 0, 0, 1][..],
        &[8, 0, 2, b'x'][..],
        &[11, 0, 0, 0, 1, 0, 0][..],
        &[12, 0, 0, 0, 1, 0, 0, 0, 0][..],
        &[9, 1, 0, 0, 0, 2, 1][..],
        &[9, 0, 0, 0, 0, 1][..],
        &[9, 13, 0, 0, 0, 0][..],
        &[10, 13, 0, 1, b'x', 0][..],
        &[10][..],
        &[10, 1, 0, 1, b'x', 1][..],
    ] {
        assert!(Tag::from_network_bytes(bytes, None).is_err(), "{bytes:?}");
    }
    assert_eq!(
        Tag::from_network_bytes(&[9, 13, 0, 0, 0, 0], None)
            .unwrap_err()
            .reason,
        "invalid list element type"
    );

    // Exact NbtAccounter charges: arrays pay 24 + element bytes, a list
    // pays 36 + 4 per slot plus each element, empty containers/strings pay
    // only their fixed charge.
    for (tag, quota) in [
        (Tag::ByteArray(Vec::new()), 24),
        (Tag::IntArray(vec![0; 3]), 24 + 4 * 3),
        (Tag::LongArray(vec![0; 3]), 24 + 8 * 3),
        (Tag::String(JavaString::default()), 36),
        (Tag::List(Vec::new()), 36),
        (Tag::List(vec![Tag::Byte(1), Tag::Byte(2)]), 36 + 4 * 2 + 9 * 2),
        (Tag::Compound(Compound::default()), 48),
    ] {
        let bytes = tag.to_network_bytes().unwrap();
        assert_eq!(
            Tag::from_network_bytes(&bytes, Some(quota)).unwrap(),
            (tag, bytes.len())
        );
        assert_eq!(
            Tag::from_network_bytes(&bytes, Some(quota - 1))
                .unwrap_err()
                .reason,
            "heap quota exceeded"
        );
    }

    // The network writer keeps negative-zero bits on the wire; loading
    // normalizes them to positive zero, as vanilla's valueOf factories do.
    assert_eq!(
        Tag::Float(0x8000_0000).to_network_bytes().unwrap(),
        [5, 0x80, 0, 0, 0]
    );
    assert_eq!(
        Tag::from_network_bytes(&[5, 0x80, 0, 0, 0], None).unwrap().0,
        Tag::Float(0)
    );
    assert_eq!(
        Tag::Double(0x8000_0000_0000_0000).to_network_bytes().unwrap(),
        [6, 0x80, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        Tag::from_network_bytes(&[6, 0x80, 0, 0, 0, 0, 0, 0, 0], None)
            .unwrap()
            .0,
        Tag::Double(0)
    );
}

#[test]
fn network_scalar_lists_charge_exactly_and_normalize_negative_zero() {
    // Fixed-width scalar lists decode through a fast path that repeats
    // the per-element heap charges and the Float/Double negative-zero
    // normalization; only Byte lists were pinned above, so a charge or
    // normalization slip in the other widths would pass unnoticed.
    // Charge: list 36 + 4 per slot + each element (Short 10, Int/Float
    // 12, Long/Double 16). NaN payloads survive, negative zero does not.
    for (bytes, tag, quota) in [
        (
            &[9, 2, 0, 0, 0, 2, 0xff, 0xfe, 0, 3][..],
            Tag::List(vec![Tag::Short(-2), Tag::Short(3)]),
            36 + 4 * 2 + 10 * 2,
        ),
        (
            &[9, 3, 0, 0, 0, 2, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 2][..],
            Tag::List(vec![Tag::Int(-1), Tag::Int(2)]),
            36 + 4 * 2 + 12 * 2,
        ),
        (
            &[
                9, 4, 0, 0, 0, 2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0,
                0, 0, 2,
            ][..],
            Tag::List(vec![Tag::Long(-1), Tag::Long(2)]),
            36 + 4 * 2 + 16 * 2,
        ),
        (
            &[9, 5, 0, 0, 0, 2, 0x80, 0, 0, 0, 0xff, 0x80, 0, 1][..],
            Tag::List(vec![Tag::Float(0), Tag::Float(0xff80_0001)]),
            36 + 4 * 2 + 12 * 2,
        ),
        (
            &[
                9, 6, 0, 0, 0, 2, 0x80, 0, 0, 0, 0, 0, 0, 0, 0x7f, 0xf0, 0, 0, 0, 0, 0, 1,
            ][..],
            Tag::List(vec![Tag::Double(0), Tag::Double(0x7ff0_0000_0000_0001)]),
            36 + 4 * 2 + 16 * 2,
        ),
    ] {
        assert_eq!(
            Tag::from_network_bytes(bytes, Some(quota)).unwrap(),
            (tag, bytes.len()),
            "{bytes:?}"
        );
        assert_eq!(
            Tag::from_network_bytes(bytes, Some(quota - 1))
                .unwrap_err()
                .reason,
            "heap quota exceeded",
            "{bytes:?}"
        );
    }
    // A quota that runs out inside the list leaves the fast path for the
    // per-element loop, so the error lands where that loop reports it:
    // after the 6-byte header and the first Float, at the second entry.
    let error = Tag::from_network_bytes(
        &[9, 5, 0, 0, 0, 2, 0x80, 0, 0, 0, 0xff, 0x80, 0, 1],
        Some(36 + 4 * 2 + 12 * 2 - 1),
    )
    .unwrap_err();
    assert_eq!((error.offset, error.reason), (10, "heap quota exceeded"));
}
