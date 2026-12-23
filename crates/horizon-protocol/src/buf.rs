//! Minimal big-endian / varint buffer for the shim (see crate docs).
//! Only the operations the verbatim `commands.rs` and `horizon-command`'s
//! tests name; semantics follow vanilla's `FriendlyByteBuf` for those.

use crate::{Error, Result};

pub trait Codec<T> {
    fn read(r: &mut Reader) -> Result<T>;
    fn write(v: &T, w: &mut Writer);
}

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }
    pub fn position(&self) -> usize {
        self.pos
    }
    pub fn since(&self, start: usize) -> &'a [u8] {
        &self.data[start..self.pos]
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or_else(|| Error::new("unexpected end of packet"))?;
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn varint(&mut self) -> Result<i32> {
        let mut value: u32 = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.u8()?;
            value |= u32::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value as i32);
            }
        }
        Err(Error::new("varint too long"))
    }
    /// A varint count bounded by `max` (upstream charges allocation by it).
    pub fn count(&mut self, max: usize) -> Result<usize> {
        let n = self.varint()?;
        usize::try_from(n)
            .ok()
            .filter(|&n| n <= max)
            .ok_or_else(|| Error::new("count out of bounds"))
    }
    pub fn vec_for<T>(&mut self, n: usize) -> Result<Vec<T>> {
        let _ = self;
        Ok(Vec::with_capacity(n.min(1024)))
    }
    /// Upstream grows a charged vector as elements arrive; the shim's
    /// vectors are ordinary, so this only reserves.
    pub fn grow_charged<T>(vec: &mut Vec<T>, _count: usize) {
        if vec.len() == vec.capacity() {
            vec.reserve(1);
        }
    }
    pub fn string(&mut self, max_chars: usize) -> Result<String> {
        // Vanilla `readUtf(max)` counts UTF-16 code units, not Unicode
        // scalars: at most 3 UTF-8 bytes per unit (a supplementary-plane
        // scalar is 4 bytes but 2 units), hence the `max_chars * 3` byte
        // bound. Counting `chars()` here would accept strings vanilla
        // rejects (e.g. two emoji = 4 units under a limit of 3).
        let len = self.count(max_chars.saturating_mul(3))?;
        let bytes = self.take(len)?;
        let s = std::str::from_utf8(bytes).map_err(|_| Error::new("invalid utf-8 string"))?;
        // Stop one unit past the limit: a rejected string needs no full
        // UTF-16 recount (byte length already bounded by `max_chars * 3`).
        if s.encode_utf16().take(max_chars.saturating_add(1)).count() > max_chars {
            return Err(Error::new("string too long"));
        }
        Ok(s.to_owned())
    }
}

#[derive(Default)]
pub struct Writer {
    pub data: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn u8(&mut self, v: u8) {
        self.data.push(v);
    }
    pub fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    pub fn i32(&mut self, v: i32) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }
    pub fn i64(&mut self, v: i64) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }
    pub fn varint(&mut self, v: i32) {
        // Encode into a stack buffer (a 32-bit varint is at most 5 bytes)
        // and append once, instead of a capacity-checked `push` per byte.
        let mut value = v as u32;
        let mut buf = [0u8; 5];
        let mut len = 0;
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                buf[len] = byte;
                len += 1;
                break;
            }
            buf[len] = byte | 0x80;
            len += 1;
        }
        self.data.extend_from_slice(&buf[..len]);
    }
    pub fn bytes(&mut self, v: &[u8]) {
        self.data.extend_from_slice(v);
    }
    pub fn string(&mut self, v: &str) {
        self.varint(v.len() as i32);
        self.bytes(v.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::{Reader, Writer};

    #[test]
    fn string_limit_counts_utf16_units_not_scalars() {
        // Two supplementary-plane scalars: 2 Rust chars, 4 UTF-16 units,
        // 8 UTF-8 bytes. Vanilla `readUtf(3)` rejects this; `readUtf(4)`
        // accepts it.
        let mut w = Writer::new();
        w.string("\u{1f600}\u{1f600}");
        assert!(Reader::new(&w.data).string(3).is_err());
        assert_eq!(
            Reader::new(&w.data).string(4).unwrap(),
            "\u{1f600}\u{1f600}"
        );
        // ASCII over the limit is still rejected by the early-exit count.
        let mut w = Writer::new();
        w.string("abcd");
        assert!(Reader::new(&w.data).string(3).is_err());
        assert_eq!(Reader::new(&w.data).string(4).unwrap(), "abcd");
    }

    #[test]
    fn varint_writer_exact_bytes_and_roundtrip() {
        // Canonical LEB128 encodings, including the 5-byte extremes the
        // stack-buffer writer must not truncate or overrun.
        let cases: [(i32, &[u8]); 7] = [
            (0, &[0x00]),
            (127, &[0x7f]),
            (128, &[0x80, 0x01]),
            (300, &[0xac, 0x02]),
            (-1, &[0xff, 0xff, 0xff, 0xff, 0x0f]),
            (i32::MAX, &[0xff, 0xff, 0xff, 0xff, 0x07]),
            (i32::MIN, &[0x80, 0x80, 0x80, 0x80, 0x08]),
        ];
        for (value, expected) in cases {
            let mut w = Writer::new();
            w.varint(value);
            assert_eq!(w.data, expected, "encoding of {value}");
            let mut r = Reader::new(&w.data);
            assert_eq!(r.varint().unwrap(), value, "roundtrip of {value}");
            assert_eq!(r.remaining(), 0);
        }
        // Truncated and over-long inputs stay errors.
        assert!(Reader::new(&[0x80]).varint().is_err());
        assert!(Reader::new(&[0x80, 0x80, 0x80, 0x80, 0x80]).varint().is_err());
    }
}
