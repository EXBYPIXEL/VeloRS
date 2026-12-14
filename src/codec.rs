//! Bedrock binary primitives (protocol 766), byte-compatible with server.py.

#[derive(Default, Clone)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new() -> Self { Self(Vec::with_capacity(256)) }
    pub fn with_capacity(c: usize) -> Self { Self(Vec::with_capacity(c)) }
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self { self.0.extend_from_slice(b); self }
    pub fn u8(&mut self, v: u8) -> &mut Self { self.0.push(v); self }
    pub fn bool(&mut self, v: bool) -> &mut Self { self.u8(v as u8) }
    pub fn varuint(&mut self, mut n: u64) -> &mut Self {
        loop {
            let b = (n & 0x7F) as u8;
            n >>= 7;
            if n != 0 { self.0.push(b | 0x80); } else { self.0.push(b); return self; }
        }
    }
    pub fn varint(&mut self, n: i64) -> &mut Self {
        self.varuint(((n << 1) ^ (n >> 63)) as u64)
    }
    pub fn string(&mut self, s: &str) -> &mut Self {
        self.varuint(s.len() as u64);
        self.bytes(s.as_bytes())
    }
    pub fn le16(&mut self, v: u16) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei16(&mut self, v: i16) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn le32(&mut self, v: u32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei32(&mut self, v: i32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn le64(&mut self, v: u64) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lei64(&mut self, v: i64) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn lef32(&mut self, v: f32) -> &mut Self { self.bytes(&v.to_le_bytes()) }
    pub fn be16(&mut self, v: u16) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn be32(&mut self, v: u32) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn be64(&mut self, v: u64) -> &mut Self { self.bytes(&v.to_be_bytes()) }
    pub fn uuid(&mut self, u: &[u8; 16]) -> &mut Self {
        let mut a = [0u8; 8]; a.copy_from_slice(&u[0..8]); a.reverse();
        let mut b = [0u8; 8]; b.copy_from_slice(&u[8..16]); b.reverse();
        self.bytes(&a); self.bytes(&b)
    }
    pub fn block_pos(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
        self.varint(x as i64);
        self.varuint((y as u32) as u64);
        self.varint(z as i64)
    }
    pub fn signed_block_pos(&mut self, x: i32, y: i32, z: i32) -> &mut Self {
        self.varint(x as i64); self.varint(y as i64); self.varint(z as i64)
    }
    pub fn vec3(&mut self, x: f32, y: f32, z: f32) -> &mut Self {
        self.lef32(x); self.lef32(y); self.lef32(z)
    }
    pub fn packet(&mut self, pid: u64) -> &mut Self { self.varuint(pid) }
    pub fn finish(self) -> Vec<u8> { self.0 }
}

pub struct Reader<'a> { pub buf: &'a [u8], pub pos: usize }

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    pub fn remaining(&self) -> usize { self.buf.len().saturating_sub(self.pos) }
    pub fn u8(&mut self) -> Option<u8> {
        let v = *self.buf.get(self.pos)?; self.pos += 1; Some(v)
    }
    pub fn bool(&mut self) -> Option<bool> { Some(self.u8()? != 0) }
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.buf.get(self.pos..self.pos + n)?; self.pos += n; Some(s)
    }
    pub fn varuint(&mut self) -> Option<u64> {
        let mut result: u64 = 0;
        let mut shift = 0u32;
        loop {
            let b = self.u8()?;
            result |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 { return Some(result); }
            shift += 7;
            if shift > 70 { return None; }
        }
    }
    pub fn varint(&mut self) -> Option<i64> {
        let v = self.varuint()?;
        Some(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
    pub fn string(&mut self) -> Option<String> {
        let ln = self.varuint()? as usize;
        let b = self.bytes(ln)?;
        Some(String::from_utf8_lossy(b).into_owned())
    }
    pub fn le16(&mut self) -> Option<u16> { Some(u16::from_le_bytes(self.bytes(2)?.try_into().ok()?)) }
    pub fn lei16(&mut self) -> Option<i16> { Some(i16::from_le_bytes(self.bytes(2)?.try_into().ok()?)) }
    pub fn le32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?)) }
    pub fn lei32(&mut self) -> Option<i32> { Some(i32::from_le_bytes(self.bytes(4)?.try_into().ok()?)) }
    pub fn le64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.bytes(8)?.try_into().ok()?)) }
    pub fn lei64(&mut self) -> Option<i64> { Some(i64::from_le_bytes(self.bytes(8)?.try_into().ok()?)) }
    pub fn lef32(&mut self) -> Option<f32> { Some(f32::from_le_bytes(self.bytes(4)?.try_into().ok()?)) }
    pub fn be16(&mut self) -> Option<u16> { Some(u16::from_be_bytes(self.bytes(2)?.try_into().ok()?)) }
    pub fn be32(&mut self) -> Option<u32> { Some(u32::from_be_bytes(self.bytes(4)?.try_into().ok()?)) }
    pub fn be64(&mut self) -> Option<u64> { Some(u64::from_be_bytes(self.bytes(8)?.try_into().ok()?)) }
    pub fn block_pos(&mut self) -> Option<(i32, i32, i32)> {
        let x = self.varint()? as i32;
        let y = self.varuint()? as u32 as i32;
        let z = self.varint()? as i32;
        Some((x, y, z))
    }
    pub fn signed_block_pos(&mut self) -> Option<(i32, i32, i32)> {
        Some((self.varint()? as i32, self.varint()? as i32, self.varint()? as i32))
    }
    pub fn vec3(&mut self) -> Option<(f32, f32, f32)> {
        Some((self.lef32()?, self.lef32()?, self.lef32()?))
    }
}

