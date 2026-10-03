//! Read/write for both Bedrock NBT variants.
//!
//! - **Network** (packets): shorts LE, ints/longs ZigZag VarInt, floats LE,
//!   strings VarUInt-length-prefixed, list/array counts ZigZag VarInt.
//! - **`LittleEndian`** (LevelDB world storage): every scalar fixed-width LE,
//!   string length `u16` LE, list/array counts `i32` LE.
//!
//! Logic per pmmp `NetworkLittleEndianNbtSerializer` / `LittleEndianNbtSerializer`
//! and gophertunnel's `nbt` package.

use std::io::{Read, Write};

use crate::value::{Compound, List, Value, tag};

/// Which wire variant to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Packet form: VarInt integers, VarUInt string/array lengths.
    Network,
    /// World-storage form: fixed-width little-endian.
    LittleEndian,
}

/// Errors from NBT encoding/decoding.
#[derive(Debug, thiserror::Error)]
pub enum NbtError {
    /// Reader/writer failure (usually a truncated buffer).
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    /// A tag id had no known type.
    #[error("unknown tag id {0}")]
    UnknownTag(u8),
    /// A VarInt exceeded its maximum width.
    #[error("varint too long")]
    VarIntTooLong,
    /// A string was not valid UTF-8.
    #[error("invalid utf-8 in string")]
    InvalidUtf8,
    /// A length prefix was negative or beyond the safety cap.
    #[error("invalid length {0}")]
    BadLength(i64),
    /// Nesting exceeded the depth cap (stack-overflow guard).
    #[error("nbt nested too deeply")]
    TooDeep,
    /// The root tag was not a compound.
    #[error("root tag is not a compound")]
    RootNotCompound,
}

/// Largest array/string/list this decoder will allocate for.
const MAX_LEN: usize = 8 * 1024 * 1024;
/// Deepest compound/list nesting accepted.
const MAX_DEPTH: usize = 512;

/// Encodes a root compound (unnamed root, as Bedrock uses) into a new buffer.
pub fn to_bytes(root: &Compound, variant: Variant) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    // Writing to a Vec never fails.
    let _ = write_root(&mut out, root, variant);
    out
}

/// Decodes a root compound from a byte slice.
pub fn from_bytes(bytes: &[u8], variant: Variant) -> Result<Compound, NbtError> {
    read_root(&mut std::io::Cursor::new(bytes), variant)
}

/// Writes a root compound to a stream, advancing it (for embedding NBT in a
/// larger packet or LevelDB value).
pub fn write_root<W: Write>(w: &mut W, root: &Compound, variant: Variant) -> Result<(), NbtError> {
    // Bedrock's root is a named compound with an empty name.
    write_u8(w, tag::COMPOUND)?;
    write_string(w, "", variant)?;
    write_compound(w, root, variant)
}

/// Reads a root compound from a stream, advancing it past exactly one tag (so a
/// packet decoder can continue reading the fields after it).
pub fn read_root<R: Read>(r: &mut R, variant: Variant) -> Result<Compound, NbtError> {
    let tag = read_u8(r)?;
    if tag != tag::COMPOUND {
        return Err(NbtError::RootNotCompound);
    }
    let _name = read_string(r, variant)?;
    read_compound(r, variant, 0)
}

fn write_named<W: Write>(
    w: &mut W,
    name: &str,
    value: &Value,
    variant: Variant,
) -> Result<(), NbtError> {
    write_u8(w, value.tag_id())?;
    write_string(w, name, variant)?;
    write_payload(w, value, variant)
}

fn write_payload<W: Write>(w: &mut W, value: &Value, variant: Variant) -> Result<(), NbtError> {
    match value {
        Value::Byte(v) => write_u8(w, *v as u8),
        Value::Short(v) => write_i16(w, *v, variant),
        Value::Int(v) => write_i32(w, *v, variant),
        Value::Long(v) => write_i64(w, *v, variant),
        Value::Float(v) => Ok(w.write_all(&v.to_le_bytes())?),
        Value::Double(v) => Ok(w.write_all(&v.to_le_bytes())?),
        Value::ByteArray(bytes) => {
            write_len(w, bytes.len(), variant)?;
            Ok(w.write_all(bytes)?)
        }
        Value::String(s) => write_string(w, s, variant),
        Value::List(list) => write_list(w, list, variant),
        Value::Compound(c) => write_compound(w, c, variant),
        Value::IntArray(items) => {
            write_len(w, items.len(), variant)?;
            for &item in items {
                write_i32(w, item, variant)?;
            }
            Ok(())
        }
        Value::LongArray(items) => {
            write_len(w, items.len(), variant)?;
            for &item in items {
                write_i64(w, item, variant)?;
            }
            Ok(())
        }
    }
}

