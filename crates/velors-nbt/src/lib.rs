//! Bedrock NBT: the little-endian (world-storage) and network (packet) variants.
//!
//! Both share the [`Value`] model; [`codec::Variant`] selects the wire form.
//! Formats follow pmmp's NBT serializers and gophertunnel's `nbt` package.
//! Compounds are `BTreeMap`-backed, so encoding is deterministic — required for
//! the StartGame block-palette checksum and for diff-based world saves.

#![deny(missing_docs)]

mod codec;
mod value;

pub use codec::{NbtError, Variant, from_bytes, read_root, to_bytes, write_root};
pub use value::{Compound, List, Value, tag};

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Compound {
        compound! {
            "byte" => Value::Byte(-5),
            "short" => Value::Short(-1234),
            "int" => Value::Int(-70_000),
            "long" => Value::Long(-9_000_000_000),
            "float" => Value::Float(1.5),
            "double" => Value::Double(-2.25),
            "string" => Value::String("velors ✓".into()),
            "bytes" => Value::ByteArray(vec![1, 2, 3, 255]),
            "ints" => Value::IntArray(vec![-1, 0, 1, 100_000]),
            "longs" => Value::LongArray(vec![-1, 9_000_000_000]),
            "list" => Value::List(List::of(vec![Value::Int(1), Value::Int(2), Value::Int(3)])),
            "empty_list" => Value::List(List::empty(tag::STRING)),
            "nested" => Value::Compound(compound! {
                "flag" => Value::Byte(1),
                "name" => Value::String("inner".into()),
            }),
        }
    }

    #[test]
    fn network_variant_roundtrips() {
        let root = sample();
        let bytes = to_bytes(&root, Variant::Network);
        assert_eq!(from_bytes(&bytes, Variant::Network).unwrap(), root);
    }

    #[test]
    fn little_endian_variant_roundtrips() {
        let root = sample();
        let bytes = to_bytes(&root, Variant::LittleEndian);
        assert_eq!(from_bytes(&bytes, Variant::LittleEndian).unwrap(), root);
    }

    #[test]
    fn variants_produce_different_bytes() {
        let root = compound! { "n" => Value::Int(300) };
        // 300 zigzags to a 2-byte VarInt in network form, 4 bytes fixed in LE.
        assert_ne!(
            to_bytes(&root, Variant::Network),
            to_bytes(&root, Variant::LittleEndian)
        );
    }

    #[test]
    fn empty_compound_roundtrips() {
        let root = Compound::new();
        for variant in [Variant::Network, Variant::LittleEndian] {
            let bytes = to_bytes(&root, variant);
            assert_eq!(from_bytes(&bytes, variant).unwrap(), root);
        }
    }

    #[test]
    fn truncated_input_errors_without_panicking() {
        let bytes = to_bytes(&sample(), Variant::Network);
        for cut in 0..bytes.len() {
            // Any prefix must return an error, never panic.
            let _ = from_bytes(&bytes[..cut], Variant::Network);
        }
    }

    #[test]
    fn non_compound_root_is_rejected() {
        assert!(matches!(
            from_bytes(&[tag::INT], Variant::Network),
            Err(NbtError::RootNotCompound)
        ));
    }

    #[test]
    fn deterministic_key_order() {
        let a = compound! { "z" => Value::Int(1), "a" => Value::Int(2), "m" => Value::Int(3) };
        let b = compound! { "a" => Value::Int(2), "m" => Value::Int(3), "z" => Value::Int(1) };
        assert_eq!(
            to_bytes(&a, Variant::Network),
            to_bytes(&b, Variant::Network)
        );
    }
}
