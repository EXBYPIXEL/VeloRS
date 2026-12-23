//! Region codecs, including lz4-java's block framing (not the LZ4 frame format).
//!
//! Live production path: `region.rs` encodes/decodes chunk records through
//! [`Compression::encode`]/[`Compression::decode_into`] and parses the region
//! header byte via `TryFrom<u8>`; `datafix::files` uses the gzip codec and
//! `datafix::world_upgrader` asks [`Compression::selected`] which codec a
//! rewritten chunk takes. Cross-crate, `horizon-client-core`'s gamerules
//! load/save use gzip encode/decode. There is no duplicate region codec
//! elsewhere; the other flate2/lz4 uses (zip entries, structure templates,
//! the level cache, the client save) are different formats, not this one.
//!
//! Honest limits: this is Horizon/vanilla behaviour harmonized to Rust
//! libraries (flate2, lz4_flex for encoding, a port of lz4-java's safe
//! decompressor for decoding), not a verbatim transplant.
//! [`Compression::configure`] has no production caller yet -- nothing parses
//! server.properties' `region-file-compression` into it -- so
//! [`Compression::selected`] is always deflate in production until an
//! integrator wires that property. `configure` and [`REGION_FILE_NAMES`]
//! are therefore crate-internal for now; re-promote them with that wiring.
//!
//! [`invalid`] also lives here only historically: it is the crate-wide
//! `InvalidData` error constructor, used far beyond compression.
use flate2::{Compression as Level, Decompress, FlushDecompress, Status};
use std::{
    io::{self, Read, Write},
    sync::atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Compression {
    Gzip = 1,
    Zlib = 2,
    None = 3,
    Lz4 = 4,
}

/// The region file versions `RegionFileVersion.register` puts in its table, in
/// registration order: the names server.properties' `region-file-compression`
/// takes, and the ones an invalid value is told to use.
pub(crate) const REGION_FILE_NAMES: [&str; 4] = ["gzip", "deflate", "none", "lz4"];

/// `RegionFileVersion.selected`, which starts at `DEFAULT` (VERSION_DEFLATE).
static SELECTED: AtomicU8 = AtomicU8::new(Compression::Zlib as u8);

impl Compression {
    /// `RegionFileVersion.configure`: what `region-file-compression` names
    /// becomes the version every region file written from here on uses,
    /// whichever world it belongs to. An unknown name leaves the selection as
    /// it was, as vanilla logs the value and keeps going. False for a name
    /// that is not one of [`REGION_FILE_NAMES`].
    pub(crate) fn configure(name: &str) -> bool {
        let Some(compression) = REGION_FILE_NAMES
            .iter()
            .position(|known| *known == name)
            .map(|i| [Self::Gzip, Self::Zlib, Self::None, Self::Lz4][i])
        else {
            return false;
        };
        SELECTED.store(compression as u8, Ordering::Relaxed);
        true
    }
    /// `RegionFileVersion.getSelected`: the version a chunk or a poi region
    /// is written with.
    pub fn selected() -> Self {
        Self::try_from(SELECTED.load(Ordering::Relaxed)).unwrap_or(Self::Zlib)
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl TryFrom<u8> for Compression {
    type Error = io::Error;
    fn try_from(value: u8) -> io::Result<Self> {
        match value {
            1 => Ok(Self::Gzip),
            2 => Ok(Self::Zlib),
            3 => Ok(Self::None),
            4 => Ok(Self::Lz4),
            _ => Err(invalid(format!(
                "unsupported region compression ID {value}"
            ))),
        }
    }
}

impl Compression {
    pub fn decode(self, bytes: &[u8], max_output: usize) -> io::Result<Vec<u8>> {
        let mut output = Vec::new();
        self.decode_into(bytes, max_output, &mut output)?;
        Ok(output)
    }
    /// [`decode`](Self::decode) into `output`, which keeps what was decoded
    /// before an error: what a stream reader would already have handed out.
    /// `max_output` caps `output` as a whole, bytes already in it included,
    /// for every codec alike. A limit error leaves it exactly at the cap
    /// when the stream's valid output reaches that far, whichever codec
    /// crossed it.
    pub fn decode_into(
        self,
        bytes: &[u8],
        max_output: usize,
        output: &mut Vec<u8>,
    ) -> io::Result<()> {
        // The cap is on the whole buffer: bytes already past it fail even
        // when this payload would add nothing (an empty stored chunk, an
        // empty gzip/zlib stream, an LZ4 terminator alone), instead of
        // each codec's room arithmetic saturating to a silent success —
        // and gzip appending one more byte before noticing.
        if output.len() > max_output {
            return Err(invalid("decompression limit exceeded"));
        }
        match self {
            Self::None => {
                // A stored stream hands out its bytes as they are read, so
                // a limit error still leaves the bytes up to the cap in
                // `output`, as gzip does: a root that ends within the cap
                // is not lost to stored bytes past it.
                let room = max_output.saturating_sub(output.len());
                if bytes.len() > room {
                    output.extend_from_slice(&bytes[..room]);
                    return Err(invalid("decompression limit exceeded"));
                }
                output.extend_from_slice(bytes);
                Ok(())
            }
            Self::Gzip => {
                let room = max_output.saturating_sub(output.len());
                // Horizon's `GZIPInputStream` reads one member only: a
                // concatenated second member is trailing bytes it never
                // reads, and an empty stream is an error, not empty output.
                // `MultiGzDecoder` would decode every member and accept
                // empty input, so it is not the harmonized equivalent.
                let decoder = flate2::read::GzDecoder::new(bytes);
                let result = decoder
                    .take((room as u64).saturating_add(1))
                    .read_to_end(output);
                // The one byte past the cap only proves the stream goes
                // further; it is not handed out. Like every other codec,
                // an error here never leaves `output` past `max_output`:
                // what a capped stream reader would have handed out is
                // exactly the bytes up to the cap.
                if output.len() > max_output {
                    output.truncate(max_output);
                    return Err(invalid("decompression limit exceeded"));
                }
                result?;
                Ok(())
            }
            Self::Zlib => zlib_into(bytes, max_output, output),
            Self::Lz4 => LZ4_BUFFER.with_borrow_mut(|buffer| {
                LZ4_DEST
                    .with_borrow_mut(|dest| decode_lz4(bytes, max_output, output, buffer, dest))
            }),
        }
    }

    pub fn encode(self, bytes: &[u8]) -> io::Result<Vec<u8>> {
        // Reserve the raw size up front (capped, so a huge input cannot
        // force a huge scratch allocation for a stream that compresses
        // to almost nothing): a chunk's compressed form is usually
        // smaller than its raw form, so the encoder then writes without
        // the growth reallocations and copies a `Vec::new()` would pay
        // several times over. An incompressible stream still grows past
        // the reserve; only the capacity differs, never the bytes.
        let reserve = bytes.len().min(ENCODE_RESERVE_CAP);
        match self {
            Self::None => Ok(bytes.to_vec()),
            Self::Gzip => {
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::with_capacity(reserve), Level::default());
                encoder.write_all(bytes)?;
                encoder.finish()
            }
            Self::Zlib => {
                let mut encoder =
                    flate2::write::ZlibEncoder::new(Vec::with_capacity(reserve), Level::default());
                encoder.write_all(bytes)?;
                encoder.finish()
            }
            Self::Lz4 => Ok(encode_lz4(bytes)),
        }
    }
}

thread_local! {
    /// This thread's zlib inflater, reset for each chunk instead of a new
    /// one (and its window) allocated every time.
    static INFLATER: std::cell::RefCell<Option<Decompress>> = const { std::cell::RefCell::new(None) };
    /// This thread's LZ4 compressed-block scratch, retained between chunk reads.
    static LZ4_BUFFER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// This thread's LZ4 output-block scratch, retained between chunk reads:
    /// lz4-java's `buffer`, whose length and leftover bytes a stream sees.
    static LZ4_DEST: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// This thread's LZ4 encoder scratch and hash table, retained between
    /// chunk writes: `lz4_flex::block::compress` would allocate and zero a
    /// maximum-size output and a fresh hash table for every 64 KiB block,
    /// then shrink the output to fit before it is copied out.
    static LZ4_ENCODE: std::cell::RefCell<(Vec<u8>, lz4_flex::block::CompressTable)> =
        std::cell::RefCell::new((Vec::new(), lz4_flex::block::CompressTable::default()));
}

/// The zlib stream in `bytes` decoded onto `output`, at most `max_output`
/// bytes in all. A whole stream that fits is inflated straight into
/// `output`, which grows as it fills (from about eight times the stream, a
/// chunk's usual ratio, never past one byte over the limit); any other
/// stream (damaged, cut short, too long) is decoded again by
/// [`zlib_blocks`], so what an error leaves in `output` stays as it was.
fn zlib_into(bytes: &[u8], max_output: usize, output: &mut Vec<u8>) -> io::Result<()> {
    INFLATER.with_borrow_mut(|inflater| {
        let decoder = inflater.get_or_insert_with(|| Decompress::new(true));
        decoder.reset(true);
        let start = output.len();
        let room = max_output.saturating_sub(start);
        let mut first = Some(bytes.len().saturating_mul(8));
        loop {
            if output.capacity() == output.len() {
                let want = first.take().unwrap_or(output.len() - start).max(8192);
                output.reserve_exact(
                        want.min((start + room).saturating_add(1).saturating_sub(output.len())),
                    );
            }
            let before_in = decoder.total_in();
            let before_out = output.len();
            let status =
                decoder.decompress_vec(&bytes[before_in as usize..], output, FlushDecompress::None);
            let fits = output.len() - start <= room;
            match status {
                Ok(Status::StreamEnd) if fits => return Ok(()),
                Ok(_)
                    if fits && (decoder.total_in() != before_in || output.len() != before_out) => {}
                _ => break,
            }
        }
        output.truncate(start);
        decoder.reset(true);
        zlib_blocks(decoder, bytes, max_output, output)
    })
}

/// The zlib stream in `bytes` inflated 8 KiB at a time, each block copied
/// onto `output` while the limit allows: on an error `output` keeps the
/// blocks before it, as a stream reader would have handed them out.
fn zlib_blocks(
    decoder: &mut Decompress,
    bytes: &[u8],
    max_output: usize,
    output: &mut Vec<u8>,
) -> io::Result<()> {
    let mut block = [0; 8192];
    loop {
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let status = decoder
            .decompress(
                &bytes[before_in as usize..],
                &mut block,
                FlushDecompress::None,
            )
            .map_err(|e| invalid(e.to_string()))?;
        let produced = (decoder.total_out() - before_out) as usize;
        let room = max_output.saturating_sub(output.len());
        if produced > room {
            // The bytes up to the cap were inflated before the limit was
            // crossed; hand those out, as gzip does, instead of dropping
            // the whole block a root may end inside.
            output.extend_from_slice(&block[..room]);
            return Err(invalid("decompression limit exceeded"));
        }
        output.extend_from_slice(&block[..produced]);
        if status == Status::StreamEnd {
            return Ok(());
        }
        if decoder.total_in() == before_in && produced == 0 {
            return Err(invalid("truncated zlib stream"));
        }
    }
}

const MAGIC: &[u8; 8] = b"LZ4Block";
fn checksum(bytes: &[u8]) -> u32 {
    // The Checksum adapter used by the pinned Java library masks to 28 bits.
    xxhash_rust::xxh32::xxh32(bytes, 0x9747_b28c) & 0x0fff_ffff
}

fn decode_lz4(
    mut bytes: &[u8],
    max_output: usize,
    output: &mut Vec<u8>,
    buffer: &mut Vec<u8>,
    dest: &mut Vec<u8>,
) -> io::Result<()> {
    // `LZ4BlockInputStream.compressedBuffer`: each header is read into it,
    // and a block's bytes over its start; it grows by half when too small.
    // The decompressor may read up to its end, past the block.
    // Each stream starts from 21 zero bytes, as a new buffer would: the
    // decompressor may read past a short block into them, so the last
    // stream's bytes must not be left there. The allocation is kept.
    buffer.clear();
    buffer.resize(21, 0);
    // Likewise `LZ4BlockInputStream.buffer` starts empty: its length is
    // the largest block so far, and a block that fits in it decompresses
    // over the previous blocks' leftover bytes (see the offset-0 match in
    // [`decompress_lz4_java`]), while a larger block replaces it with a
    // fresh zeroed one. The allocation is kept; the length is the model.
    dest.clear();
    loop {
        let header = bytes
            .get(..21)
            .ok_or_else(|| invalid("truncated LZ4 header"))?;
        if &header[..8] != MAGIC {
            return Err(invalid("invalid LZ4 block magic"));
        }
        let method = header[8] & 0xf0;
        if !matches!(method, 0x10 | 0x20) {
            return Err(invalid("invalid LZ4 block method"));
        }
        let compressed = u32::from_le_bytes(header[9..13].try_into().unwrap()) as usize;
        let raw = u32::from_le_bytes(header[13..17].try_into().unwrap()) as usize;
        let expected = u32::from_le_bytes(header[17..21].try_into().unwrap());
        // Only a block with both lengths zero is the terminator: a
        // compressed block of raw length zero (the one payload byte 0,
        // checked against the empty checksum) is an empty data block
        // lz4-java hands out and reads past, not the end of the stream.
        // lz4-java's `refill` reads both lengths as signed ints and
        // refuses a negative one before touching the payload: a
        // compressed length past `i32::MAX` is that negative, not a
        // payload to slice (and then copy into a grown buffer).
        if raw > (1 << (10 + (header[8] & 15)))
            || compressed > i32::MAX as usize
            || (compressed == 0 && raw != 0)
            || (method == 0x10 && raw != compressed)
        {
            return Err(invalid("invalid LZ4 block lengths"));
        }
        buffer[..21].copy_from_slice(header);
        bytes = &bytes[21..];
        if raw == 0 && compressed == 0 {
            if expected != 0 {
                return Err(invalid("invalid LZ4 terminator checksum"));
            }
            return Ok(());
        }
        let block = bytes
            .get(..compressed)
            .ok_or_else(|| invalid("truncated LZ4 payload"))?;
        if dest.len() < raw {
            dest.clear();
            dest.resize(raw, 0);
        }
        let decoded = if method == 0x10 {
            dest[..raw].copy_from_slice(block);
            Ok(())
        } else {
            if buffer.len() < compressed {
                buffer.resize(compressed.max(buffer.len() * 3 / 2), 0);
            }
            buffer[..compressed].copy_from_slice(block);
            // `refill`: the block must be read to its last byte, no further.
            if decompress_lz4_java(buffer, &mut dest[..raw]) == Some(compressed) {
                Ok(())
            } else {
                Err(invalid("LZ4 stream is corrupted"))
            }
        }
        .and_then(|()| {
            if checksum(&dest[..raw]) == expected {
                Ok(())
            } else {
                Err(invalid("LZ4 checksum mismatch"))
            }
        });
        // lz4-java hands out a block only once it has decoded and checked
        // it, so a damaged block leaves nothing of itself in `output`.
        decoded?;
        // A checked block that crosses the cap still hands out its bytes
        // up to the cap, as gzip does: a root that ends within the cap is
        // not lost to the rest of its block. The block was decoded to
        // learn that, so do not retain a large scratch allocation a
        // small cap would never have grown on its own.
        let room = max_output.saturating_sub(output.len());
        if raw > room {
            output.extend_from_slice(&dest[..room]);
            if dest.capacity() > 1 << 20 {
                *dest = Vec::new();
            }
            if buffer.capacity() > 1 << 20 {
                *buffer = Vec::new();
            }
            return Err(invalid("decompression limit exceeded"));
        }
        output.extend_from_slice(&dest[..raw]);
        bytes = &bytes[compressed..];
    }
}

/// lz4-java's `LZ4JavaSafeFastDecompressor.decompress`, which
/// `LZ4BlockInputStream` uses: `dest` filled from `src`, returning how many
/// bytes of `src` it read, or `None` where it throws `LZ4Exception`. Its end
/// conditions are its own (a sequence whose literals leave less than 8 bytes of
/// output, or of input past them, must be the last and end the output), and
/// an offset of 0 copies the destination onto itself, leaving whatever
/// bytes `dest` already held there -- zeros only in a fresh buffer.
fn decompress_lz4_java(src: &[u8], dest: &mut [u8]) -> Option<usize> {
    let (src_end, dest_end) = (src.len(), dest.len());
    if dest_end == 0 {
        return (src.first() == Some(&0)).then_some(1);
    }
    // The run-length bytes after a 15 in the token; a run cut off by the end of
    // the input adds a last 255, as the Java loop does.
    let length = |s: &mut usize, mut len: usize| {
        let mut last = 0xff;
        while *s < src_end {
            last = src[*s];
            *s += 1;
            if last != 0xff {
                break;
            }
            len += 255;
        }
        len + usize::from(last)
    };
    let (mut s, mut d) = (0, 0);
    loop {
        if s >= src_end {
            return None;
        }
        let token = src[s];
        s += 1;
        let mut literals = usize::from(token >> 4);
        if literals == 15 {
            literals = length(&mut s, literals);
        }
        let literal_end = d + literals;
        if dest_end < literal_end + 8 || src_end - s < 8 + literals {
            if literal_end != dest_end || src_end - s < literals {
                return None;
            }
            dest[d..literal_end].copy_from_slice(&src[s..s + literals]);
            return Some(s + literals);
        }
        dest[d..literal_end].copy_from_slice(&src[s..s + literals]);
        s += literals;
        d = literal_end;
        let offset = usize::from(u16::from_le_bytes([src[s], src[s + 1]]));
        s += 2;
        if offset > d {
            return None;
        }
        let mut matched = usize::from(token & 15);
        if matched == 15 {
            matched = length(&mut s, matched);
        }
        let match_end = d + matched + 4;
        if match_end > dest_end {
            return None;
        }
        if offset == 1 {
            // A run of one byte: fill it instead of copying byte by byte.
            let byte = dest[d - 1];
            dest[d..match_end].fill(byte);
        } else if offset != 0 {
            // Copy in doubling chunks from the period's start: after
            // `copied` bytes (always a multiple of `offset`, so the phase
            // never shifts) the `offset + copied` bytes from `d - offset`
            // are the period repeated, and copying them to `d + copied`
            // keeps the source ending where the destination starts, so
            // an overlapping match still reads the bytes it just wrote,
            // as the byte loop did. That holds for a small offset too, so
            // no period tile is built first: a long match is a handful of
            // memcpys, not one per period or per tile, a short match is
            // one copy, and a non-overlapping match is one.
            let mut copied = 0;
            while copied < match_end - d {
                let chunk = (offset + copied).min(match_end - d - copied);
                dest.copy_within(d - offset..d - offset + chunk, d + copied);
                copied += chunk;
            }
        }
        d = match_end;
    }
}

/// The most [`Compression::encode`] reserves before writing: enough for a
/// chunk's compressed form in one allocation, small enough that reserving
/// it for a highly compressible input is not itself the memory problem.
const ENCODE_RESERVE_CAP: usize = 1 << 20;

fn encode_lz4(bytes: &[u8]) -> Vec<u8> {
    // A block's payload is never longer than the block (a compressed
    // payload is chosen only when it is shorter), so the raw length plus
    // one 21-byte header per 64 KiB block and the terminator bounds the
    // stream exactly; reserve that bound, capped as in `encode`.
    let blocks = bytes.len().div_ceil(65536);
    let bound = bytes
        .len()
        .saturating_add(blocks.saturating_add(1).saturating_mul(21));
    let mut output = Vec::with_capacity(bound.min(ENCODE_RESERVE_CAP));
    if !bytes.is_empty() {
        LZ4_ENCODE.with_borrow_mut(|(scratch, table)| {
            for block in bytes.chunks(65536) {
                let need = lz4_flex::block::get_maximum_output_size(block.len());
                if scratch.len() < need {
                    scratch.resize(need, 0);
                }
                let compressed =
                    lz4_flex::block::compress_into_with_table(block, scratch, table)
                        .ok()
                        .filter(|&len| len < block.len());
                let (token, payload) = match compressed {
                    Some(len) => (0x26, &scratch[..len]),
                    None => (0x16, block),
                };
                output.extend_from_slice(MAGIC);
                output.push(token);
                output.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                output.extend_from_slice(&(block.len() as u32).to_le_bytes());
                output.extend_from_slice(&checksum(block).to_le_bytes());
                output.extend_from_slice(payload);
            }
        });
    }
    output.extend_from_slice(MAGIC);
    output.push(0x16);
    output.extend_from_slice(&[0; 12]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    /// lz4-java's `LZ4BlockInputStream` decides which blocks are corrupted
    /// (#5064). Each stream below has a correct checksum; the results are
    /// lz4-java 1.10.1's.
    #[test]
    fn lz4_blocks_are_read_as_lz4_java_reads_them() {
        let hex = |s: &str| -> Vec<u8> {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect()
        };
        let lz4 = |s: &str| Compression::Lz4.decode(&hex(s), usize::MAX);
        const END: &str = "4c5a34426c6f636b16000000000000000000000000";
        // The issue's stream: its last match ends 2 bytes before the output's end.
        assert!(lz4(&format!(
            "4c5a34426c6f636b2620000000270000002817d90bb112cd89673ffd3d11ad97420600708664345bbd2cb70b00248fc80b0020a52b{END}"
        ))
        .is_err());
        // A literal with less than 8 bytes of input after it must end the output.
        assert!(
            lz4(&format!(
                "4c5a34426c6f636b260500000005000000f5a1570e100301000c{END}"
            ))
            .is_err()
        );
        // An offset of 0 on a fresh buffer leaves its zeros.
        assert_eq!(
            lz4(&format!(
                "4c5a34426c6f636b260400000010000000eace86020c000007{END}"
            ))
            .unwrap(),
            [0; 16]
        );
    }
    /// Match copies are bulk copies, not a byte loop, but must keep the
    /// byte loop's bytes: a one-byte run, overlapping matches repeating
    /// their period (small and larger offsets), and a non-overlapping
    /// match. The source is padded past the block, as lz4-java's
    /// compressed buffer is, so a match sequence is not the last one.
    #[test]
    fn lz4_match_copy_keeps_overlapping_and_non_overlapping_bytes() {
        let run = |src: &[u8], dest_len: usize| {
            let mut padded = src.to_vec();
            padded.resize(src.len() + 32, 0);
            let mut dest = vec![0; dest_len];
            let read = decompress_lz4_java(&padded, &mut dest);
            (read, dest)
        };
        // Offset 1: one literal, then a match of 31 copies of it.
        assert_eq!(
            run(&[0x1f, b'A', 1, 0, 12, 0], 32),
            (Some(6), vec![b'A'; 32])
        );
        // Offset 3 and offset 5: the period repeats to the block's end.
        assert_eq!(
            run(&[0x3f, b'a', b'b', b'c', 3, 0, 10, 0], 32),
            (
                Some(8),
                (0..32).map(|i| b"abc"[i % 3]).collect::<Vec<_>>()
            )
        );
        assert_eq!(
            run(&[0x5f, b'a', b'b', b'c', b'd', b'e', 5, 0, 16, 0], 40),
            (
                Some(10),
                (0..40).map(|i| b"abcde"[i % 5]).collect::<Vec<_>>()
            )
        );
        // Offset 16 with a match of 16: source and destination just meet.
        let literals: Vec<u8> = (0..16).collect();
        let mut src = vec![0xfc, 1];
        src.extend_from_slice(&literals);
        src.extend_from_slice(&[16, 0, 0]);
        assert_eq!(
            run(&src, 32),
            (Some(21), [literals.clone(), literals].concat())
        );
        // Offset 20 with a match of 30: overlapping, past one period.
        let mut src = vec![0xff, 5];
        src.extend(0..20);
        src.extend_from_slice(&[20, 0, 11, 0]);
        assert_eq!(
            run(&src, 50),
            (
                Some(26),
                (0..50).map(|i| (i % 20) as u8).collect::<Vec<_>>()
            )
        );
        // Long overlapping matches copy in doubling chunks from the
        // period's start; the bytes must stay the period repeated across
        // every chunk boundary and the final partial chunk.
        for (offset, matched) in [(16usize, 1000usize), (20, 500), (100, 999)] {
            let mut src = vec![0xff, (offset - 15) as u8];
            src.extend(0..offset as u8);
            src.extend_from_slice(&(offset as u16).to_le_bytes());
            // Match length past the token's 15 and the minimum 4, in
            // 255-run extension bytes.
            let mut extension = matched - 19;
            while extension >= 255 {
                src.push(255);
                extension -= 255;
            }
            src.push(extension as u8);
            src.push(0);
            assert_eq!(
                run(&src, offset + matched),
                (
                    Some(src.len()),
                    (0..offset + matched)
                        .map(|i| (i % offset) as u8)
                        .collect::<Vec<_>>()
                ),
                "offset {offset}, match {matched}"
            );
        }
        // The same doubling copy serves small offsets, with no period
        // tile built first: long matches at offsets under 16 must keep
        // the period repeated across every chunk boundary too.
        for (offset, matched) in [(2usize, 1000usize), (7, 999), (15, 500)] {
            // A literal count of 15 is the extension escape, not a count.
            let mut src = if offset < 15 {
                vec![((offset as u8) << 4) | 15]
            } else {
                vec![0xff, (offset - 15) as u8]
            };
            src.extend(0..offset as u8);
            src.extend_from_slice(&(offset as u16).to_le_bytes());
            if matched >= 19 {
                let mut extension = matched - 19;
                while extension >= 255 {
                    src.push(255);
                    extension -= 255;
                }
                src.push(extension as u8);
            }
            src.push(0);
            assert_eq!(
                run(&src, offset + matched),
                (
                    Some(src.len()),
                    (0..offset + matched)
                        .map(|i| (i % offset) as u8)
                        .collect::<Vec<_>>()
                ),
                "offset {offset}, match {matched}"
            );
        }
        // A match shorter than its period is one copy from inside the
        // literals, then the final literal sequence ends the block.
        let mut src = vec![0xf0, 1];
        src.extend(0..16);
        src.extend_from_slice(&[15, 0, 0x40, 200, 201, 202, 203]);
        let mut want: Vec<u8> = (0..16).collect();
        want.extend_from_slice(&[1, 2, 3, 4, 200, 201, 202, 203]);
        assert_eq!(run(&src, 24), (Some(src.len()), want));
    }
    /// An offset-0 match copies lz4-java's output buffer onto itself, so
    /// in a later block it hands out the previous block's leftover bytes
    /// at those positions (and the block's checksum is over them), not
    /// zeros. A new stream starts from an empty buffer again.
    #[test]
    fn lz4_offset_zero_match_keeps_the_output_buffers_leftover_bytes() {
        let block = |token: u8, payload: &[u8], raw: &[u8]| {
            let mut out = MAGIC.to_vec();
            out.push(token);
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            out.extend_from_slice(&checksum(raw).to_le_bytes());
            out.extend_from_slice(payload);
            out
        };
        let mut terminator = MAGIC.to_vec();
        terminator.push(0x16);
        terminator.extend_from_slice(&[0; 12]);
        let first = b"0123456789ABCDEF";
        let stored = block(0x16, first, first);
        // One sequence: no literals, offset 0, match of 16, then the
        // empty literal sequence that ends the block.
        let repeat = block(0x26, &[0x0c, 0, 0, 0], first);
        assert_eq!(
            Compression::Lz4
                .decode(&[stored.clone(), repeat, terminator.clone()].concat(), 1000)
                .unwrap(),
            [first.as_slice(), first.as_slice()].concat()
        );
        // A smaller block still sees the leftover bytes at its positions.
        let repeat_half = block(0x26, &[0x04, 0, 0, 0], &first[..8]);
        assert_eq!(
            Compression::Lz4
                .decode(&[stored, repeat_half, terminator.clone()].concat(), 1000)
                .unwrap(),
            [first.as_slice(), &first[..8]].concat()
        );
        // The same block alone in a new stream leaves fresh zeros.
        let alone = block(0x26, &[0x0c, 0, 0, 0], &[0; 16]);
        assert_eq!(
            Compression::Lz4
                .decode(&[alone, terminator].concat(), 1000)
                .unwrap(),
            [0; 16]
        );
    }
    /// Only both lengths zero end an LZ4 stream: a compressed block with
    /// raw length zero and the single payload byte 0 is an empty data
    /// block, and the blocks after it are still read.
    #[test]
    fn lz4_empty_compressed_block_is_not_the_terminator() {
        let block = |token: u8, payload: &[u8], raw: &[u8]| {
            let mut out = MAGIC.to_vec();
            out.push(token);
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            out.extend_from_slice(&checksum(raw).to_le_bytes());
            out.extend_from_slice(payload);
            out
        };
        let mut terminator = MAGIC.to_vec();
        terminator.push(0x16);
        terminator.extend_from_slice(&[0; 12]);
        // The empty compressed block's checksum is the empty block's, not
        // the terminator's zero.
        let empty = block(0x26, &[0], &[]);
        assert_eq!(
            Compression::Lz4
                .decode(&[empty.clone(), terminator.clone()].concat(), 1000)
                .unwrap(),
            b""
        );
        let stored = block(0x16, b"Hi", b"Hi");
        assert_eq!(
            Compression::Lz4
                .decode(&[empty, stored, terminator].concat(), 1000)
                .unwrap(),
            b"Hi"
        );
    }
    /// lz4-java reads the block lengths as signed ints: a compressed
    /// length with the top bit set is negative and refused as a bad
    /// header, not chased as a multi-gigabyte payload.
    #[test]
    fn lz4_negative_compressed_length_is_a_bad_header() {
        let mut stream = MAGIC.to_vec();
        stream.push(0x26);
        stream.extend_from_slice(&0x8000_0000u32.to_le_bytes());
        stream.extend_from_slice(&16u32.to_le_bytes());
        stream.extend_from_slice(&0u32.to_le_bytes());
        let error = Compression::Lz4.decode(&stream, 1000).unwrap_err();
        assert_eq!(error.to_string(), "invalid LZ4 block lengths");
    }
    #[test]
    fn all_codecs_roundtrip_and_enforce_limits() {
        for codec in [
            Compression::Gzip,
            Compression::Zlib,
            Compression::None,
            Compression::Lz4,
        ] {
            for bytes in [
                vec![],
                vec![0; 131073],
                (0..262144).map(|i| (i * 37) as u8).collect(),
            ] {
                let encoded = codec.encode(&bytes).unwrap();
                assert_eq!(codec.decode(&encoded, bytes.len()).unwrap(), bytes);
                if !bytes.is_empty() {
                    assert!(codec.decode(&encoded, bytes.len() - 1).is_err());
                }
                if codec != Compression::None {
                    assert!(
                        codec
                            .decode(&encoded[..encoded.len() - 1], bytes.len())
                            .is_err()
                    );
                }
            }
        }
    }
    /// Encoding reserves its output up front instead of growing it by
    /// doubling: for a compressible chunk the stream is far shorter than
    /// the raw bytes, so the reserved capacity is still visible on the
    /// returned vector, and the bytes roundtrip exactly as before. The
    /// reserve is capped, so a larger input does not reserve its whole
    /// raw length for a stream that compresses to almost nothing.
    #[test]
    fn encode_reserves_its_output_up_front() {
        let raw: Vec<u8> = (0..200_000).map(|i| (i % 251) as u8).collect();
        for codec in [Compression::Gzip, Compression::Zlib, Compression::Lz4] {
            let encoded = codec.encode(&raw).unwrap();
            assert!(
                encoded.len() < raw.len() / 2,
                "{codec:?} stream of {} is not the compressible case",
                encoded.len()
            );
            assert!(
                encoded.capacity() >= raw.len(),
                "{codec:?} capacity {} grew from nothing instead of reserving {}",
                encoded.capacity(),
                raw.len()
            );
            assert_eq!(codec.decode(&encoded, raw.len()).unwrap(), raw);
        }
        // Past the cap the reserve stops growing with the input.
        let raw = vec![0; ENCODE_RESERVE_CAP * 4];
        for codec in [Compression::Gzip, Compression::Zlib, Compression::Lz4] {
            let encoded = codec.encode(&raw).unwrap();
            assert!(
                encoded.capacity() < raw.len(),
                "{codec:?} capacity {} reserved past the cap",
                encoded.capacity()
            );
            assert_eq!(codec.decode(&encoded, raw.len()).unwrap(), raw);
        }
    }
    /// LZ4 encoding reuses this thread's scratch and hash table between
    /// blocks and calls instead of allocating both per block: a second
    /// encode of a multi-block stream (a compressible block, a stored
    /// incompressible one, a short tail), after a different encode in
    /// between, must come out byte-identical to the first -- stale
    /// scratch or table state would change the payload -- with the
    /// compressed/stored choice per block unchanged, and roundtrip.
    #[test]
    fn lz4_encode_reusing_its_scratch_is_byte_identical() {
        let mut raw: Vec<u8> = (0..65536).map(|i| ((i / 97) % 251) as u8).collect();
        let mut seed = 0x1234_5678u32;
        raw.extend((0..65536).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        }));
        raw.extend_from_slice(b"tail");
        let first = Compression::Lz4.encode(&raw).unwrap();
        let other = Compression::Lz4.encode(b"another chunk entirely").unwrap();
        assert_eq!(
            Compression::Lz4.decode(&other, 1000).unwrap(),
            b"another chunk entirely"
        );
        let second = Compression::Lz4.encode(&raw).unwrap();
        assert_eq!(first, second);
        assert_eq!(Compression::Lz4.decode(&second, raw.len()).unwrap(), raw);
        assert_eq!(first[8], 0x26, "the compressible block is compressed");
        let first_len = u32::from_le_bytes(first[9..13].try_into().unwrap()) as usize;
        assert_eq!(
            first[21 + first_len + 8],
            0x16,
            "the incompressible block is stored"
        );
    }
    /// `max_output` caps the whole output buffer, bytes already in it
    /// included, whichever codec fills it.
    #[test]
    fn decode_into_limit_counts_bytes_already_in_the_output() {
        for codec in [
            Compression::Gzip,
            Compression::Zlib,
            Compression::None,
            Compression::Lz4,
        ] {
            let encoded = codec.encode(b"Horizon").unwrap();
            let mut output = vec![9; 5];
            codec.decode_into(&encoded, 12, &mut output).unwrap();
            assert_eq!(output, [vec![9; 5], b"Horizon".to_vec()].concat());
            let mut output = vec![9; 5];
            assert!(
                codec.decode_into(&encoded, 11, &mut output).is_err(),
                "{codec:?} must refuse a seventh byte past a 5+6 cap"
            );
            assert!(output.len() <= 12, "{codec:?} left {}", output.len());
        }
    }
    /// An output already past the cap fails for every codec even when the
    /// payload adds nothing, and is left exactly as it was.
    #[test]
    fn decode_into_refuses_an_output_already_past_the_limit() {
        for codec in [
            Compression::Gzip,
            Compression::Zlib,
            Compression::None,
            Compression::Lz4,
        ] {
            let encoded = codec.encode(b"").unwrap();
            let mut output = vec![9; 5];
            assert!(
                codec.decode_into(&encoded, 4, &mut output).is_err(),
                "{codec:?} must refuse a buffer already past the cap"
            );
            assert_eq!(output, [9; 5], "{codec:?} must not append past the cap");
            // Exactly at the cap, an empty payload still succeeds.
            let mut output = vec![9; 5];
            codec.decode_into(&encoded, 5, &mut output).unwrap();
            assert_eq!(output, [9; 5]);
        }
    }
    /// Gzip reads one byte past the cap to prove the stream goes further,
    /// but that byte is not handed out: on the limit error the output is
    /// left exactly at `max_output`, never one past it, as with the
    /// other codecs.
    #[test]
    fn gzip_decode_into_never_leaves_output_past_the_limit() {
        let encoded = Compression::Gzip.encode(b"Horizon").unwrap();
        let mut output = vec![9; 5];
        assert!(Compression::Gzip
            .decode_into(&encoded, 11, &mut output)
            .is_err());
        assert_eq!(output, [vec![9; 5], b"Horizo".to_vec()].concat());
        // No room at all: the proving byte must not be appended either.
        let mut output = vec![9; 5];
        assert!(Compression::Gzip
            .decode_into(&encoded, 5, &mut output)
            .is_err());
        assert_eq!(output, [9; 5]);
    }
    /// Every codec leaves `output` exactly at the cap on a limit error
    /// when the stream's valid output reaches it, not at the last whole
    /// block before it: `region.rs` salvages an NBT root that ends
    /// within the cap from these bytes when the stream goes past it.
    #[test]
    fn decode_into_limit_error_leaves_output_exactly_at_the_limit() {
        for codec in [
            Compression::Gzip,
            Compression::Zlib,
            Compression::None,
            Compression::Lz4,
        ] {
            let encoded = codec.encode(b"Horizon").unwrap();
            let mut output = vec![9; 5];
            assert!(
                codec.decode_into(&encoded, 11, &mut output).is_err(),
                "{codec:?}"
            );
            assert_eq!(
                output,
                [vec![9; 5], b"Horizo".to_vec()].concat(),
                "{codec:?}"
            );
            // Across block boundaries too: 20,000 bytes cut at 12,345.
            let payload: Vec<u8> = (0..20_000).map(|i| (i * 37) as u8).collect();
            let encoded = codec.encode(&payload).unwrap();
            let mut output = Vec::new();
            assert!(
                codec.decode_into(&encoded, 12_345, &mut output).is_err(),
                "{codec:?}"
            );
            assert_eq!(output, payload[..12_345], "{codec:?}");
        }
        // An LZ4 block is handed out only once checked: a block that
        // crosses the cap but fails its checksum leaves nothing behind.
        let mut encoded = Compression::Lz4.encode(b"Horizon").unwrap();
        encoded[17] ^= 1;
        let mut output = Vec::new();
        assert!(Compression::Lz4
            .decode_into(&encoded, 3, &mut output)
            .is_err());
        assert!(output.is_empty());
    }
    /// The zlib decoder before it inflated in place: a new inflater for
    /// each stream, and 8 KiB blocks copied out.
    fn blockwise(bytes: &[u8], max_output: usize, output: &mut Vec<u8>) -> io::Result<()> {
        zlib_blocks(&mut Decompress::new(true), bytes, max_output, output)
    }

    /// Inflating in place keeps what the block decoder kept and fails as it
    /// failed: whole streams, every limit around them, streams cut short and
    /// damaged ones, decoded after bytes already in the output.
    #[test]
    fn zlib_in_place_matches_the_block_decoder() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut cases = 0;
        for n in [0usize, 1, 8191, 8192, 8193, 20_000, 100_000] {
            let raw: Vec<u8> = (0..n)
                .map(|i| {
                    if i % 700 < 400 {
                        7
                    } else {
                        random() as u8 & 31
                    }
                })
                .collect();
            let encoded = Compression::Zlib.encode(&raw).unwrap();
            let mut streams = vec![encoded.clone()];
            for cut in [1, 2, encoded.len() / 2, encoded.len() - 1] {
                streams.push(encoded[..encoded.len().saturating_sub(cut)].to_vec());
            }
            for at in [
                2,
                3,
                encoded.len() / 3,
                encoded.len() / 2,
                encoded.len() - 5,
            ] {
                let mut damaged = encoded.clone();
                if let Some(b) = damaged.get_mut(at) {
                    *b ^= 0x5a;
                }
                streams.push(damaged);
            }
            for stream in &streams {
                for limit in [
                    0,
                    1,
                    8191,
                    8192,
                    8193,
                    n / 2,
                    n.saturating_sub(1),
                    n,
                    n + 1,
                    n + 9000,
                ] {
                    for before in [0usize, 5] {
                        let mut old = vec![9; before];
                        let mut new = old.clone();
                        let a = blockwise(stream, limit + before, &mut old);
                        let b = Compression::Zlib.decode_into(stream, limit + before, &mut new);
                        assert_eq!(
                            a.map_err(|e| e.to_string()),
                            b.map_err(|e| e.to_string()),
                            "{n} bytes, stream of {}, limit {limit}",
                            stream.len()
                        );
                        assert_eq!(
                            old,
                            new,
                            "{n} bytes, stream of {}, limit {limit}",
                            stream.len()
                        );
                        cases += 1;
                    }
                }
            }
        }
        assert!(cases > 1000);
        // No limit at all.
        let encoded = Compression::Zlib.encode(b"Horizon").unwrap();
        assert_eq!(
            Compression::Zlib.decode(&encoded, usize::MAX).unwrap(),
            b"Horizon"
        );
    }

    /// `RegionFileVersion.configure` and `getSelected`: the names
    /// server.properties' `region-file-compression` takes, the default before
    /// any is set, and an unknown name leaving the selection alone.
    #[test]
    fn the_selected_region_version_follows_the_property() {
        assert_eq!(
            Compression::selected(),
            Compression::Zlib,
            "VERSION_DEFLATE is DEFAULT"
        );
        for (name, want) in [
            ("gzip", Compression::Gzip),
            ("deflate", Compression::Zlib),
            ("none", Compression::None),
            ("lz4", Compression::Lz4),
        ] {
            assert!(Compression::configure(name), "{name}");
            assert_eq!(Compression::selected(), want, "{name}");
        }
        // Vanilla logs the value and keeps the version it had.
        assert!(!Compression::configure("zstd"));
        assert!(!Compression::configure("LZ4"), "the names are exact");
        assert_eq!(Compression::selected(), Compression::Lz4);
        assert!(Compression::configure("deflate"));
        assert_eq!(Compression::selected(), Compression::Zlib);
    }
    /// Horizon's `GZIPInputStream` stops at the first member's end: bytes
    /// of a concatenated second member are never read, and an empty stream
    /// fails instead of decoding to nothing.
    #[test]
    fn gzip_reads_a_single_member_like_java() {
        let first = Compression::Gzip.encode(b"Horizon").unwrap();
        let second = Compression::Gzip.encode(b" trailing").unwrap();
        let concatenated = [first, second].concat();
        assert_eq!(
            Compression::Gzip.decode(&concatenated, 1000).unwrap(),
            b"Horizon"
        );
        assert!(Compression::Gzip.decode(&[], 1000).is_err());
    }
    #[test]
    fn checksums_reject_corruption() {
        for codec in [Compression::Gzip, Compression::Zlib, Compression::Lz4] {
            let mut encoded = codec.encode(b"Horizon world data").unwrap();
            let i = if codec == Compression::Lz4 {
                17
            } else {
                encoded.len() - 5
            };
            encoded[i] ^= 1;
            assert!(codec.decode(&encoded, 1000).is_err());
        }
    }
}
