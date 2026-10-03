//! Paletted storage: the block/biome section encoding shared by chunk payloads.
//!
//! Format per gophertunnel/dragonfly `encodePalettedStorage` (network form):
//! a header byte `(bits_per_index << 1) | 1`, then 4096 indices packed into
//! little-endian `u32` words (`32 / bits_per_index` indices per word, low bits
//! first, unused high bits left as padding), then the palette as ZigZag VarInt
//! entries. `bits_per_index == 0` is the single-value special case: header
//! `0x01`, no word data, exactly one palette entry and no count prefix.

/// Block/biome positions per section (16×16×16).
pub const SECTION_VOLUME: usize = 4096;

/// Allowed bit widths, ascending; Bedrock only uses these (word-aligned counts).
const ALLOWED_BITS: [u8; 8] = [1, 2, 3, 4, 5, 6, 8, 16];

/// A 16×16×16 section of palette indices, ordered `x` major, then `z`, then `y`
/// (`index = (x << 8) | (z << 4) | y`), matching the client's expectation.
#[derive(Debug, Clone)]
pub struct Section {
    /// Palette of distinct values (runtime ids or biome ids), in first-seen order.
    palette: Vec<u32>,
    /// One palette index per position.
    indices: Box<[u16; SECTION_VOLUME]>,
}

impl Section {
    /// A section uniformly filled with `value`.
    pub fn uniform(value: u32) -> Self {
        Self {
            palette: vec![value],
            indices: Box::new([0; SECTION_VOLUME]),
        }
    }

    /// The value at a local position (each coordinate 0–15).
    pub fn get(&self, x: usize, y: usize, z: usize) -> u32 {
        self.palette[self.indices[Self::offset(x, y, z)] as usize]
    }

    /// Sets the value at a local position, extending the palette as needed.
    pub fn set(&mut self, x: usize, y: usize, z: usize, value: u32) {
        let palette_index = self
            .palette
            .iter()
            .position(|&v| v == value)
            .unwrap_or_else(|| {
                self.palette.push(value);
                self.palette.len() - 1
            });
        self.indices[Self::offset(x, y, z)] = palette_index as u16;
    }

    /// True when every position holds the same value.
    pub fn is_uniform(&self) -> bool {
        self.palette.len() == 1
    }

    /// The distinct values in first-seen order.
    pub fn palette(&self) -> &[u32] {
        &self.palette
    }

    /// Builds a section from one value per position in storage order
    /// (`offset = (x << 8) | (z << 4) | y`). Returns `None` unless exactly
    /// [`SECTION_VOLUME`] values are given. Used by generators writing whole
    /// sections at once.
    pub fn from_values(values: &[u32]) -> Option<Self> {
        if values.len() != SECTION_VOLUME {
            return None;
        }
        let mut palette = Vec::new();
        let mut lookup = std::collections::HashMap::new();
        let mut indices = Box::new([0u16; SECTION_VOLUME]);
        for (slot, &value) in values.iter().enumerate() {
            let index = *lookup.entry(value).or_insert_with(|| {
                palette.push(value);
                (palette.len() - 1) as u16
            });
            indices[slot] = index;
        }
        Some(Self { palette, indices })
    }

    /// Rebuilds a section from a decoded palette + per-position indices.
    ///
    /// Returns `None` for an empty palette or an out-of-range index (corrupt
    /// storage must not panic later on lookup).
    pub fn from_parts(palette: Vec<u32>, indices: Box<[u16; SECTION_VOLUME]>) -> Option<Self> {
        if palette.is_empty() || palette.len() > u32::MAX as usize {
            return None;
        }
        let max = palette.len() as u16;
        if indices.iter().any(|&i| i >= max) {
            return None;
        }
        Some(Self { palette, indices })
    }

    fn offset(x: usize, y: usize, z: usize) -> usize {
        (x << 8) | (z << 4) | y
    }

    /// Bits needed to index the current palette (0 for a single-value palette).
    fn bits_per_index(&self) -> u8 {
        let count = self.palette.len();
        if count <= 1 {
            return 0;
        }
        let needed = 32 - u32::try_from(count - 1).unwrap_or(u32::MAX).leading_zeros();
        ALLOWED_BITS
            .into_iter()
            .find(|&b| u32::from(b) >= needed)
            .unwrap_or(16)
    }