pub const EMPTY_NBT: &[u8] = &[0x0A, 0x00, 0x00];

fn nbt_string(w: &mut Vec<u8>, s: &str) {
    w.extend_from_slice(&(s.len() as u16).to_le_bytes());
    w.extend_from_slice(s.as_bytes());
}

/// FNV-1a 32 hash of the block state's little-endian NBT = runtime ID.
/// states: (name, tag, encoded value bytes), sorted by name like Python.
pub fn block_hash(name: &str, states: &[(String, u8, Vec<u8>)]) -> i32 {
    let mut data: Vec<u8> = Vec::with_capacity(64);
    data.extend_from_slice(&[0x0A, 0x00, 0x00]);
    data.push(0x08); nbt_string(&mut data, "name"); nbt_string(&mut data, name);
    data.push(0x0A); nbt_string(&mut data, "states");
    let mut sorted: Vec<_> = states.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, tag, val) in sorted {
        data.push(*tag); nbt_string(&mut data, k); data.extend_from_slice(val);
    }
    data.extend_from_slice(&[0x00, 0x00]);
    let mut h: u32 = 0x811C_9DC5;
    for byte in data {
        h ^= byte as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h as i32
}

pub fn state_str(v: &str) -> (u8, Vec<u8>) {
    let mut b = Vec::new(); nbt_string(&mut b, v); (8, b)
}
pub fn state_byte(v: i64) -> (u8, Vec<u8>) { (1, vec![(v & 0xFF) as u8]) }
pub fn state_int(v: i64) -> (u8, Vec<u8>) { (3, (v as i32).to_le_bytes().to_vec()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_hashes() {
        assert_eq!(block_hash("minecraft:stone", &[]), -2144268767);
    }
    #[test]
    fn varint_roundtrip() {
        for v in [0i64, 1, -1, 63, -64, 123456, -123456, i64::MAX / 2] {
            let mut w = Writer::new(); w.varint(v);
            let b = w.finish();
            let mut r = Reader::new(&b);
            assert_eq!(r.varint(), Some(v));
        }
    }
}
