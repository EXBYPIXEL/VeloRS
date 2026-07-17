//! Bedrock wire primitives: little-endian scalars, VarInts, strings.
//!
//! Encodings per pmmp/BedrockProtocol's BinaryStream usage, cross-checked with
//! Mojang's bedrock-protocol-docs: everything is little-endian except a handful
//! of legacy big-endian fields (the Login protocol version), VarInts are LEB128
//! with ZigZag for signed values, strings are VarUInt-length-prefixed UTF-8.

use std::io::{Read, Write};

/// Errors from wire encoding/decoding.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// Underlying reader/writer failure (usually unexpected end of buffer).
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    /// A VarInt ran past its maximum width.
    #[error("varint too long")]
    VarIntTooLong,
    /// A length prefix exceeded the configured safety cap.
    #[error("declared length {got} exceeds cap {cap} for {what}")]
    LengthCap {
        /// What was being decoded.
        what: &'static str,
        /// Declared length.
        got: usize,
        /// Maximum allowed.
        cap: usize,
    },
    /// String contents were not valid UTF-8.
    #[error("invalid utf-8 in string")]
    InvalidUtf8,
    /// An enum discriminant had no known mapping.
    #[error("unknown value {value} for {what}")]
    UnknownDiscriminant {
        /// Field being decoded.
        what: &'static str,
        /// Raw value found.
        value: i64,
    },
    /// An embedded NBT value failed to encode/decode.
    #[error("nbt: {0}")]
    Nbt(String),
}

/// Longest string this decoder will allocate for (Bedrock caps chat/skin data
/// well below this; anything larger is hostile).
pub const MAX_STRING_LEN: usize = 4 * 1024 * 1024;

/// A type with a Bedrock wire encoding.
pub trait ProtoCodec: Sized {
    /// Writes the wire form.
    fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError>;
    /// Reads the wire form.
    fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError>;
}

pub(crate) fn read_u8<R: Read>(r: &mut R) -> Result<u8, CodecError> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

pub(crate) fn write_u8<W: Write>(w: &mut W, v: u8) -> Result<(), CodecError> {
    Ok(w.write_all(&[v])?)
}

macro_rules! le_number {
    ($read:ident, $write:ident, $ty:ty) => {
        #[doc = concat!("Reads a little-endian `", stringify!($ty), "`.")]
        pub fn $read<R: Read>(r: &mut R) -> Result<$ty, CodecError> {
            let mut buf = [0u8; size_of::<$ty>()];
            r.read_exact(&mut buf)?;
            Ok(<$ty>::from_le_bytes(buf))
        }
        #[doc = concat!("Writes a little-endian `", stringify!($ty), "`.")]
        pub fn $write<W: Write>(w: &mut W, v: $ty) -> Result<(), CodecError> {
            Ok(w.write_all(&v.to_le_bytes())?)
        }
    };
}

le_number!(read_u16_le, write_u16_le, u16);
le_number!(read_i16_le, write_i16_le, i16);
le_number!(read_u32_le, write_u32_le, u32);
le_number!(read_i32_le, write_i32_le, i32);
le_number!(read_u64_le, write_u64_le, u64);
le_number!(read_i64_le, write_i64_le, i64);
le_number!(read_f32_le, write_f32_le, f32);
le_number!(read_f64_le, write_f64_le, f64);

/// Reads the legacy big-endian `i32` (Login/RequestNetworkSettings protocol field).
pub fn read_i32_be<R: Read>(r: &mut R) -> Result<i32, CodecError> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(i32::from_be_bytes(buf))
}

/// Writes the legacy big-endian `i32`.
pub fn write_i32_be<W: Write>(w: &mut W, v: i32) -> Result<(), CodecError> {
    Ok(w.write_all(&v.to_be_bytes())?)
}

/// Reads a bool byte.
pub fn read_bool<R: Read>(r: &mut R) -> Result<bool, CodecError> {
    Ok(read_u8(r)? != 0)
}