    /// Encodes the section as a network paletted storage (appends to `out`).
    pub fn encode(&self, out: &mut Vec<u8>) {
        let bits = self.bits_per_index();
        out.push((bits << 1) | 1);
        self.write_words(bits, out);
        if bits > 0 {
            write_zigzag32(out, self.palette.len() as i32);
        }
        // Single-value sections write their one entry but no count prefix.
        for &value in &self.palette {
            write_zigzag32(out, value as i32);
        }
    }

    /// Encodes the section as a *disk* paletted storage: header `bits << 1`
    /// (persistence flag clear), packed words, LE `u32` palette count when
    /// `bits > 0`, then one entry per palette value via `write_entry`.
    ///
    /// Layout per pmmp `LevelDB::serializeBlockPalette` / dragonfly
    /// `diskEncoding`; block palettes write NBT entries, biome palettes LE
    /// `u32` ids.
    pub fn encode_disk(&self, out: &mut Vec<u8>, write_entry: &mut dyn FnMut(&mut Vec<u8>, u32)) {
        let bits = self.bits_per_index();
        out.push(bits << 1);
        self.write_words(bits, out);
        if bits > 0 {
            out.extend_from_slice(&(self.palette.len() as u32).to_le_bytes());
        }
        for &value in &self.palette {
            write_entry(out, value);
        }
    }

    fn write_words(&self, bits: u8, out: &mut Vec<u8>) {
        if bits == 0 {
            return;
        }
        let per_word = 32 / usize::from(bits);
        let word_count = SECTION_VOLUME.div_ceil(per_word);
        for word_idx in 0..word_count {
            let mut word: u32 = 0;
            for slot in 0..per_word {
                let pos = word_idx * per_word + slot;
                if pos >= SECTION_VOLUME {
                    break;
                }
                word |= u32::from(self.indices[pos]) << (slot * usize::from(bits));
            }
            out.extend_from_slice(&word.to_le_bytes());
        }
    }

    /// Decodes a disk paletted storage whose header byte (`bits << 1`) has
    /// already been consumed; `read_entry` decodes one palette value.
    pub fn decode_disk<R: std::io::Read>(
        bits: u8,
        r: &mut R,
        read_entry: &mut dyn FnMut(&mut R) -> Result<u32, String>,
    ) -> Result<Self, String> {
        if bits != 0 && !ALLOWED_BITS.contains(&bits) {
            return Err(format!("invalid bits-per-index {bits}"));
        }

        let mut indices = Box::new([0u16; SECTION_VOLUME]);
        if bits > 0 {
            let per_word = 32 / usize::from(bits);
            let word_count = SECTION_VOLUME.div_ceil(per_word);
            let mask = (1u32 << bits) - 1;
            let mut filled = 0;
            for _ in 0..word_count {
                let mut buf = [0u8; 4];
                r.read_exact(&mut buf).map_err(|e| e.to_string())?;
                let word = u32::from_le_bytes(buf);
                for slot in 0..per_word {
                    if filled == SECTION_VOLUME {
                        break;
                    }
                    indices[filled] = ((word >> (slot * usize::from(bits))) & mask) as u16;
                    filled += 1;
                }
            }
        }

        let count = if bits == 0 {
            1
        } else {
            let mut buf = [0u8; 4];
            r.read_exact(&mut buf).map_err(|e| e.to_string())?;
            let count = u32::from_le_bytes(buf);
            if count == 0 || count as usize > SECTION_VOLUME {
                return Err(format!("invalid palette entry count {count}"));
            }
            count as usize
        };

        let mut palette = Vec::with_capacity(count);
        for _ in 0..count {
            palette.push(read_entry(r)?);
        }
        Self::from_parts(palette, indices).ok_or_else(|| "palette index out of range".into())
    }
}

