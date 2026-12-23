//! Strict region reads for carrier recovery (issue arismoko/horizon#2413, slice 2 part B).
//!
//! Recovery does not go through the ordinary chunk loader, which treats
//! damage as absence and would happily generate terrain. This reader
//! addresses a region file directly and refuses everything it cannot
//! prove: a full 8 KiB header, an offset and sector count inside the
//! file, a non-zero entry, and a payload that decompresses and decodes,
//! external `.mcc` streams included. An affected chunk that is not on
//! disk is [`Strict::Missing`] — corruption, not absence — and nothing
//! here ever invents content.
//!
//! Bedrock harmonization: Anvil `.mca`/`.mcc` is the Java/Horizon
//! storage boundary, not velors' live Bedrock store. This reader is
//! therefore wired only where a Java region is deliberately read
//! offline (the world tool's `get-block`), never as a synthetic
//! Bedrock-server chunk loader; a damaged Java chunk refuses there
//! instead of reading as absent and being regenerated or misreported.

use crate::compression::Compression;
use horizon_core::nbt::{self, Limits, NamedTag, Tag};
use horizon_core::position::ChunkPos;
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// A region sector, in bytes.
const SECTOR: u64 = 4096;
/// The region header: the offset and timestamp tables.
const HEADER: usize = 8192;
/// The most an external `.mcc` stream may hold, as the region writer
/// caps it.
const MAX_COMPRESSED: usize = 64 * 1024 * 1024;

/// Why a strictly read chunk did not read. `Missing` is a well-formed
/// region without the chunk; every other variant is damage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Strict {
    /// The region file does not exist at all.
    NoRegion,
    /// The chunk has no entry in this region.
    Missing,
    /// The header is short, so the offset table cannot be trusted.
    ShortHeader,
    /// The entry's sector range does not lie inside the file.
    EntryPastEof,
    /// Another entry claims some of the same sectors, so the payload
    /// cannot be proved to belong to the chunk asked for.
    OverlappingEntry,
    /// The payload's own length does not fit the entry's sectors.
    TruncatedPayload,
    /// The payload's compression byte is not one the writer writes.
    UnknownCompression(u8),
    /// The external `.mcc` stream the entry points at is gone.
    ExternalMissing,
    /// An external stub is not the one-sector, length-one stub the
    /// writer writes.
    MalformedExternalStub,
    /// The region file, or the chunk root's own `xPos`/`zPos`, names a
    /// different chunk than the one asked for.
    WrongChunk,
    /// The payload does not decompress, or the NBT does not decode.
    Undecodable(String),
    /// Plain I/O.
    Io(String),
}
impl Strict {
    /// Whether this refusal means damage rather than a well-formed
    /// absence. Damage refuses the world's load.
    pub fn is_damage(&self) -> bool {
        !matches!(self, Self::NoRegion | Self::Missing)
    }
}
impl fmt::Display for Strict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRegion => write!(f, "region file does not exist"),
            Self::Missing => write!(f, "chunk has no region entry"),
            Self::ShortHeader => write!(f, "region header is short"),
            Self::EntryPastEof => write!(f, "region entry lies past the file"),
            Self::OverlappingEntry => write!(f, "region entries overlap"),
            Self::TruncatedPayload => write!(f, "chunk payload does not fit its sectors"),
            Self::UnknownCompression(byte) => write!(f, "unknown compression byte {byte}"),
            Self::ExternalMissing => write!(f, "the external .mcc stream is missing"),
            Self::MalformedExternalStub => write!(f, "external chunk stub is malformed"),
            Self::WrongChunk => write!(f, "region entry holds a different chunk"),
            Self::Undecodable(why) => write!(f, "payload does not decode: {why}"),
            Self::Io(error) => write!(f, "region I/O: {error}"),
        }
    }
}
impl std::error::Error for Strict {}
use std::fmt;

/// One header entry's sector range, `None` for an absent chunk. The
/// single decoder for the offset table: the target entry and the
/// overlap scan must read entries identically.
fn entry_range(header: &[u8], index: usize) -> Option<(u64, u64)> {
    let entry = u32::from_be_bytes(header[index * 4..index * 4 + 4].try_into().unwrap());
    (entry != 0).then(|| (u64::from(entry >> 8), u64::from(entry & 255)))
}

/// The region file a chunk belongs to.
fn region_path(directory: &Path, chunk: ChunkPos) -> PathBuf {
    directory.join(format!("r.{}.{}.mca", chunk.x >> 5, chunk.z >> 5))
}

/// Reads `chunk` from `directory`'s region strictly, returning its root
/// tag. `Ok(None)` is only a well-formed region without the chunk;
/// every damage is a typed [`Strict`] refusal.
pub fn read_chunk(directory: &Path, chunk: ChunkPos) -> Result<Option<NamedTag>, Strict> {
    read_chunk_file(&region_path(directory, chunk), chunk)
}