/// Writes a bool byte.
pub fn write_bool<W: Write>(w: &mut W, v: bool) -> Result<(), CodecError> {
    write_u8(w, u8::from(v))
}

/// Reads an unsigned LEB128 VarInt of at most `max_bytes` groups.
fn read_var_uint<R: Read>(r: &mut R, max_bytes: u32) -> Result<u64, CodecError> {
    let mut value: u64 = 0;
    for i in 0..max_bytes {
        let byte = read_u8(r)?;
        value |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(CodecError::VarIntTooLong)
}

fn write_var_uint<W: Write>(w: &mut W, mut value: u64) -> Result<(), CodecError> {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        write_u8(w, byte)?;
        if value == 0 {
            return Ok(());
        }
    }
}

/// Reads a VarUInt32.
pub fn read_var_u32<R: Read>(r: &mut R) -> Result<u32, CodecError> {
    Ok(read_var_uint(r, 5)? as u32)
}

/// Writes a VarUInt32.
pub fn write_var_u32<W: Write>(w: &mut W, v: u32) -> Result<(), CodecError> {
    write_var_uint(w, u64::from(v))
}

/// Reads a VarUInt64.
pub fn read_var_u64<R: Read>(r: &mut R) -> Result<u64, CodecError> {
    read_var_uint(r, 10)
}

/// Writes a VarUInt64.
pub fn write_var_u64<W: Write>(w: &mut W, v: u64) -> Result<(), CodecError> {
    write_var_uint(w, v)
}

/// Reads a ZigZag VarInt32.
pub fn read_var_i32<R: Read>(r: &mut R) -> Result<i32, CodecError> {
    let raw = read_var_u32(r)?;
    Ok((raw >> 1) as i32 ^ -((raw & 1) as i32))
}

/// Writes a ZigZag VarInt32.
pub fn write_var_i32<W: Write>(w: &mut W, v: i32) -> Result<(), CodecError> {
    write_var_u32(w, ((v << 1) ^ (v >> 31)) as u32)
}

/// Reads a ZigZag VarInt64.
pub fn read_var_i64<R: Read>(r: &mut R) -> Result<i64, CodecError> {
    let raw = read_var_u64(r)?;
    Ok((raw >> 1) as i64 ^ -((raw & 1) as i64))
}

/// Writes a ZigZag VarInt64.
pub fn write_var_i64<W: Write>(w: &mut W, v: i64) -> Result<(), CodecError> {
    write_var_u64(w, ((v << 1) ^ (v >> 63)) as u64)
}

/// Reads a VarUInt-length-prefixed UTF-8 string.
pub fn read_string<R: Read>(r: &mut R) -> Result<String, CodecError> {
    let bytes = read_byte_array(r, "string")?;
    String::from_utf8(bytes).map_err(|_| CodecError::InvalidUtf8)
}

/// Writes a VarUInt-length-prefixed UTF-8 string.
pub fn write_string<W: Write>(w: &mut W, v: &str) -> Result<(), CodecError> {
    write_var_u32(w, v.len() as u32)?;
    Ok(w.write_all(v.as_bytes())?)
}

/// Reads an `LE u32`-length-prefixed UTF-8 string (Login JWT fields).
pub fn read_little_string<R: Read>(r: &mut R) -> Result<String, CodecError> {
    let len = read_u32_le(r)? as usize;
    if len > MAX_STRING_LEN {
        return Err(CodecError::LengthCap {
            what: "little string",
            got: len,
            cap: MAX_STRING_LEN,
        });
    }
    let mut bytes = vec![0u8; len];
    r.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| CodecError::InvalidUtf8)
}

/// Writes an `LE u32`-length-prefixed UTF-8 string.
pub fn write_little_string<W: Write>(w: &mut W, v: &str) -> Result<(), CodecError> {
    write_u32_le(w, v.len() as u32)?;
    Ok(w.write_all(v.as_bytes())?)
}