fn write_zigzag32(out: &mut Vec<u8>, v: i32) {
    let mut zigzag = ((v << 1) ^ (v >> 31)) as u32;
    loop {
        let mut byte = (zigzag & 0x7F) as u8;
        zigzag >>= 7;
        if zigzag != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if zigzag == 0 {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_zigzag32(bytes: &[u8], pos: &mut usize) -> i32 {
        let mut raw = 0u32;
        let mut shift = 0;
        loop {
            let byte = bytes[*pos];
            *pos += 1;
            raw |= u32::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        (raw >> 1) as i32 ^ -((raw & 1) as i32)
    }

    /// Decodes a network paletted storage back to per-position values.
    fn decode(bytes: &[u8], pos: &mut usize) -> Vec<u32> {
        let header = bytes[*pos];
        *pos += 1;
        let bits = header >> 1;
        assert_eq!(header & 1, 1, "network flag");

        if bits == 0 {
            let value = read_zigzag32(bytes, pos) as u32;
            return vec![value; SECTION_VOLUME];
        }

        let per_word = 32 / usize::from(bits);
        let word_count = SECTION_VOLUME.div_ceil(per_word);
        let mask = (1u32 << bits) - 1;
        let mut raw_indices = Vec::with_capacity(SECTION_VOLUME);
        for _ in 0..word_count {
            let word = u32::from_le_bytes(bytes[*pos..*pos + 4].try_into().unwrap());
            *pos += 4;
            for slot in 0..per_word {
                if raw_indices.len() == SECTION_VOLUME {
                    break;
                }
                raw_indices.push((word >> (slot * usize::from(bits))) & mask);
            }
        }
        let count = read_zigzag32(bytes, pos) as usize;
        let palette: Vec<u32> = (0..count)
            .map(|_| read_zigzag32(bytes, pos) as u32)
            .collect();
        raw_indices
            .into_iter()
            .map(|i| palette[i as usize])
            .collect()
    }

    #[test]
    fn uniform_section_is_single_value_encoded() {
        let section = Section::uniform(42);
        let mut out = Vec::new();
        section.encode(&mut out);
        assert_eq!(out[0], 0x01, "header: 0 bits, network flag");

        let mut pos = 0;
        let decoded = decode(&out, &mut pos);
        assert_eq!(pos, out.len(), "no trailing bytes");
        assert!(decoded.iter().all(|&v| v == 42));
    }

    #[test]
    fn multi_value_section_roundtrips() {
        let mut section = Section::uniform(0);
        // A handful of distinct values at known positions.
        section.set(0, 0, 0, 100);
        section.set(15, 15, 15, 200);
        section.set(3, 7, 9, 100);
        section.set(1, 2, 3, 300);

        let mut out = Vec::new();
        section.encode(&mut out);
        let mut pos = 0;
        let decoded = decode(&out, &mut pos);
        assert_eq!(pos, out.len());

        assert_eq!(decoded[Section::offset(0, 0, 0)], 100);
        assert_eq!(decoded[Section::offset(15, 15, 15)], 200);
        assert_eq!(decoded[Section::offset(3, 7, 9)], 100);
        assert_eq!(decoded[Section::offset(1, 2, 3)], 300);
        assert_eq!(decoded[Section::offset(5, 5, 5)], 0);
    }

    #[test]
    fn bits_per_index_picks_allowed_widths() {
        let mut section = Section::uniform(0);
        assert_eq!(section.bits_per_index(), 0);
        section.set(0, 0, 0, 1);
        assert_eq!(section.bits_per_index(), 1, "2 entries -> 1 bit");
        for v in 2..=4 {
            section.set(v as usize, 0, 0, v);
        }
        assert_eq!(section.bits_per_index(), 3, "5 entries -> 3 bits");
    }

    #[test]
    fn full_palette_positions_all_survive() {
        // Every position distinct-ish: cycle through 16 values (4 bits).
        let mut section = Section::uniform(0);
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    section.set(x, y, z, u32::try_from((x + z + y) % 16).unwrap());
                }
            }
        }
        let mut out = Vec::new();
        section.encode(&mut out);
        let mut pos = 0;
        let decoded = decode(&out, &mut pos);
        assert_eq!(pos, out.len());
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    assert_eq!(decoded[Section::offset(x, y, z)], ((x + z + y) % 16) as u32);
                }
            }
        }
    }
}