/// [`read_chunk`] for one named region file: the file's own
/// `r.<x>.<z>.mca` coordinates must be `chunk`'s region (the local
/// slot alone would happily return another region's chunk), and an
/// external stream is taken from beside that file.
pub fn read_chunk_file(path: &Path, chunk: ChunkPos) -> Result<Option<NamedTag>, Strict> {
    let region = crate::region::position_from_path(path)
        .map_err(|error| Strict::Io(error.to_string()))?;
    if region != chunk.region() {
        return Err(Strict::WrongChunk);
    }
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut file = fs::File::open(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Strict::NoRegion,
        _ => Strict::Io(error.to_string()),
    })?;
    let file_len = file
        .metadata()
        .map_err(|e| Strict::Io(e.to_string()))?
        .len();
    // A full 8 KiB header, or nothing: a short header leaves the offset
    // table half-invented.
    let mut header = vec![0_u8; HEADER];
    file.read_exact(&mut header).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Strict::ShortHeader
        } else {
            Strict::Io(error.to_string())
        }
    })?;
    let index = (chunk.x.rem_euclid(32) + chunk.z.rem_euclid(32) * 32) as usize;
    let Some((start, sectors)) = entry_range(&header, index) else {
        return Ok(None);
    };
    // The entry must lie inside the file, payload header included.
    if start < 2 || sectors == 0 || (start + sectors) * SECTOR > file_len {
        return Err(Strict::EntryPastEof);
    }
    // No other entry may claim these sectors: an intact payload
    // shared by two slots (a torn header write) is not proof of
    // either chunk, and a root without `xPos`/`zPos` cannot settle
    // the ownership the identity check below would otherwise give.
    // The strict header parser in `region.rs` refuses the same
    // overlap for a whole file; here only the asked-for range must
    // be uncontested, so damage elsewhere stays that chunk's.
    for other in 0..1024 {
        if other == index {
            continue;
        }
        if let Some((other_start, other_sectors)) = entry_range(&header, other) {
            if other_sectors != 0
                && other_start < start + sectors
                && start < other_start + other_sectors
            {
                return Err(Strict::OverlappingEntry);
            }
        }
    }
    file.seek(SeekFrom::Start(start * SECTOR))
        .map_err(|e| Strict::Io(e.to_string()))?;
    let mut head = [0_u8; 5];
    file.read_exact(&mut head).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Strict::TruncatedPayload
        } else {
            Strict::Io(error.to_string())
        }
    })?;
    let len = u32::from_be_bytes(head[..4].try_into().unwrap()) as u64;
    if len < 1 || len + 4 > sectors * SECTOR {
        return Err(Strict::TruncatedPayload);
    }
    let compression =
        Compression::try_from(head[4] & 127).map_err(|_| Strict::UnknownCompression(head[4]))?;
    let compressed = if head[4] & 128 != 0 {
        // The writer's stub is exactly one sector holding only the
        // five-byte head (`len` counts the compression byte alone); a
        // stub claiming inline bytes beside the external stream is
        // damage, not a second payload to choose between.
        if sectors != 1 || len != 1 {
            return Err(Strict::MalformedExternalStub);
        }
        // The stub says nothing about the stream's size; the external file
        // must exist and hold at most what the writer caps.
        let external = directory.join(format!("c.{}.{}.mcc", chunk.x, chunk.z));
        let mut data = Vec::new();
        fs::File::open(&external)
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => Strict::ExternalMissing,
                _ => Strict::Io(error.to_string()),
            })?
            .take((MAX_COMPRESSED + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|e| Strict::Io(e.to_string()))?;
        if data.len() > MAX_COMPRESSED {
            return Err(Strict::TruncatedPayload);
        }
        data
    } else {
        let mut data = vec![0_u8; (len - 1) as usize];
        file.read_exact(&mut data).map_err(|error| {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                Strict::TruncatedPayload
            } else {
                Strict::Io(error.to_string())
            }
        })?;
        data
    };
    let raw = compression
        .decode(&compressed, MAX_COMPRESSED)
        .map_err(|e| Strict::Undecodable(e.to_string()))?;
    let (root, used) =
        nbt::read_named(&raw, Limits::saved()).map_err(|e| Strict::Undecodable(e.to_string()))?;
    if used != raw.len() {
        return Err(Strict::Undecodable("bytes follow the chunk root".into()));
    }
    // A header entry can point at another chunk's intact payload.
    // The root's own coordinates, when it carries them, must name the
    // chunk asked for; a root without them makes no claim to check
    // (the ordinary loader defaults them to 0, 0). A root carrying
    // only one of the pair proves neither axis: the writer always
    // writes both, so a lone coordinate is a torn identity, not a
    // claim the matching axis can settle on its own.
    let mut claimed = 0;
    for (key, want) in [("xPos", chunk.x), ("zPos", chunk.z)] {
        if let Some(tag) = root.tag.get(key) {
            claimed += 1;
            let held = match tag {
                Tag::Byte(v) => Some(i64::from(*v)),
                Tag::Short(v) => Some(i64::from(*v)),
                Tag::Int(v) => Some(i64::from(*v)),
                Tag::Long(v) => Some(*v),
                _ => None,
            };
            if held != Some(i64::from(want)) {
                return Err(Strict::WrongChunk);
            }
        }
    }
    if claimed == 1 {
        return Err(Strict::WrongChunk);
    }
    Ok(Some(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-region-strict-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn root(x: i32, z: i32) -> Vec<u8> {
        nbt::write_named(
            &NamedTag::new(
                "",
                Tag::compound([("xPos", Tag::Int(x)), ("zPos", Tag::Int(z))]),
            ),
            Limits::saved(),
        )
        .unwrap()
    }

    /// One region file holding `payload` inline at `chunk`, or an
    /// external stub of the given shape when `external` is set.
    fn region(dir: &Path, chunk: ChunkPos, payload: &[u8], external: Option<(u32, u32)>) -> PathBuf {
        let mut bytes = vec![0_u8; HEADER + SECTOR as usize];
        let index = (chunk.x.rem_euclid(32) + chunk.z.rem_euclid(32) * 32) as usize;
        let (sectors, len, codec) = match external {
            Some((sectors, len)) => (sectors, len, 3 | 128),
            None => (1, payload.len() as u32 + 1, 3),
        };
        bytes[index * 4..index * 4 + 4].copy_from_slice(&((2 << 8) | sectors).to_be_bytes());
        bytes[HEADER..HEADER + 4].copy_from_slice(&len.to_be_bytes());
        bytes[HEADER + 4] = codec;
        if external.is_none() {
            bytes[HEADER + 5..HEADER + 5 + payload.len()].copy_from_slice(payload);
        }
        let at = chunk.region();
        let path = dir.join(format!("r.{}.{}.mca", at.x, at.z));
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn strict_read_proves_the_chunk_it_was_asked_for() {
        let dir = scratch("identity");
        let chunk = ChunkPos::new(-33, 40);
        let path = region(&dir, chunk, &root(chunk.x, chunk.z), None);
        let read = read_chunk_file(&path, chunk).unwrap().unwrap();
        assert_eq!(read.tag.get("xPos"), Some(&Tag::Int(-33)));
        // The same local slot in another region is a different chunk.
        assert_eq!(
            read_chunk_file(&path, ChunkPos::new(chunk.x + 32, chunk.z)),
            Err(Strict::WrongChunk)
        );
        // An intact payload for another chunk behind this entry is
        // damage, not this chunk.
        let path = region(&dir, chunk, &root(chunk.x + 1, chunk.z), None);
        assert_eq!(read_chunk_file(&path, chunk), Err(Strict::WrongChunk));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sector_range_claimed_twice_proves_neither_chunk() {
        let dir = scratch("overlap");
        let chunk = ChunkPos::new(3, 4);
        let path = region(&dir, chunk, &root(3, 4), None);
        assert!(read_chunk_file(&path, chunk).unwrap().is_some());
        // The neighbouring slot now claims the same sector: the
        // payload's ownership is contested even though it decodes
        // and names this chunk.
        let mut bytes = fs::read(&path).unwrap();
        let index = (3 + 4 * 32) * 4;
        let entry: [u8; 4] = bytes[index..index + 4].try_into().unwrap();
        bytes[index + 4..index + 8].copy_from_slice(&entry);
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_chunk_file(&path, chunk),
            Err(Strict::OverlappingEntry)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_stub_must_be_the_writers_stub() {
        let dir = scratch("stub");
        let chunk = ChunkPos::new(3, 4);
        // Well-formed stub, stream gone: its own refusal.
        let path = region(&dir, chunk, &[], Some((1, 1)));
        assert_eq!(read_chunk_file(&path, chunk), Err(Strict::ExternalMissing));
        fs::write(dir.join("c.3.4.mcc"), root(3, 4)).unwrap();
        assert!(read_chunk_file(&path, chunk).unwrap().is_some());
        // A stub claiming inline bytes beside the stream refuses.
        let path = region(&dir, chunk, &[], Some((1, 9)));
        assert_eq!(
            read_chunk_file(&path, chunk),
            Err(Strict::MalformedExternalStub)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lone_coordinate_proves_neither_axis() {
        let dir = scratch("partial-identity");
        let chunk = ChunkPos::new(3, 4);
        // Each axis alone, naming this chunk correctly, still refuses:
        // the missing axis is exactly what would distinguish this
        // payload from another region's chunk in the same local slot.
        for entries in [
            vec![("xPos", Tag::Int(3))],
            vec![("zPos", Tag::Int(4))],
        ] {
            let payload = nbt::write_named(
                &NamedTag::new("", Tag::compound(entries)),
                Limits::saved(),
            )
            .unwrap();
            let path = region(&dir, chunk, &payload, None);
            assert_eq!(read_chunk_file(&path, chunk), Err(Strict::WrongChunk));
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