fn write_compound<W: Write>(w: &mut W, c: &Compound, variant: Variant) -> Result<(), NbtError> {
    for (name, value) in c {
        write_named(w, name, value, variant)?;
    }
    write_u8(w, tag::END)
}

fn write_list<W: Write>(w: &mut W, list: &List, variant: Variant) -> Result<(), NbtError> {
    write_u8(w, list.element_tag)?;
    write_len(w, list.items.len(), variant)?;
    for item in &list.items {
        write_payload(w, item, variant)?;
    }
    Ok(())
}

fn read_named<R: Read>(
    r: &mut R,
    variant: Variant,
    depth: usize,
) -> Result<Option<(String, Value)>, NbtError> {
    let tag = read_u8(r)?;
    if tag == tag::END {
        return Ok(None);
    }
    let name = read_string(r, variant)?;
    let value = read_payload(r, tag, variant, depth)?;
    Ok(Some((name, value)))
}

fn read_payload<R: Read>(
    r: &mut R,
    tag: u8,
    variant: Variant,
    depth: usize,
) -> Result<Value, NbtError> {
    if depth > MAX_DEPTH {
        return Err(NbtError::TooDeep);
    }
    Ok(match tag {
        tag::BYTE => Value::Byte(read_u8(r)? as i8),
        tag::SHORT => Value::Short(read_i16(r, variant)?),
        tag::INT => Value::Int(read_i32(r, variant)?),
        tag::LONG => Value::Long(read_i64(r, variant)?),
        tag::FLOAT => Value::Float(f32::from_le_bytes(read_array(r)?)),
        tag::DOUBLE => Value::Double(f64::from_le_bytes(read_array(r)?)),
        tag::BYTE_ARRAY => {
            let len = read_len(r, variant)?;
            let mut bytes = vec![0u8; len];
            r.read_exact(&mut bytes)?;
            Value::ByteArray(bytes)
        }
        tag::STRING => Value::String(read_string(r, variant)?),
        tag::LIST => Value::List(read_list(r, variant, depth + 1)?),
        tag::COMPOUND => Value::Compound(read_compound(r, variant, depth + 1)?),
        tag::INT_ARRAY => {
            let len = read_len(r, variant)?;
            let mut items = Vec::with_capacity(len.min(1024));
            for _ in 0..len {
                items.push(read_i32(r, variant)?);
            }
            Value::IntArray(items)
        }
        tag::LONG_ARRAY => {
            let len = read_len(r, variant)?;
            let mut items = Vec::with_capacity(len.min(1024));
            for _ in 0..len {
                items.push(read_i64(r, variant)?);
            }
            Value::LongArray(items)
        }
        other => return Err(NbtError::UnknownTag(other)),
    })
}

fn read_compound<R: Read>(r: &mut R, variant: Variant, depth: usize) -> Result<Compound, NbtError> {
    if depth > MAX_DEPTH {
        return Err(NbtError::TooDeep);
    }
    let mut map = Compound::new();
    while let Some((name, value)) = read_named(r, variant, depth)? {
        map.insert(name, value);
    }
    Ok(map)
}

fn read_list<R: Read>(r: &mut R, variant: Variant, depth: usize) -> Result<List, NbtError> {
    let element_tag = read_u8(r)?;
    let len = read_len(r, variant)?;
    if element_tag == tag::END && len > 0 {
        return Err(NbtError::UnknownTag(tag::END));
    }
    let mut items = Vec::with_capacity(len.min(1024));
    for _ in 0..len {
        items.push(read_payload(r, element_tag, variant, depth)?);
    }
    Ok(List { element_tag, items })
}

// ---- scalar helpers -------------------------------------------------------

fn write_u8<W: Write>(w: &mut W, v: u8) -> Result<(), NbtError> {
    Ok(w.write_all(&[v])?)
}

fn read_u8<R: Read>(r: &mut R) -> Result<u8, NbtError> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