/// Reads a VarUInt-length-prefixed byte array with a safety cap.
pub fn read_byte_array<R: Read>(r: &mut R, what: &'static str) -> Result<Vec<u8>, CodecError> {
    let len = read_var_u32(r)? as usize;
    if len > MAX_STRING_LEN {
        return Err(CodecError::LengthCap {
            what,
            got: len,
            cap: MAX_STRING_LEN,
        });
    }
    let mut bytes = vec![0u8; len];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Writes a network-NBT root compound inline (self-delimiting, no length prefix).
pub fn write_nbt<W: Write>(w: &mut W, root: &velors_nbt::Compound) -> Result<(), CodecError> {
    velors_nbt::write_root(w, root, velors_nbt::Variant::Network).map_err(nbt_err)
}

/// Reads a network-NBT root compound inline, advancing past exactly one tag.
pub fn read_nbt<R: Read>(r: &mut R) -> Result<velors_nbt::Compound, CodecError> {
    velors_nbt::read_root(r, velors_nbt::Variant::Network).map_err(nbt_err)
}

fn nbt_err(err: velors_nbt::NbtError) -> CodecError {
    match err {
        velors_nbt::NbtError::Io(e) => CodecError::Io(e),
        other => CodecError::Nbt(other.to_string()),
    }
}

/// Reads a UUID (two big-endian u64 halves, per Bedrock's UUID encoding).
pub fn read_uuid<R: Read>(r: &mut R) -> Result<uuid::Uuid, CodecError> {
    let mut bytes = [0u8; 16];
    r.read_exact(&mut bytes)?;
    Ok(uuid::Uuid::from_bytes(bytes))
}

/// Writes a UUID.
pub fn write_uuid<W: Write>(w: &mut W, v: &uuid::Uuid) -> Result<(), CodecError> {
    Ok(w.write_all(v.as_bytes())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn var_u32_roundtrips_boundaries() {
        for v in [0u32, 1, 127, 128, 16_383, 16_384, u32::MAX] {
            let mut buf = Vec::new();
            write_var_u32(&mut buf, v).unwrap();
            assert_eq!(read_var_u32(&mut Cursor::new(&buf)).unwrap(), v);
        }
    }

    #[test]
    fn zigzag_roundtrips_negatives() {
        for v in [0i32, -1, 1, i32::MIN, i32::MAX, -123_456] {
            let mut buf = Vec::new();
            write_var_i32(&mut buf, v).unwrap();
            assert_eq!(read_var_i32(&mut Cursor::new(&buf)).unwrap(), v);
        }
        for v in [0i64, -1, i64::MIN, i64::MAX] {
            let mut buf = Vec::new();
            write_var_i64(&mut buf, v).unwrap();
            assert_eq!(read_var_i64(&mut Cursor::new(&buf)).unwrap(), v);
        }
    }

    #[test]
    fn overlong_varint_is_rejected() {
        let buf = [0xFFu8; 6];
        assert!(matches!(
            read_var_u32(&mut Cursor::new(&buf)),
            Err(CodecError::VarIntTooLong)
        ));
    }

    #[test]
    fn strings_roundtrip() {
        let mut buf = Vec::new();
        write_string(&mut buf, "velors ✓").unwrap();
        assert_eq!(read_string(&mut Cursor::new(&buf)).unwrap(), "velors ✓");

        let mut buf = Vec::new();
        write_little_string(&mut buf, "jwt.header.payload").unwrap();
        assert_eq!(
            read_little_string(&mut Cursor::new(&buf)).unwrap(),
            "jwt.header.payload"
        );
    }

    #[test]
    fn hostile_length_prefix_is_capped() {
        let mut buf = Vec::new();
        write_var_u32(&mut buf, u32::MAX).unwrap();
        assert!(matches!(
            read_byte_array(&mut Cursor::new(&buf), "test"),
            Err(CodecError::LengthCap { .. })
        ));
    }
}