fn read_array<R: Read, const N: usize>(r: &mut R) -> Result<[u8; N], NbtError> {
    let mut buf = [0u8; N];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

fn write_i16<W: Write>(w: &mut W, v: i16, _variant: Variant) -> Result<(), NbtError> {
    // Shorts are little-endian in both variants.
    Ok(w.write_all(&v.to_le_bytes())?)
}

fn read_i16<R: Read>(r: &mut R, _variant: Variant) -> Result<i16, NbtError> {
    Ok(i16::from_le_bytes(read_array(r)?))
}

fn write_i32<W: Write>(w: &mut W, v: i32, variant: Variant) -> Result<(), NbtError> {
    match variant {
        Variant::Network => write_zigzag32(w, v),
        Variant::LittleEndian => Ok(w.write_all(&v.to_le_bytes())?),
    }
}

fn read_i32<R: Read>(r: &mut R, variant: Variant) -> Result<i32, NbtError> {
    match variant {
        Variant::Network => read_zigzag32(r),
        Variant::LittleEndian => Ok(i32::from_le_bytes(read_array(r)?)),
    }
}

fn write_i64<W: Write>(w: &mut W, v: i64, variant: Variant) -> Result<(), NbtError> {
    match variant {
        Variant::Network => write_zigzag64(w, v),
        Variant::LittleEndian => Ok(w.write_all(&v.to_le_bytes())?),
    }
}

fn read_i64<R: Read>(r: &mut R, variant: Variant) -> Result<i64, NbtError> {
    match variant {
        Variant::Network => read_zigzag64(r),
        Variant::LittleEndian => Ok(i64::from_le_bytes(read_array(r)?)),
    }
}

fn write_len<W: Write>(w: &mut W, len: usize, variant: Variant) -> Result<(), NbtError> {
    match variant {
        // Counts are signed ZigZag VarInt in the network form.
        Variant::Network => write_zigzag32(w, i32::try_from(len).unwrap_or(i32::MAX)),
        Variant::LittleEndian => Ok(w.write_all(&(len as i32).to_le_bytes())?),
    }
}

fn read_len<R: Read>(r: &mut R, variant: Variant) -> Result<usize, NbtError> {
    let raw = match variant {
        Variant::Network => i64::from(read_zigzag32(r)?),
        Variant::LittleEndian => i64::from(i32::from_le_bytes(read_array(r)?)),
    };
    if raw < 0 || raw as usize > MAX_LEN {
        return Err(NbtError::BadLength(raw));
    }
    Ok(raw as usize)
}

fn write_string<W: Write>(w: &mut W, s: &str, variant: Variant) -> Result<(), NbtError> {
    match variant {
        Variant::Network => write_var_u32(w, s.len() as u32)?,
        Variant::LittleEndian => w.write_all(&(s.len() as u16).to_le_bytes())?,
    }
    Ok(w.write_all(s.as_bytes())?)
}

fn read_string<R: Read>(r: &mut R, variant: Variant) -> Result<String, NbtError> {
    let len = match variant {
        Variant::Network => read_var_u32(r)? as usize,
        Variant::LittleEndian => u16::from_le_bytes(read_array(r)?) as usize,
    };
    if len > MAX_LEN {
        return Err(NbtError::BadLength(len as i64));
    }
    let mut bytes = vec![0u8; len];
    r.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| NbtError::InvalidUtf8)
}

// ---- VarInt helpers -------------------------------------------------------

fn write_var_u32<W: Write>(w: &mut W, mut v: u32) -> Result<(), NbtError> {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        write_u8(w, byte)?;
        if v == 0 {
            return Ok(());
        }
    }
}

fn read_var_u32<R: Read>(r: &mut R) -> Result<u32, NbtError> {
    let mut value = 0u32;
    for i in 0..5 {
        let byte = read_u8(r)?;
        value |= u32::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(NbtError::VarIntTooLong)
}

fn write_var_u64<W: Write>(w: &mut W, mut v: u64) -> Result<(), NbtError> {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        write_u8(w, byte)?;
        if v == 0 {
            return Ok(());
        }
    }
}

fn read_var_u64<R: Read>(r: &mut R) -> Result<u64, NbtError> {
    let mut value = 0u64;
    for i in 0..10 {
        let byte = read_u8(r)?;
        value |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(NbtError::VarIntTooLong)
}

fn write_zigzag32<W: Write>(w: &mut W, v: i32) -> Result<(), NbtError> {
    write_var_u32(w, ((v << 1) ^ (v >> 31)) as u32)
}

fn read_zigzag32<R: Read>(r: &mut R) -> Result<i32, NbtError> {
    let raw = read_var_u32(r)?;
    Ok((raw >> 1) as i32 ^ -((raw & 1) as i32))
}

fn write_zigzag64<W: Write>(w: &mut W, v: i64) -> Result<(), NbtError> {
    write_var_u64(w, ((v << 1) ^ (v >> 63)) as u64)
}

fn read_zigzag64<R: Read>(r: &mut R) -> Result<i64, NbtError> {
    let raw = read_var_u64(r)?;
    Ok((raw >> 1) as i64 ^ -((raw & 1) as i64))
}
