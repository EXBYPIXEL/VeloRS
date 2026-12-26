//! Real Bedrock downloaded-map import (lane A: parser/converter).
//!
//! Reads a vanilla Bedrock world from a folder (`level.dat` + `db/`),
//! a `.mcworld`, a `.zip`, or a `.mctemplate` (same zip shape), including
//! a single nested top folder inside the archive, and converts it into a
//! compact native lazy store inside the target directory:
//!
//! * `velors-import.dat` — sorted chunk index up front, then one
//!   deflated, paletted payload per chunk. Opening the store reads only
//!   the index; chunk payloads are read/inflated on demand, so a huge
//!   imported map does not load all blocks into RAM.
//! * `velors-import.json` — [`ImportedMetadata`] (the commit marker:
//!   it is renamed into place last).
//!
//! Conversion details:
//! * Bedrock LevelDB (Mojang variant): `.ldb`/`.sst` tables and `.log`
//!   write-ahead logs, raw/snappy/zlib blocks, internal keys with the
//!   newest sequence winning and deletions honoured. CRCs are not
//!   verified (a torn tail record in a log simply ends that log).
//! * `level.dat` little-endian NBT with its 8-byte header.
//! * Chunk keys for dimensions 0/1/2; SubChunkPrefix versions 1/8/9
//!   paletted storages including the second (waterlogged) layer;
//!   Data2D/Data3D heightmap + biomes; BlockEntity; Entity plus the
//!   modern `actorprefix`/`digp` entity storage; PendingTicks.
//!   HardcodedSpawnAreas records are recognised but not preserved
//!   (there is no field for them in [`ImportedChunk`]).
//! * Blocks convert by name+states through
//!   `registry().runtime_id_strict`. A known block with unusable states
//!   falls back to its closest valid state (unknown state keys dropped,
//!   then the default state). An unknown/newer block is looked up in
//!   the embedded downgrade substitute table by its exact state hash;
//!   if that also fails it becomes air. A runtime id that is not in
//!   the registry is never emitted. `unknown_blocks` /
//!   `substituted_blocks` in the metadata count block *instances*.
//!
//! Limits (documented, deliberate): legacy pre-1.0 `LegacyTerrain`
//! chunks and `BlockExtraData` are not converted; second-layer
//! non-water blocks are dropped; entity/block-entity NBT is preserved
//! as JSON in the sidecar record shapes, not re-typed field by field.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::bedrock_sidecar::{BlockEntity, EntitySpawn, PendingTick};
use crate::registry::StateValue;
use crate::worldgen::ChunkData;

// ---------------------------------------------------------------------
// Public API (integrator contract)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedMetadata {
    pub level_name: String,
    pub seed: i64,
    /// Player spawn position: block centre on x/z (`SpawnX + 0.5`),
    /// `SpawnY` as-is.
    pub spawn: [f64; 3],
    pub gamemode: Option<i32>,
    pub difficulty: Option<i32>,
    /// `"normal"`, `"flat"`, or `"void"`.
    pub generator: String,
    pub time: Option<i64>,
    pub chunk_count: usize,
    /// Indexed by dimension id 0 (overworld), 1 (nether), 2 (end).
    pub dimension_chunk_counts: [usize; 3],
    /// Block instances that became air because neither the registry
    /// nor the downgrade substitute table knew them.
    pub unknown_blocks: usize,
    /// Block instances placed via a substitute/default state instead
    /// of their exact name+states.
    pub substituted_blocks: usize,
}

#[derive(Clone, Debug)]
pub struct ImportedChunk {
    pub dimension: i32,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub chunk: ChunkData,
    /// Waterlogged bitmap, bit `sub*4096 + (lx<<8|lz<<4|ly)` with
    /// `sub = (y+64)/16`, LSB-first per byte; trailing zero bytes
    /// trimmed (empty when nothing is waterlogged).
    pub water: Vec<u8>,
    pub block_entities: Vec<BlockEntity>,
    pub entities: Vec<EntitySpawn>,
    pub ticks: Vec<PendingTick>,
}

pub struct ImportedWorldStore {
    metadata: ImportedMetadata,
    /// Sorted by (dimension, chunk_x, chunk_z); payload offsets are
    /// absolute file offsets into `velors-import.dat`.
    index: Vec<IndexEntry>,
    file: Mutex<File>,
}

#[derive(Clone, Copy, Debug)]
struct IndexEntry {
    dimension: i32,
    chunk_x: i32,
    chunk_z: i32,
    offset: u64,
    len: u32,
}

impl ImportedWorldStore {
    pub fn metadata(&self) -> &ImportedMetadata {
        &self.metadata
    }

    pub fn contains(&self, dim: i32, cx: i32, cz: i32) -> bool {
        self.find(dim, cx, cz).is_some()
    }

    pub fn chunk(
        &self,
        dim: i32,
        cx: i32,
        cz: i32,
    ) -> Option<Result<ImportedChunk, String>> {
        let entry = *self.find(dim, cx, cz)?;
        Some(self.read_chunk(&entry))
    }

    /// Open the native store in `dir`. `Ok(None)` when `dir` holds no
    /// imported store at all; `Err` when a store is present but
    /// partial/corrupt.
    pub fn open_native(dir: &Path) -> Result<Option<Arc<Self>>, String> {
        let dat_path = dir.join(STORE_DAT);
        let json_path = dir.join(STORE_JSON);
        if !dat_path.is_file() && !json_path.is_file() {
            return Ok(None);
        }
        let metadata = read_metadata_file(dir)?
            .ok_or_else(|| format!("{STORE_JSON} missing in {}", dir.display()))?;
        let mut file = File::open(&dat_path)
            .map_err(|e| format!("open {}: {e}", dat_path.display()))?;
        let file_len = file
            .metadata()
            .map_err(|e| format!("stat {}: {e}", dat_path.display()))?
            .len();
        let mut head = [0u8; HEADER_LEN as usize];
        file.read_exact(&mut head)
            .map_err(|e| format!("read {} header: {e}", dat_path.display()))?;
        if &head[0..8] != STORE_MAGIC {
            return Err(format!("{}: bad magic", dat_path.display()));
        }
        let count = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
        if count > MAX_CHUNKS {
            return Err(format!("{}: chunk count {count} over cap", dat_path.display()));
        }
        let index_bytes = (count as u64)
            .checked_mul(INDEX_ENTRY_LEN)
            .ok_or("index size overflow")?;
        if HEADER_LEN + index_bytes > file_len {
            return Err(format!("{}: truncated index", dat_path.display()));
        }
        let mut raw = vec![0u8; index_bytes as usize];
        file.read_exact(&mut raw)
            .map_err(|e| format!("read {} index: {e}", dat_path.display()))?;
        let mut index = Vec::with_capacity(count);
        for i in 0..count {
            let b = &raw[i * INDEX_ENTRY_LEN as usize..];
            let dimension = i32::from_le_bytes(b[0..4].try_into().unwrap());
            let chunk_x = i32::from_le_bytes(b[4..8].try_into().unwrap());
            let chunk_z = i32::from_le_bytes(b[8..12].try_into().unwrap());
            let offset = u64::from_le_bytes(b[12..20].try_into().unwrap());
            let len = u32::from_le_bytes(b[20..24].try_into().unwrap());
            if offset < HEADER_LEN + index_bytes
                || offset.checked_add(len as u64).map_or(true, |end| end > file_len)
            {
                return Err(format!(
                    "{}: payload for ({dimension},{chunk_x},{chunk_z}) out of bounds",
                    dat_path.display()
                ));
            }
            index.push(IndexEntry { dimension, chunk_x, chunk_z, offset, len });
        }
        if index.windows(2).any(|w| {
            (w[0].dimension, w[0].chunk_x, w[0].chunk_z)
                >= (w[1].dimension, w[1].chunk_x, w[1].chunk_z)
        }) {
            return Err(format!("{}: index not sorted/unique", dat_path.display()));
        }
        Ok(Some(Arc::new(Self { metadata, index, file: Mutex::new(file) })))
    }

    fn find(&self, dim: i32, cx: i32, cz: i32) -> Option<&IndexEntry> {
        self.index
            .binary_search_by(|e| {
                (e.dimension, e.chunk_x, e.chunk_z).cmp(&(dim, cx, cz))
            })
            .ok()
            .map(|i| &self.index[i])
    }

    fn read_chunk(&self, entry: &IndexEntry) -> Result<ImportedChunk, String> {
        let mut compressed = vec![0u8; entry.len as usize];
        {
            let mut file = self.file.lock().map_err(|_| "store lock poisoned")?;
            file.seek(SeekFrom::Start(entry.offset))
                .map_err(|e| format!("seek chunk payload: {e}"))?;
            file.read_exact(&mut compressed)
                .map_err(|e| format!("read chunk payload: {e}"))?;
        }
        let payload = inflate_capped(&compressed, MAX_PAYLOAD)?;
        decode_chunk_payload(entry, self.metadata.seed, &payload)
    }
}

/// True when `dir` itself is a Bedrock world folder
/// (`level.dat` file + `db/` directory).
pub fn is_bedrock_world_dir(dir: &Path) -> bool {
    dir.join("level.dat").is_file() && dir.join("db").is_dir()
}

/// Import `source` (world folder, `.mcworld`, `.zip`, `.mctemplate`)
/// into `target_dir` as a native lazy store, atomically (temp files +
/// rename; a failure leaves no partial store and never deletes the
/// source). When `source == target_dir` is a world folder, the store
/// is written alongside its `level.dat`/`db`.
pub fn import_source(source: &Path, target_dir: &Path) -> Result<ImportedMetadata, String> {
    std::fs::create_dir_all(target_dir)
        .map_err(|e| format!("create {}: {e}", target_dir.display()))?;

    // Resolve the world folder, staging archive contents on disk when
    // the source is a zip-shaped file (db can be gigabytes; never hold
    // it in RAM).
    let mut staging: Option<PathBuf> = None;
    let world_dir: PathBuf = if source.is_dir() {
        resolve_world_dir(source).ok_or_else(|| {
            format!("{} is not a Bedrock world folder (no level.dat + db/)", source.display())
        })?
    } else if source.is_file() {
        let dir = target_dir.join(format!(
            ".velors-import-staging-{}-{}",
            std::process::id(),
            staging_nonce()
        ));
        let result = extract_archive(source, &dir);
        match result {
            Ok(()) => {
                staging = Some(dir.clone());
                dir
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        }
    } else {
        return Err(format!("source {} does not exist", source.display()));
    };

    let result = import_world_dir(&world_dir, target_dir, source);
    if let Some(dir) = staging {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// Read `velors-import.json` in `dir`; `Ok(None)` when absent.
pub fn read_metadata_file(dir: &Path) -> Result<Option<ImportedMetadata>, String> {
    let path = dir.join(STORE_JSON);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("parse {}: {e}", path.display()))?;
    metadata_from_json(&value).map(Some)
}

// ---------------------------------------------------------------------
// Caps (generous for real maps, bounded against hostile archives)
// ---------------------------------------------------------------------

const STORE_DAT: &str = "velors-import.dat";
const STORE_JSON: &str = "velors-import.json";
const STORE_MAGIC: &[u8; 8] = b"VIMP1\0\0\0";
const HEADER_LEN: u64 = 12; // magic + u32 chunk count
const INDEX_ENTRY_LEN: u64 = 24;

const MAX_ZIP_ENTRIES: usize = 500_000;
const MAX_ZIP_TOTAL_UNCOMPRESSED: u64 = 64 * 1024 * 1024 * 1024;
const MAX_ZIP_ENTRY_UNCOMPRESSED: u64 = 16 * 1024 * 1024 * 1024;
const MAX_DB_FILES: usize = 100_000;
const MAX_LEVELDB_ENTRIES: usize = 50_000_000;
const MAX_VALUE_LEN: usize = 32 * 1024 * 1024;
const MAX_BLOCK_DECOMPRESSED: usize = 128 * 1024 * 1024;
const MAX_CHUNKS: usize = 4_000_000;
const MAX_PALETTE: usize = 8192;
const MAX_PAYLOAD: usize = 64 * 1024 * 1024;
const MAX_NBT_NODES: usize = 8_000_000;
const MAX_NBT_DEPTH: usize = 64;
const MAX_LEVEL_DAT: u64 = 64 * 1024 * 1024;

fn staging_nonce() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn inflate_capped(data: &[u8], cap: usize) -> Result<Vec<u8>, String> {
    let mut decoder = flate2::read::DeflateDecoder::new(data);
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = decoder.read(&mut buf).map_err(|e| format!("inflate: {e}"))?;
        if n == 0 {
            break;
        }
        if out.len() + n > cap {
            return Err("inflated payload over cap".into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

fn deflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(3));
    encoder.write_all(data).map_err(|e| format!("deflate: {e}"))?;
    encoder.finish().map_err(|e| format!("deflate: {e}"))
}

// ---------------------------------------------------------------------
// Little-endian NBT
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(entries) => {
                entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Nbt::Byte(v) => Some(*v as i64),
            Nbt::Short(v) => Some(*v as i64),
            Nbt::Int(v) => Some(*v as i64),
            Nbt::Long(v) => Some(*v),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Nbt::Float(v) => Some(*v as f64),
            Nbt::Double(v) => Some(*v),
            _ => self.as_i64().map(|v| v as f64),
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::String(s) => Some(s),
            _ => None,
        }
    }
    fn to_json(&self) -> serde_json::Value {
        use serde_json::Value;
        match self {
            Nbt::Byte(v) => Value::from(*v as i64),
            Nbt::Short(v) => Value::from(*v as i64),
            Nbt::Int(v) => Value::from(*v as i64),
            Nbt::Long(v) => Value::from(*v),
            Nbt::Float(v) => serde_json::Number::from_f64(*v as f64)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            Nbt::Double(v) => serde_json::Number::from_f64(*v)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            Nbt::ByteArray(bytes) => {
                Value::Array(bytes.iter().map(|b| Value::from(*b as i8 as i64)).collect())
            }
            Nbt::String(s) => Value::String(s.clone()),
            Nbt::List(items) => Value::Array(items.iter().map(Nbt::to_json).collect()),
            Nbt::Compound(entries) => {
                let mut map = serde_json::Map::with_capacity(entries.len());
                for (k, v) in entries {
                    map.insert(k.clone(), v.to_json());
                }
                Value::Object(map)
            }
            Nbt::IntArray(items) => {
                Value::Array(items.iter().map(|v| Value::from(*v as i64)).collect())
            }
            Nbt::LongArray(items) => {
                Value::Array(items.iter().map(|v| Value::from(*v)).collect())
            }
        }
    }
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
    nodes: usize,
}

impl<'a> NbtReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, nodes: 0 }
    }
    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.remaining() < n {
            return Err("NBT: unexpected end".into());
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i8(&mut self) -> Result<i8, String> {
        Ok(self.u8()? as i8)
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, String> {
        let len = u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as usize;
        let bytes = self.take(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
    fn count(&mut self, elem_size: usize) -> Result<usize, String> {
        let n = self.i32()?;
        if n < 0 {
            return Err("NBT: negative length".into());
        }
        let n = n as usize;
        if n.checked_mul(elem_size).map_or(true, |need| need > self.remaining()) {
            return Err("NBT: length overruns data".into());
        }
        Ok(n)
    }

    fn value(&mut self, tag: u8, depth: usize) -> Result<Nbt, String> {
        self.nodes += 1;
        if self.nodes > MAX_NBT_NODES {
            return Err("NBT: node cap exceeded".into());
        }
        if depth > MAX_NBT_DEPTH {
            return Err("NBT: nesting too deep".into());
        }
        Ok(match tag {
            1 => Nbt::Byte(self.i8()?),
            2 => Nbt::Short(self.i16()?),
            3 => Nbt::Int(self.i32()?),
            4 => Nbt::Long(self.i64()?),
            5 => Nbt::Float(self.f32()?),
            6 => Nbt::Double(self.f64()?),
            7 => {
                let n = self.count(1)?;
                Nbt::ByteArray(self.take(n)?.to_vec())
            }
            8 => Nbt::String(self.string()?),
            9 => {
                let elem_tag = self.u8()?;
                let n = self.count(0)?;
                if elem_tag == 0 && n > 0 {
                    return Err("NBT: list of End with elements".into());
                }
                if n > MAX_NBT_NODES {
                    return Err("NBT: list too long".into());
                }
                let mut items = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    items.push(self.value(elem_tag, depth + 1)?);
                }
                Nbt::List(items)
            }
            10 => {
                let mut entries = Vec::new();
                loop {
                    let child_tag = self.u8()?;
                    if child_tag == 0 {
                        break;
                    }
                    let name = self.string()?;
                    let child = self.value(child_tag, depth + 1)?;
                    entries.push((name, child));
                    if entries.len() > MAX_NBT_NODES {
                        return Err("NBT: compound too large".into());
                    }
                }
                Nbt::Compound(entries)
            }
            11 => {
                let n = self.count(4)?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.i32()?);
                }
                Nbt::IntArray(items)
            }
            12 => {
                let n = self.count(8)?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.i64()?);
                }
                Nbt::LongArray(items)
            }
            other => return Err(format!("NBT: unknown tag {other}")),
        })
    }

    /// One named root tag (Bedrock roots carry an empty name).
    fn root(&mut self) -> Result<Nbt, String> {
        let tag = self.u8()?;
        if tag == 0 {
            return Err("NBT: empty root".into());
        }
        let _name = self.string()?;
        self.value(tag, 0)
    }
}

/// Parse a buffer of concatenated named-root compounds (block entity /
/// entity / palette-entry sequences). Trailing zero padding is allowed.
fn parse_nbt_sequence(data: &[u8], cap: usize) -> Result<Vec<Nbt>, String> {
    let mut reader = NbtReader::new(data);
    let mut out = Vec::new();
    while reader.remaining() > 0 {
        if reader.data[reader.pos..].iter().all(|&b| b == 0) {
            break;
        }
        out.push(reader.root()?);
        if out.len() > cap {
            return Err("NBT sequence over cap".into());
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// Snappy (raw block format, as used by LevelDB)
// ---------------------------------------------------------------------

fn snappy_decompress(data: &[u8], cap: usize) -> Result<Vec<u8>, String> {
    let mut pos = 0usize;
    // Varint uncompressed length.
    let mut expected: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *data.get(pos).ok_or("snappy: truncated length")?;
        pos += 1;
        expected |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return Err("snappy: length varint too long".into());
        }
    }
    if expected > cap as u64 {
        return Err("snappy: decompressed size over cap".into());
    }
    let expected = expected as usize;
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    while pos < data.len() {
        let tag = data[pos];
        pos += 1;
        match tag & 0x03 {
            0 => {
                // Literal.
                let mut len = (tag >> 2) as usize;
                if len >= 60 {
                    let extra = len - 59;
                    if pos + extra > data.len() {
                        return Err("snappy: truncated literal length".into());
                    }
                    len = 0;
                    for i in 0..extra {
                        len |= (data[pos + i] as usize) << (8 * i);
                    }
                    pos += extra;
                }
                len += 1;
                if pos + len > data.len() || out.len() + len > expected {
                    return Err("snappy: literal overrun".into());
                }
                out.extend_from_slice(&data[pos..pos + len]);
                pos += len;
            }
            kind => {
                let (len, offset) = match kind {
                    1 => {
                        let b = *data.get(pos).ok_or("snappy: truncated copy")?;
                        pos += 1;
                        (4 + ((tag >> 2) & 0x7) as usize,
                         (((tag as usize) & 0xe0) << 3) | b as usize)
                    }
                    2 => {
                        if pos + 2 > data.len() {
                            return Err("snappy: truncated copy".into());
                        }
                        let offset =
                            u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap())
                                as usize;
                        pos += 2;
                        (1 + (tag >> 2) as usize, offset)
                    }
                    _ => {
                        if pos + 4 > data.len() {
                            return Err("snappy: truncated copy".into());
                        }
                        let offset =
                            u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap())
                                as usize;
                        pos += 4;
                        (1 + (tag >> 2) as usize, offset)
                    }
                };
                if offset == 0 || offset > out.len() || out.len() + len > expected {
                    return Err("snappy: copy overrun".into());
                }
                let start = out.len() - offset;
                for i in 0..len {
                    let byte = out[start + i];
                    out.push(byte);
                }
            }
        }
    }
    if out.len() != expected {
        return Err("snappy: length mismatch".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// Bedrock LevelDB (Mojang variant)
// ---------------------------------------------------------------------

const LEVELDB_MAGIC: u64 = 0xdb47_7524_8b80_fb57;

#[derive(Clone, Debug)]
enum ValueLoc {
    /// Value lives in a table data block; re-read on demand so the
    /// index pass never holds all block data in RAM.
    Table { file: usize, offset: u64, len: u64 },
    /// Value came from a `.log` write batch (kept inline; logs are
    /// the un-compacted tail of a world).
    Inline(Vec<u8>),
}

struct LevelDb {
    files: Vec<PathBuf>,
    /// user key -> (newest sequence, location or None when deleted)
    index: HashMap<Vec<u8>, (u64, Option<ValueLoc>)>,
    block_cache: Mutex<HashMap<(usize, u64), Arc<Vec<(Vec<u8>, Vec<u8>)>>>>,
}

fn read_varint(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut value: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *data.get(*pos).ok_or("leveldb: truncated varint")?;
        *pos += 1;
        value |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift > 63 {
            return Err("leveldb: varint too long".into());
        }
    }
}

fn read_block_handle(data: &[u8], pos: &mut usize) -> Result<(u64, u64), String> {
    let offset = read_varint(data, pos)?;
    let len = read_varint(data, pos)?;
    Ok((offset, len))
}

/// Decompress one table block (payload + 1 compression byte + 4 CRC
/// bytes; CRC intentionally not verified).
fn decompress_block(raw: &[u8], compression: u8) -> Result<Vec<u8>, String> {
    match compression {
        0 => {
            if raw.len() > MAX_BLOCK_DECOMPRESSED {
                return Err("leveldb: block over cap".into());
            }
            Ok(raw.to_vec())
        }
        1 => snappy_decompress(raw, MAX_BLOCK_DECOMPRESSED),
        // Mojang's fork adds zlib as compression type 2.
        2 => {
            let mut decoder = flate2::read::ZlibDecoder::new(raw);
            let mut out = Vec::new();
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = decoder
                    .read(&mut buf)
                    .map_err(|e| format!("leveldb zlib block: {e}"))?;
                if n == 0 {
                    break;
                }
                if out.len() + n > MAX_BLOCK_DECOMPRESSED {
                    return Err("leveldb: block over cap".into());
                }
                out.extend_from_slice(&buf[..n]);
            }
            Ok(out)
        }
        other => Err(format!("leveldb: unknown block compression {other}")),
    }
}

/// Parse a LevelDB block (prefix-compressed entries + restart array)
/// into (internal key, value) pairs.
fn parse_block(data: &[u8]) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
    if data.len() < 4 {
        return Err("leveldb: block too short".into());
    }
    let restarts = u32::from_le_bytes(data[data.len() - 4..].try_into().unwrap()) as usize;
    let entries_end = data
        .len()
        .checked_sub(4 + restarts.checked_mul(4).ok_or("leveldb: restart overflow")?)
        .ok_or("leveldb: restart array overruns block")?;
    let mut entries = Vec::new();
    let mut pos = 0usize;
    let mut last_key: Vec<u8> = Vec::new();
    while pos < entries_end {
        let shared = read_varint(data, &mut pos)? as usize;
        let non_shared = read_varint(data, &mut pos)? as usize;
        let value_len = read_varint(data, &mut pos)? as usize;
        if shared > last_key.len() {
            return Err("leveldb: shared prefix overruns last key".into());
        }
        if pos + non_shared + value_len > entries_end {
            return Err("leveldb: entry overruns block".into());
        }
        let mut key = last_key[..shared].to_vec();
        key.extend_from_slice(&data[pos..pos + non_shared]);
        pos += non_shared;
        let value = data[pos..pos + value_len].to_vec();
        pos += value_len;
        if value_len > MAX_VALUE_LEN {
            return Err("leveldb: value over cap".into());
        }
        last_key = key.clone();
        entries.push((key, value));
        if entries.len() > MAX_LEVELDB_ENTRIES {
            return Err("leveldb: entry cap exceeded".into());
        }
    }
    Ok(entries)
}

fn split_internal_key(internal: &[u8]) -> Option<(&[u8], u64, u8)> {
    if internal.len() < 8 {
        return None;
    }
    let (user, tail) = internal.split_at(internal.len() - 8);
    let packed = u64::from_le_bytes(tail.try_into().unwrap());
    Some((user, packed >> 8, (packed & 0xff) as u8))
}

impl LevelDb {
    fn open(db_dir: &Path) -> Result<LevelDb, String> {
        let mut tables: Vec<PathBuf> = Vec::new();
        let mut logs: Vec<PathBuf> = Vec::new();
        let read_dir = std::fs::read_dir(db_dir)
            .map_err(|e| format!("read {}: {e}", db_dir.display()))?;
        for entry in read_dir {
            let entry = entry.map_err(|e| format!("read {}: {e}", db_dir.display()))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if !path.is_file() {
                continue;
            }
            if lower.ends_with(".ldb") || lower.ends_with(".sst") {
                tables.push(path);
            } else if lower.ends_with(".log") {
                logs.push(path);
            }
            // LOCK / CURRENT / MANIFEST-* / *.dbtmp carry no chunk data.
        }
        tables.sort();
        logs.sort();
        if tables.len() + logs.len() > MAX_DB_FILES {
            return Err("leveldb: too many db files".into());
        }
        let mut db = LevelDb {
            files: Vec::new(),
            index: HashMap::new(),
            block_cache: Mutex::new(HashMap::new()),
        };
        for path in &tables {
            db.index_table(path)?;
        }
        for path in &logs {
            db.index_log(path)?;
        }
        Ok(db)
    }

    fn record(&mut self, user_key: &[u8], seq: u64, loc: Option<ValueLoc>) {
        match self.index.get(user_key) {
            Some(&(existing_seq, _)) if existing_seq > seq => {}
            _ => {
                self.index.insert(user_key.to_vec(), (seq, loc));
            }
        }
    }

    fn read_table_block(
        file: &mut File,
        file_len: u64,
        offset: u64,
        len: u64,
    ) -> Result<Vec<u8>, String> {
        // Block payload + 5-byte trailer (compression + CRC).
        if offset.checked_add(len).and_then(|e| e.checked_add(5)).map_or(true, |e| e > file_len)
        {
            return Err("leveldb: block handle out of bounds".into());
        }
        if len > MAX_BLOCK_DECOMPRESSED as u64 {
            return Err("leveldb: block over cap".into());
        }
        let mut raw = vec![0u8; len as usize + 5];
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("leveldb seek: {e}"))?;
        file.read_exact(&mut raw).map_err(|e| format!("leveldb read block: {e}"))?;
        let compression = raw[len as usize];
        decompress_block(&raw[..len as usize], compression)
    }

    fn index_table(&mut self, path: &Path) -> Result<(), String> {
        let file_id = self.files.len();
        self.files.push(path.to_path_buf());
        let mut file =
            File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let file_len = file
            .metadata()
            .map_err(|e| format!("stat {}: {e}", path.display()))?
            .len();
        if file_len < 48 {
            return Err(format!("{}: table too short", path.display()));
        }
        let mut footer = [0u8; 48];
        file.seek(SeekFrom::Start(file_len - 48))
            .map_err(|e| format!("leveldb seek: {e}"))?;
        file.read_exact(&mut footer)
            .map_err(|e| format!("leveldb read footer: {e}"))?;
        let magic = u64::from_le_bytes(footer[40..48].try_into().unwrap());
        if magic != LEVELDB_MAGIC {
            return Err(format!("{}: bad table magic", path.display()));
        }
        // Footer: metaindex handle, index handle, padding, magic.
        let mut pos = 0usize;
        let _metaindex = read_block_handle(&footer, &mut pos)?;
        let (index_offset, index_len) = read_block_handle(&footer, &mut pos)?;
        let index_block = Self::read_table_block(&mut file, file_len, index_offset, index_len)?;
        for (_separator, handle) in parse_block(&index_block)? {
            let mut handle_pos = 0usize;
            let (offset, len) = read_block_handle(&handle, &mut handle_pos)?;
            let block = Self::read_table_block(&mut file, file_len, offset, len)?;
            for (internal_key, _value) in parse_block(&block)? {
                if let Some((user_key, seq, kind)) = split_internal_key(&internal_key) {
                    let loc = if kind == 0 {
                        None // deletion tombstone
                    } else {
                        Some(ValueLoc::Table { file: file_id, offset, len })
                    };
                    self.record(user_key, seq, loc);
                }
                if self.index.len() > MAX_LEVELDB_ENTRIES {
                    return Err("leveldb: entry cap exceeded".into());
                }
            }
        }
        Ok(())
    }

    fn index_log(&mut self, path: &Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        // 32 KiB blocks of records: crc32 u32, length u16, type u8.
        // A torn/corrupt tail (crash mid-write) ends the log quietly.
        let mut batch: Vec<u8> = Vec::new();
        let mut in_batch = false;
        let mut pos = 0usize;
        while pos + 7 <= data.len() {
            let block_remaining = 32 * 1024 - (pos % (32 * 1024));
            if block_remaining < 7 {
                pos += block_remaining;
                continue;
            }
            let len = u16::from_le_bytes(data[pos + 4..pos + 6].try_into().unwrap()) as usize;
            let kind = data[pos + 6];
            pos += 7;
            if pos + len > data.len() || len > block_remaining - 7 {
                break; // torn tail
            }
            let payload = &data[pos..pos + len];
            pos += len;
            match kind {
                1 => {
                    // Full record.
                    self.apply_write_batch(payload)?;
                    in_batch = false;
                }
                2 => {
                    batch.clear();
                    batch.extend_from_slice(payload);
                    in_batch = true;
                }
                3 => {
                    if in_batch {
                        batch.extend_from_slice(payload);
                        if batch.len() > MAX_VALUE_LEN * 4 {
                            return Err("leveldb: log batch over cap".into());
                        }
                    }
                }
                4 => {
                    if in_batch {
                        batch.extend_from_slice(payload);
                        let complete = std::mem::take(&mut batch);
                        self.apply_write_batch(&complete)?;
                    }
                    in_batch = false;
                }
                _ => break, // unknown record type: stop this log
            }
        }
        Ok(())
    }

    fn apply_write_batch(&mut self, batch: &[u8]) -> Result<(), String> {
        if batch.len() < 12 {
            return Ok(()); // torn header
        }
        let mut seq = u64::from_le_bytes(batch[0..8].try_into().unwrap());
        let mut pos = 12usize; // sequence + count
        while pos < batch.len() {
            let kind = batch[pos];
            pos += 1;
            let key_len = match read_varint(batch, &mut pos) {
                Ok(v) => v as usize,
                Err(_) => break,
            };
            if pos + key_len > batch.len() {
                break;
            }
            let key = &batch[pos..pos + key_len];
            pos += key_len;
            match kind {
                0 => self.record(key, seq, None),
                1 => {
                    let value_len = match read_varint(batch, &mut pos) {
                        Ok(v) => v as usize,
                        Err(_) => break,
                    };
                    if value_len > MAX_VALUE_LEN {
                        return Err("leveldb: value over cap".into());
                    }
                    if pos + value_len > batch.len() {
                        break;
                    }
                    let value = batch[pos..pos + value_len].to_vec();
                    pos += value_len;
                    self.record(key, seq, Some(ValueLoc::Inline(value)));
                }
                _ => break,
            }
            seq += 1;
            if self.index.len() > MAX_LEVELDB_ENTRIES {
                return Err("leveldb: entry cap exceeded".into());
            }
        }
        Ok(())
    }

    /// Fetch the newest live value for `key`, if any.
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let Some((seq, loc)) = self.index.get(key) else {
            return Ok(None);
        };
        let Some(loc) = loc else {
            return Ok(None); // deleted
        };
        match loc {
            ValueLoc::Inline(value) => Ok(Some(value.clone())),
            ValueLoc::Table { file, offset, len } => {
                let entries = self.table_block_entries(*file, *offset, *len)?;
                let mut best: Option<(u64, &Vec<u8>)> = None;
                for (internal_key, value) in entries.iter() {
                    if let Some((user_key, entry_seq, kind)) =
                        split_internal_key(internal_key)
                    {
                        if user_key == key && kind != 0 && entry_seq <= *seq {
                            if best.map_or(true, |(best_seq, _)| entry_seq >= best_seq) {
                                best = Some((entry_seq, value));
                            }
                        }
                    }
                }
                Ok(best.map(|(_, value)| value.clone()))
            }
        }
    }

    fn table_block_entries(
        &self,
        file_id: usize,
        offset: u64,
        len: u64,
    ) -> Result<Arc<Vec<(Vec<u8>, Vec<u8>)>>, String> {
        if let Ok(cache) = self.block_cache.lock() {
            if let Some(entries) = cache.get(&(file_id, offset)) {
                return Ok(entries.clone());
            }
        }
        let path = &self.files[file_id];
        let mut file =
            File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let file_len = file.metadata().map_err(|e| format!("stat: {e}"))?.len();
        let block = Self::read_table_block(&mut file, file_len, offset, len)?;
        let entries = Arc::new(parse_block(&block)?);
        if let Ok(mut cache) = self.block_cache.lock() {
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert((file_id, offset), entries.clone());
        }
        Ok(entries)
    }
}

// ---------------------------------------------------------------------
// Block conversion (name+states -> registry runtime id)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConvertKind {
    Exact,
    Substituted,
    UnknownAir,
}

/// Legacy palette names renamed by later Bedrock versions. Only
/// unambiguous renames; everything else goes through the substitute
/// table / air path.
fn legacy_rename(name: &str) -> Option<&'static str> {
    Some(match name {
        "minecraft:grass" => "minecraft:grass_block",
        "minecraft:grass_path" => "minecraft:dirt_path",
        "minecraft:tallgrass" => "minecraft:short_grass",
        _ => return None,
    })
}

/// One palette entry: name plus states in both shapes the conversion
/// needs (plain values for the registry, raw NBT encoding for the
/// exact state hash the substitute table is keyed by).
struct PaletteEntry {
    name: String,
    plain: Vec<(String, StateValue)>,
    encoded: Vec<(String, u8, Vec<u8>)>,
}

fn palette_entry_from_nbt(nbt: &Nbt) -> Result<PaletteEntry, String> {
    let raw_name = nbt
        .get("name")
        .and_then(Nbt::as_str)
        .ok_or("subchunk palette entry without name")?;
    let name = if raw_name.contains(':') {
        raw_name.to_string()
    } else {
        format!("minecraft:{raw_name}")
    };
    let mut plain = Vec::new();
    let mut encoded = Vec::new();
    if let Some(Nbt::Compound(states)) = nbt.get("states") {
        for (key, value) in states {
            match value {
                Nbt::Byte(v) => {
                    plain.push((key.clone(), StateValue::Int(*v as i64)));
                    encoded.push((key.clone(), 1, vec![*v as u8]));
                }
                Nbt::Short(v) => {
                    plain.push((key.clone(), StateValue::Int(*v as i64)));
                    encoded.push((key.clone(), 2, v.to_le_bytes().to_vec()));
                }
                Nbt::Int(v) => {
                    plain.push((key.clone(), StateValue::Int(*v as i64)));
                    encoded.push((key.clone(), 3, v.to_le_bytes().to_vec()));
                }
                Nbt::Long(v) => {
                    plain.push((key.clone(), StateValue::Int(*v)));
                    encoded.push((key.clone(), 4, v.to_le_bytes().to_vec()));
                }
                Nbt::String(s) => {
                    plain.push((key.clone(), StateValue::Str(s.clone())));
                    let mut bytes = Vec::with_capacity(2 + s.len());
                    bytes.extend_from_slice(&(s.len() as u16).to_le_bytes());
                    bytes.extend_from_slice(s.as_bytes());
                    encoded.push((key.clone(), 8, bytes));
                }
                _ => {} // non-scalar state: ignore for conversion
            }
        }
    }
    Ok(PaletteEntry { name, plain, encoded })
}

fn convert_palette_entry(entry: &PaletteEntry) -> (i32, ConvertKind) {
    let registry = crate::registry::registry();
    // Exact name+states.
    if let Some(id) = registry.runtime_id_strict(&entry.name, &entry.plain) {
        return (id, ConvertKind::Exact);
    }
    // Legacy rename, exact states under the new name.
    if let Some(renamed) = legacy_rename(&entry.name) {
        if let Some(id) = registry.runtime_id_strict(renamed, &entry.plain) {
            return (id, ConvertKind::Substituted);
        }
    }
    // Newer exact state (known or unknown name): the embedded
    // downgrade substitute table maps its exact state hash to the
    // closest registry state. This runs before the lossy
    // drop-unknown-keys fallback below, which would otherwise
    // flatten e.g. a newer door's facing to the default.
    let hash = crate::codec::block_hash(&entry.name, &entry.encoded);
    if registry.by_hash.contains_key(&hash) {
        return (hash, ConvertKind::Exact);
    }
    if let Ok(table) = crate::bedrock_sidecar::embedded_block_table() {
        if let Some(&substitute) = table.downgrade.get(&hash) {
            if registry.by_hash.contains_key(&substitute) {
                return (substitute, ConvertKind::Substituted);
            }
        }
    }
    // Known block, unusable states: drop unknown state keys and
    // retry, then the default state. Never an invalid runtime id.
    if let Some(def) = registry.block(&entry.name) {
        let filtered: Vec<(String, StateValue)> = entry
            .plain
            .iter()
            .filter(|(key, _)| def.state_keys.iter().any(|known| known == key))
            .cloned()
            .collect();
        if filtered.len() != entry.plain.len() {
            if let Some(id) = registry.runtime_id_strict(&entry.name, &filtered) {
                return (id, ConvertKind::Substituted);
            }
        }
        if let Some(id) = registry.runtime_id_strict(&entry.name, &[]) {
            return (id, ConvertKind::Substituted);
        }
    }
    (crate::registry::air_hash(), ConvertKind::UnknownAir)
}

fn convert_biome(id: i32) -> i32 {
    if !(0..=u16::MAX as i32).contains(&id) {
        return crate::worldgen::BIOME_PLAINS;
    }
    if let Ok(table) = crate::bedrock_sidecar::embedded_biome_table() {
        if let Some(&substitute) = table.downgrade.get(&(id as u32)) {
            return substitute as i32;
        }
    }
    id
}

// ---------------------------------------------------------------------
// Paletted storage (subchunk layers and Data3D biome storages)
// ---------------------------------------------------------------------

/// Decode one paletted storage's index array. `data` starts at the
/// storage header byte; returns (indices, bytes consumed including
/// header and words, but not the palette that follows).
fn decode_storage_indices(data: &[u8]) -> Result<(Vec<u16>, usize), String> {
    let header = *data.first().ok_or("storage: empty")?;
    let bits = (header >> 1) as usize;
    if !matches!(bits, 0 | 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16) {
        return Err(format!("storage: invalid bits-per-block {bits}"));
    }
    if bits == 0 {
        return Ok((vec![0; 4096], 1));
    }
    let per_word = 32 / bits;
    let word_count = 4096usize.div_ceil(per_word);
    let byte_len = 1 + word_count * 4;
    if data.len() < byte_len {
        return Err("storage: truncated words".into());
    }
    let mask = (1u32 << bits) - 1;
    let mut indices = vec![0u16; 4096];
    for word_index in 0..word_count {
        let word = u32::from_le_bytes(
            data[1 + word_index * 4..1 + word_index * 4 + 4].try_into().unwrap(),
        );
        for slot in 0..per_word {
            let index = word_index * per_word + slot;
            if index >= 4096 {
                break;
            }
            indices[index] = ((word >> (slot * bits)) & mask) as u16;
        }
    }
    Ok((indices, byte_len))
}

struct DecodedLayer {
    /// Runtime id per palette entry, with its conversion kind.
    palette: Vec<(i32, ConvertKind)>,
    /// Palette names (water detection for the second layer).
    names: Vec<String>,
    indices: Vec<u16>,
}

/// Decode one subchunk block storage (header + words + NBT palette).
/// Returns the layer and bytes consumed.
fn decode_block_storage(data: &[u8]) -> Result<(DecodedLayer, usize), String> {
    let (indices, mut pos) = decode_storage_indices(data)?;
    if data.len() < pos + 4 {
        return Err("storage: truncated palette count".into());
    }
    let palette_len = i32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
    pos += 4;
    if palette_len < 0 || palette_len as usize > MAX_PALETTE {
        return Err(format!("storage: palette size {palette_len} over cap"));
    }
    let palette_len = palette_len as usize;
    if palette_len == 0 {
        return Err("storage: empty palette".into());
    }
    // Palette entries are concatenated named-root compounds; parse
    // exactly palette_len of them so the caller can continue at the
    // next storage.
    let mut reader = NbtReader::new(&data[pos..]);
    let mut palette = Vec::with_capacity(palette_len);
    let mut names = Vec::with_capacity(palette_len);
    for _ in 0..palette_len {
        let entry_nbt = reader.root()?;
        let entry = palette_entry_from_nbt(&entry_nbt)?;
        names.push(entry.name.clone());
        palette.push(convert_palette_entry(&entry));
    }
    pos += reader.pos;
    if indices.iter().any(|&i| i as usize >= palette_len) {
        return Err("storage: palette index out of range".into());
    }
    Ok((DecodedLayer { palette, names, indices }, pos))
}

/// Decode one Data3D biome storage (header + words + i32 palette).
fn decode_biome_storage(data: &[u8]) -> Result<(Vec<i32>, usize), String> {
    let (indices, mut pos) = decode_storage_indices(data)?;
    if data.len() < pos + 4 {
        return Err("biome storage: truncated palette count".into());
    }
    let palette_len = i32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
    pos += 4;
    if palette_len <= 0 || palette_len as usize > MAX_PALETTE {
        return Err(format!("biome storage: palette size {palette_len} over cap"));
    }
    let palette_len = palette_len as usize;
    if data.len() < pos + palette_len * 4 {
        return Err("biome storage: truncated palette".into());
    }
    let mut palette = Vec::with_capacity(palette_len);
    for i in 0..palette_len {
        palette.push(i32::from_le_bytes(
            data[pos + i * 4..pos + i * 4 + 4].try_into().unwrap(),
        ));
    }
    pos += palette_len * 4;
    let mut biomes = Vec::with_capacity(4096);
    for &index in &indices {
        let id = palette
            .get(index as usize)
            .ok_or("biome storage: palette index out of range")?;
        biomes.push(convert_biome(*id));
    }
    Ok((biomes, pos))
}

// ---------------------------------------------------------------------
// Chunk keys
// ---------------------------------------------------------------------

const TAG_DATA3D: u8 = 43;
const TAG_DATA2D: u8 = 45;
const TAG_SUBCHUNK: u8 = 47;
const TAG_BLOCK_ENTITY: u8 = 49;
const TAG_ENTITY: u8 = 50;
const TAG_PENDING_TICKS: u8 = 51;
const TAG_HARDCODED_SPAWN_AREAS: u8 = 56;

#[derive(Default)]
struct ChunkKeys {
    /// subchunk y index (signed, y = index*16) -> leveldb key
    subchunks: BTreeMap<i8, Vec<u8>>,
    data2d: Option<Vec<u8>>,
    data3d: Option<Vec<u8>>,
    block_entity: Option<Vec<u8>>,
    entity: Option<Vec<u8>>,
    pending_ticks: Option<Vec<u8>>,
    hardcoded_spawn_areas: bool,
}

/// Parse a chunk key: cx i32 LE, cz i32 LE, [dimension i32 LE],
/// tag u8, [subchunk index i8]. Returns (dim, cx, cz, tag, sub).
fn parse_chunk_key(key: &[u8]) -> Option<(i32, i32, i32, u8, Option<i8>)> {
    let cx = i32::from_le_bytes(key.get(0..4)?.try_into().ok()?);
    let cz = i32::from_le_bytes(key.get(4..8)?.try_into().ok()?);
    match key.len() {
        9 => Some((0, cx, cz, key[8], None)),
        10 => Some((0, cx, cz, key[8], Some(key[9] as i8))),
        13 => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            Some((dim, cx, cz, key[12], None))
        }
        14 => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            Some((dim, cx, cz, key[12], Some(key[13] as i8)))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------
// Chunk conversion
// ---------------------------------------------------------------------

struct ConvertedChunk {
    chunk: ChunkData,
    water: Vec<u8>,
    block_entities: Vec<BlockEntity>,
    entities: Vec<EntitySpawn>,
    ticks: Vec<PendingTick>,
    unknown_blocks: usize,
    substituted_blocks: usize,
}

const MIN_Y: i32 = -64;
const MAX_Y: i32 = 319;
const SUBCHUNKS: usize = 24;

fn empty_chunk(cx: i32, cz: i32, seed: i64) -> ChunkData {
    ChunkData {
        cx,
        cz,
        seed,
        blocks: vec![crate::registry::air_hash(); 4096],
        heights: [MIN_Y; 256],
        biomes: [crate::worldgen::BIOME_PLAINS; 256],
        cave_quarts: Box::new([None; 1536]),
        top_y: MIN_Y,
    }
}

fn is_water_name(name: &str) -> bool {
    name == "minecraft:water" || name == "minecraft:flowing_water"
}

#[allow(clippy::too_many_arguments)]
fn convert_chunk(
    db: &LevelDb,
    dim: i32,
    cx: i32,
    cz: i32,
    keys: &ChunkKeys,
    actor_uids: &[i64],
    actor_keys: &HashMap<i64, Vec<u8>>,
    seed: i64,
) -> Result<ConvertedChunk, String> {
    let air = crate::registry::air_hash();
    let mut chunk = empty_chunk(cx, cz, seed);
    chunk.blocks = vec![air; SUBCHUNKS * 4096];
    let mut water = vec![0u8; SUBCHUNKS * 4096 / 8];
    let mut unknown_blocks = 0usize;
    let mut substituted_blocks = 0usize;

    for (&key_sub, key) in &keys.subchunks {
        let Some(value) = db.get(key)? else { continue };
        if value.is_empty() {
            continue;
        }
        let (sub_y, layers) = decode_subchunk(&value, key_sub)?;
        let sub = (sub_y - MIN_Y) / 16;
        if !(0..SUBCHUNKS as i32).contains(&sub) {
            continue; // outside the stored column
        }
        let sub = sub as usize;
        let base = sub * 4096;
        let Some(first) = layers.first() else { continue };
        for (i, &palette_index) in first.indices.iter().enumerate() {
            let (runtime, kind) = first.palette[palette_index as usize];
            chunk.blocks[base + i] = runtime;
            match kind {
                ConvertKind::Exact => {}
                ConvertKind::Substituted => substituted_blocks += 1,
                ConvertKind::UnknownAir => unknown_blocks += 1,
            }
        }
        // Second layer: waterlogged state. Water under air becomes a
        // plain water block; water under a solid sets the bitmap.
        if let Some(second) = layers.get(1) {
            for (i, &palette_index) in second.indices.iter().enumerate() {
                if !is_water_name(&second.names[palette_index as usize]) {
                    continue;
                }
                let current = chunk.blocks[base + i];
                if current == air {
                    chunk.blocks[base + i] = second.palette[palette_index as usize].0;
                } else if !is_water_name(&first.names[first.indices[i] as usize]) {
                    let bit = base + i;
                    water[bit / 8] |= 1 << (bit % 8);
                }
            }
        }
    }

    // Heights/top from the converted blocks (stored heightmaps can
    // disagree after edits; blocks are ground truth).
    let mut top_y = MIN_Y;
    for lx in 0..16usize {
        for lz in 0..16usize {
            let mut height = MIN_Y;
            for sub in (0..SUBCHUNKS).rev() {
                let mut found = false;
                for ly in (0..16usize).rev() {
                    if chunk.blocks[sub * 4096 + (lx << 8) + (lz << 4) + ly] != air {
                        height = MIN_Y + (sub * 16 + ly) as i32;
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            chunk.heights[lx * 16 + lz] = height;
            top_y = top_y.max(height);
        }
    }
    chunk.top_y = top_y;
    let keep_subs = (((top_y - MIN_Y) / 16) as usize + 1).clamp(1, SUBCHUNKS);
    chunk.blocks.truncate(keep_subs * 4096);
    while water.last() == Some(&0) {
        water.pop();
    }

    apply_biomes(db, dim, keys, &mut chunk)?;

    let mut block_entities = Vec::new();
    if let Some(key) = &keys.block_entity {
        if let Some(value) = db.get(key)? {
            for nbt in parse_nbt_sequence(&value, 100_000)? {
                if let Some(record) = block_entity_from_nbt(&nbt) {
                    block_entities.push(record);
                }
            }
        }
    }

    let mut entities = Vec::new();
    if let Some(key) = &keys.entity {
        if let Some(value) = db.get(key)? {
            for nbt in parse_nbt_sequence(&value, 100_000)? {
                if let Some(record) = entity_from_nbt(&nbt) {
                    entities.push(record);
                }
            }
        }
    }
    // Modern actor storage: digp digest -> actorprefix records.
    for uid in actor_uids {
        if let Some(key) = actor_keys.get(uid) {
            if let Some(value) = db.get(key)? {
                let mut reader = NbtReader::new(&value);
                if let Ok(nbt) = reader.root() {
                    if let Some(record) = entity_from_nbt(&nbt) {
                        entities.push(record);
                    }
                }
            }
        }
    }

    let mut ticks = Vec::new();
    if let Some(key) = &keys.pending_ticks {
        if let Some(value) = db.get(key)? {
            ticks = pending_ticks_from_nbt(&value)?;
        }
    }

    Ok(ConvertedChunk {
        chunk,
        water,
        block_entities,
        entities,
        ticks,
        unknown_blocks,
        substituted_blocks,
    })
}

/// Decode a SubChunkPrefix value (versions 1/8/9). Returns the
/// subchunk base y and its layers (1 = blocks, 2 = waterlogged).
fn decode_subchunk(
    value: &[u8],
    key_sub: i8,
) -> Result<(i32, Vec<DecodedLayer>), String> {
    let version = value[0];
    let (sub_y, layer_count, mut pos) = match version {
        1 => (key_sub as i32 * 16, 1usize, 1usize),
        8 => {
            let count = *value.get(1).ok_or("subchunk v8: truncated")? as usize;
            (key_sub as i32 * 16, count, 2usize)
        }
        9 => {
            let count = *value.get(1).ok_or("subchunk v9: truncated")? as usize;
            let y_index = *value.get(2).ok_or("subchunk v9: truncated")? as i8;
            (y_index as i32 * 16, count, 3usize)
        }
        other => return Err(format!("subchunk: unsupported version {other}")),
    };
    if layer_count > 4 {
        return Err(format!("subchunk: layer count {layer_count} over cap"));
    }
    let mut layers = Vec::with_capacity(layer_count);
    for _ in 0..layer_count {
        let (layer, consumed) = decode_block_storage(&value[pos..])?;
        pos += consumed;
        layers.push(layer);
    }
    Ok((sub_y, layers))
}

fn apply_biomes(
    db: &LevelDb,
    dim: i32,
    keys: &ChunkKeys,
    chunk: &mut ChunkData,
) -> Result<(), String> {
    // Data3D wins over Data2D when both exist.
    if let Some(key) = &keys.data3d {
        if let Some(value) = db.get(key)? {
            if value.len() >= 512 {
                let mut storages: Vec<Vec<i32>> = Vec::new();
                let mut pos = 512usize; // heightmap i16[256]
                while pos < value.len() && storages.len() < 32 {
                    let (biomes, consumed) = decode_biome_storage(&value[pos..])?;
                    pos += consumed;
                    storages.push(biomes);
                }
                if !storages.is_empty() {
                    // Base y of the first storage. Overworld worlds
                    // written before the height extension carry 16
                    // storages from y=0; current worlds carry 24
                    // from y=-64. Nether/end start at y=0.
                    let base_y = if dim == 0 && storages.len() >= SUBCHUNKS {
                        MIN_Y
                    } else if dim == 0 && storages.len() > 16 {
                        MAX_Y + 1 - storages.len() as i32 * 16
                    } else {
                        0
                    };
                    let biome_at = |lx: usize, y: i32, lz: usize| -> Option<i32> {
                        let rel = y - base_y;
                        if rel < 0 {
                            return None;
                        }
                        let storage = storages.get((rel / 16) as usize)?;
                        Some(storage[(lx << 8) + (lz << 4) + (rel % 16) as usize])
                    };
                    for lx in 0..16usize {
                        for lz in 0..16usize {
                            let height = chunk.heights[lx * 16 + lz];
                            if let Some(biome) = biome_at(lx, height.max(base_y), lz)
                                .or_else(|| biome_at(lx, base_y, lz))
                            {
                                chunk.biomes[lx * 16 + lz] = biome;
                            }
                        }
                    }
                    // Cave quarts: sample each quart cell origin.
                    for sub in 0..SUBCHUNKS {
                        for lyq in 0..4usize {
                            let y = MIN_Y + (sub * 16 + lyq * 4) as i32;
                            for qx in 0..4usize {
                                for qz in 0..4usize {
                                    if let Some(biome) =
                                        biome_at(qx * 4, y, qz * 4)
                                    {
                                        let surface =
                                            chunk.biomes[(qx * 4) * 16 + qz * 4];
                                        if biome != surface {
                                            chunk.cave_quarts
                                                [sub * 64 + (lyq * 4 + qx) * 4 + qz] =
                                                Some(biome);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Ok(());
                }
            }
        }
    }
    if let Some(key) = &keys.data2d {
        if let Some(value) = db.get(key)? {
            // Heightmap i16[256], then biome u8[256], both indexed
            // z*16+x; ChunkData biomes are lx*16+lz.
            if value.len() >= 512 + 256 {
                for lx in 0..16usize {
                    for lz in 0..16usize {
                        chunk.biomes[lx * 16 + lz] =
                            convert_biome(value[512 + lz * 16 + lx] as i32);
                    }
                }
            }
        }
    }
    Ok(())
}

fn block_entity_from_nbt(nbt: &Nbt) -> Option<BlockEntity> {
    let x = nbt.get("x")?.as_i64()? as i32;
    let y = nbt.get("y")?.as_i64()? as i32;
    let z = nbt.get("z")?.as_i64()? as i32;
    Some(BlockEntity {
        x,
        y,
        z,
        loot_table: nbt
            .get("LootTable")
            .and_then(Nbt::as_str)
            .unwrap_or("")
            .to_string(),
        loot_seed: nbt.get("LootTableSeed").and_then(Nbt::as_i64),
        data_json: nbt.to_json().to_string(),
    })
}

fn entity_from_nbt(nbt: &Nbt) -> Option<EntitySpawn> {
    let identifier = nbt
        .get("identifier")
        .and_then(Nbt::as_str)
        .or_else(|| nbt.get("id").and_then(Nbt::as_str))?
        .to_string();
    let pos = match nbt.get("Pos") {
        Some(Nbt::List(items)) if items.len() >= 3 => [
            items[0].as_f64()?,
            items[1].as_f64()?,
            items[2].as_f64()?,
        ],
        _ => return None,
    };
    let (yaw, pitch) = match nbt.get("Rotation") {
        Some(Nbt::List(items)) if items.len() >= 2 => (
            items[0].as_f64().unwrap_or(0.0) as f32,
            items[1].as_f64().unwrap_or(0.0) as f32,
        ),
        _ => (0.0, 0.0),
    };
    let persistent = nbt
        .get("Persistent")
        .and_then(Nbt::as_i64)
        .or_else(|| nbt.get("isPersistent").and_then(Nbt::as_i64))
        .map(|v| v != 0)
        .unwrap_or(false);
    Some(EntitySpawn {
        x: pos[0],
        y: pos[1],
        z: pos[2],
        yaw,
        pitch,
        identifier,
        event: String::new(),
        persistent,
        source: "import".to_string(),
        one_in: 0,
        loot_table: nbt
            .get("LootTable")
            .and_then(Nbt::as_str)
            .unwrap_or("")
            .to_string(),
        nbt_json: nbt.to_json().to_string(),
    })
}

fn pending_ticks_from_nbt(value: &[u8]) -> Result<Vec<PendingTick>, String> {
    let mut reader = NbtReader::new(value);
    let root = reader.root()?;
    let current_tick = root.get("currentTick").and_then(Nbt::as_i64).unwrap_or(0);
    let list = match root.get("tickList") {
        Some(Nbt::List(items)) => items.clone(),
        _ => return Ok(Vec::new()),
    };
    let mut ticks = Vec::new();
    for item in &list {
        let (Some(x), Some(y), Some(z)) = (
            item.get("x").and_then(Nbt::as_i64),
            item.get("y").and_then(Nbt::as_i64),
            item.get("z").and_then(Nbt::as_i64),
        ) else {
            continue;
        };
        let Some(state) = item.get("blockState") else { continue };
        let Ok(entry) = palette_entry_from_nbt(state) else { continue };
        let (block_hash, kind) = convert_palette_entry(&entry);
        if kind == ConvertKind::UnknownAir {
            continue;
        }
        let time = item.get("time").and_then(Nbt::as_i64).unwrap_or(current_tick);
        let delay = (time - current_tick).clamp(0, i32::MAX as i64) as i32;
        ticks.push(PendingTick {
            x: x as i32,
            y: y as i32,
            z: z as i32,
            block_hash,
            delay,
        });
        if ticks.len() > 1_000_000 {
            return Err("pending ticks over cap".into());
        }
    }
    Ok(ticks)
}

// ---------------------------------------------------------------------
// Native store payload codec (compact paletted, deflated by caller)
// ---------------------------------------------------------------------

struct PayloadWriter {
    buf: Vec<u8>,
}
impl PayloadWriter {
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.buf.extend_from_slice(v);
    }
    fn string(&mut self, v: &str) {
        self.bytes(v.as_bytes());
    }
}

struct PayloadReader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> PayloadReader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.data.len().saturating_sub(self.pos) < n {
            return Err("payload: truncated".into());
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = self.u32()? as usize;
        if len > MAX_PAYLOAD {
            return Err("payload: field over cap".into());
        }
        Ok(self.take(len)?.to_vec())
    }
    fn string(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?).map_err(|_| "payload: bad utf8".to_string())
    }
    fn count(&mut self, cap: usize) -> Result<usize, String> {
        let n = self.u32()? as usize;
        if n > cap {
            return Err("payload: count over cap".into());
        }
        Ok(n)
    }
}

fn encode_chunk_payload(converted: &ConvertedChunk) -> Vec<u8> {
    let air = crate::registry::air_hash();
    let chunk = &converted.chunk;
    let mut w = PayloadWriter { buf: Vec::new() };
    w.u8(1); // payload version
    w.i32(chunk.top_y);
    for height in chunk.heights {
        w.u16(height as i16 as u16);
    }
    for biome in chunk.biomes {
        w.i32(biome);
    }
    // Cave quarts: bitmap + values for set cells.
    let mut bitmap = [0u8; 1536 / 8];
    let mut values = Vec::new();
    for (i, cell) in chunk.cave_quarts.iter().enumerate() {
        if let Some(biome) = cell {
            bitmap[i / 8] |= 1 << (i % 8);
            values.push(*biome);
        }
    }
    w.buf.extend_from_slice(&bitmap);
    w.u16(values.len() as u16);
    for value in values {
        w.i32(value);
    }
    // Subchunks: skip all-air, re-palette runtime ids, pack indices.
    let stored_subs = chunk.blocks.len() / 4096;
    let mut sub_payloads: Vec<Vec<u8>> = Vec::new();
    for sub in 0..stored_subs {
        let blocks = &chunk.blocks[sub * 4096..(sub + 1) * 4096];
        if blocks.iter().all(|&b| b == air) {
            continue;
        }
        let mut palette: Vec<i32> = Vec::new();
        let mut palette_index: HashMap<i32, u16> = HashMap::new();
        let mut indices = [0u16; 4096];
        for (i, &block) in blocks.iter().enumerate() {
            let index = *palette_index.entry(block).or_insert_with(|| {
                palette.push(block);
                (palette.len() - 1) as u16
            });
            indices[i] = index;
        }
        let bits = match palette.len() {
            1 => 0,
            2 => 1,
            3..=4 => 2,
            5..=8 => 3,
            9..=16 => 4,
            17..=32 => 5,
            33..=64 => 6,
            65..=256 => 8,
            _ => 16,
        };
        let mut sw = PayloadWriter { buf: Vec::new() };
        sw.u8(sub as u8);
        sw.u16(palette.len() as u16);
        for entry in &palette {
            sw.i32(*entry);
        }
        sw.u8(bits);
        if bits > 0 {
            let per_word = 32 / bits as usize;
            let word_count = 4096usize.div_ceil(per_word);
            sw.u16(word_count as u16);
            for word_index in 0..word_count {
                let mut word: u32 = 0;
                for slot in 0..per_word {
                    let index = word_index * per_word + slot;
                    if index < 4096 {
                        word |= (indices[index] as u32) << (slot * bits as usize);
                    }
                }
                sw.u32(word);
            }
        }
        sub_payloads.push(sw.buf);
    }
    w.u8(sub_payloads.len() as u8);
    for payload in sub_payloads {
        w.buf.extend_from_slice(&payload);
    }
    w.bytes(&converted.water);
    w.u32(converted.block_entities.len() as u32);
    for be in &converted.block_entities {
        w.i32(be.x);
        w.i32(be.y);
        w.i32(be.z);
        w.string(&be.loot_table);
        match be.loot_seed {
            Some(seed) => {
                w.u8(1);
                w.i64(seed);
            }
            None => w.u8(0),
        }
        w.string(&be.data_json);
    }
    w.u32(converted.entities.len() as u32);
    for entity in &converted.entities {
        w.f64(entity.x);
        w.f64(entity.y);
        w.f64(entity.z);
        w.f32(entity.yaw);
        w.f32(entity.pitch);
        w.string(&entity.identifier);
        w.string(&entity.event);
        w.u8(entity.persistent as u8);
        w.string(&entity.source);
        w.i32(entity.one_in);
        w.string(&entity.loot_table);
        w.string(&entity.nbt_json);
    }
    w.u32(converted.ticks.len() as u32);
    for tick in &converted.ticks {
        w.i32(tick.x);
        w.i32(tick.y);
        w.i32(tick.z);
        w.i32(tick.block_hash);
        w.i32(tick.delay);
    }
    w.buf
}

fn decode_chunk_payload(
    entry: &IndexEntry,
    seed: i64,
    payload: &[u8],
) -> Result<ImportedChunk, String> {
    let air = crate::registry::air_hash();
    let mut r = PayloadReader { data: payload, pos: 0 };
    if r.u8()? != 1 {
        return Err("payload: unsupported version".into());
    }
    let mut chunk = empty_chunk(entry.chunk_x, entry.chunk_z, seed);
    chunk.top_y = r.i32()?;
    for height in chunk.heights.iter_mut() {
        *height = r.u16()? as i16 as i32;
    }
    for biome in chunk.biomes.iter_mut() {
        *biome = r.i32()?;
    }
    let bitmap = r.take(1536 / 8)?.to_vec();
    let value_count = r.u16()? as usize;
    let mut values = Vec::with_capacity(value_count);
    for _ in 0..value_count {
        values.push(r.i32()?);
    }
    let mut value_iter = values.into_iter();
    for i in 0..1536 {
        if bitmap[i / 8] >> (i % 8) & 1 == 1 {
            chunk.cave_quarts[i] = value_iter.next();
        }
    }
    let sub_count = r.u8()? as usize;
    if sub_count > SUBCHUNKS {
        return Err("payload: subchunk count over cap".into());
    }
    chunk.blocks = vec![air; SUBCHUNKS * 4096];
    let mut highest_sub = 0usize;
    for _ in 0..sub_count {
        let sub = r.u8()? as usize;
        if sub >= SUBCHUNKS {
            return Err("payload: subchunk index out of range".into());
        }
        let palette_len = r.u16()? as usize;
        if palette_len == 0 || palette_len > MAX_PALETTE {
            return Err("payload: palette size over cap".into());
        }
        let mut palette = Vec::with_capacity(palette_len);
        for _ in 0..palette_len {
            palette.push(r.i32()?);
        }
        let bits = r.u8()? as usize;
        if !matches!(bits, 0 | 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16) {
            return Err("payload: invalid bits".into());
        }
        let base = sub * 4096;
        if bits == 0 {
            for slot in chunk.blocks[base..base + 4096].iter_mut() {
                *slot = palette[0];
            }
        } else {
            let word_count = r.u16()? as usize;
            let per_word = 32 / bits;
            if word_count != 4096usize.div_ceil(per_word) {
                return Err("payload: word count mismatch".into());
            }
            let mask = (1u32 << bits) - 1;
            for word_index in 0..word_count {
                let word = r.u32()?;
                for slot in 0..per_word {
                    let index = word_index * per_word + slot;
                    if index >= 4096 {
                        break;
                    }
                    let palette_index = ((word >> (slot * bits)) & mask) as usize;
                    chunk.blocks[base + index] = *palette
                        .get(palette_index)
                        .ok_or("payload: palette index out of range")?;
                }
            }
        }
        highest_sub = highest_sub.max(sub);
    }
    let keep_subs = (highest_sub + 1)
        .max((((chunk.top_y - MIN_Y) / 16) as usize + 1).clamp(1, SUBCHUNKS))
        .min(SUBCHUNKS);
    chunk.blocks.truncate(keep_subs * 4096);
    let water = r.bytes()?;
    let be_count = r.count(100_000)?;
    let mut block_entities = Vec::with_capacity(be_count);
    for _ in 0..be_count {
        let x = r.i32()?;
        let y = r.i32()?;
        let z = r.i32()?;
        let loot_table = r.string()?;
        let loot_seed = if r.u8()? == 1 { Some(r.i64()?) } else { None };
        let data_json = r.string()?;
        block_entities.push(BlockEntity { x, y, z, loot_table, loot_seed, data_json });
    }
    let entity_count = r.count(100_000)?;
    let mut entities = Vec::with_capacity(entity_count);
    for _ in 0..entity_count {
        entities.push(EntitySpawn {
            x: r.f64()?,
            y: r.f64()?,
            z: r.f64()?,
            yaw: r.f32()?,
            pitch: r.f32()?,
            identifier: r.string()?,
            event: r.string()?,
            persistent: r.u8()? != 0,
            source: r.string()?,
            one_in: r.i32()?,
            loot_table: r.string()?,
            nbt_json: r.string()?,
        });
    }
    let tick_count = r.count(1_000_000)?;
    let mut ticks = Vec::with_capacity(tick_count);
    for _ in 0..tick_count {
        ticks.push(PendingTick {
            x: r.i32()?,
            y: r.i32()?,
            z: r.i32()?,
            block_hash: r.i32()?,
            delay: r.i32()?,
        });
    }
    Ok(ImportedChunk {
        dimension: entry.dimension,
        chunk_x: entry.chunk_x,
        chunk_z: entry.chunk_z,
        chunk,
        water,
        block_entities,
        entities,
        ticks,
    })
}

// ---------------------------------------------------------------------
// Metadata JSON
// ---------------------------------------------------------------------

fn metadata_to_json(metadata: &ImportedMetadata) -> String {
    serde_json::json!({
        "level_name": metadata.level_name,
        "seed": metadata.seed,
        "spawn": metadata.spawn,
        "gamemode": metadata.gamemode,
        "difficulty": metadata.difficulty,
        "generator": metadata.generator,
        "time": metadata.time,
        "chunk_count": metadata.chunk_count,
        "dimension_chunk_counts": metadata.dimension_chunk_counts,
        "unknown_blocks": metadata.unknown_blocks,
        "substituted_blocks": metadata.substituted_blocks,
    })
    .to_string()
}

fn metadata_from_json(value: &serde_json::Value) -> Result<ImportedMetadata, String> {
    let get = |key: &str| value.get(key).ok_or_else(|| format!("metadata: missing {key}"));
    let spawn = get("spawn")?.as_array().ok_or("metadata: spawn not array")?;
    if spawn.len() != 3 {
        return Err("metadata: spawn must have 3 numbers".into());
    }
    let counts = get("dimension_chunk_counts")?
        .as_array()
        .ok_or("metadata: dimension_chunk_counts not array")?;
    if counts.len() != 3 {
        return Err("metadata: dimension_chunk_counts must have 3 numbers".into());
    }
    let opt_i32 = |key: &str| -> Result<Option<i32>, String> {
        match get(key)? {
            serde_json::Value::Null => Ok(None),
            v => v
                .as_i64()
                .map(|n| Some(n as i32))
                .ok_or_else(|| format!("metadata: {key} not a number")),
        }
    };
    Ok(ImportedMetadata {
        level_name: get("level_name")?
            .as_str()
            .ok_or("metadata: level_name not string")?
            .to_string(),
        seed: get("seed")?.as_i64().ok_or("metadata: seed not number")?,
        spawn: [
            spawn[0].as_f64().ok_or("metadata: spawn[0]")?,
            spawn[1].as_f64().ok_or("metadata: spawn[1]")?,
            spawn[2].as_f64().ok_or("metadata: spawn[2]")?,
        ],
        gamemode: opt_i32("gamemode")?,
        difficulty: opt_i32("difficulty")?,
        generator: get("generator")?
            .as_str()
            .ok_or("metadata: generator not string")?
            .to_string(),
        time: match get("time")? {
            serde_json::Value::Null => None,
            v => Some(v.as_i64().ok_or("metadata: time not number")?),
        },
        chunk_count: get("chunk_count")?
            .as_u64()
            .ok_or("metadata: chunk_count not number")? as usize,
        dimension_chunk_counts: [
            counts[0].as_u64().ok_or("metadata: counts[0]")? as usize,
            counts[1].as_u64().ok_or("metadata: counts[1]")? as usize,
            counts[2].as_u64().ok_or("metadata: counts[2]")? as usize,
        ],
        unknown_blocks: get("unknown_blocks")?
            .as_u64()
            .ok_or("metadata: unknown_blocks not number")? as usize,
        substituted_blocks: get("substituted_blocks")?
            .as_u64()
            .ok_or("metadata: substituted_blocks not number")? as usize,
    })
}

// ---------------------------------------------------------------------
// level.dat + world folder resolution + archive extraction
// ---------------------------------------------------------------------

struct LevelDat {
    level_name: String,
    seed: i64,
    spawn: [f64; 3],
    gamemode: Option<i32>,
    difficulty: Option<i32>,
    generator: String,
    time: Option<i64>,
}

fn parse_level_dat(bytes: &[u8]) -> Result<LevelDat, String> {
    // 8-byte header: storage version u32 LE, NBT length u32 LE.
    if bytes.len() < 8 {
        return Err("level.dat: too short".into());
    }
    let nbt_len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let nbt_bytes = if nbt_len > 0 && 8 + nbt_len <= bytes.len() {
        &bytes[8..8 + nbt_len]
    } else {
        &bytes[8..]
    };
    let mut reader = NbtReader::new(nbt_bytes);
    let root = reader.root().map_err(|e| format!("level.dat: {e}"))?;
    // Some writers nest everything under one compound child.
    let root = match &root {
        Nbt::Compound(entries)
            if root.get("LevelName").is_none()
                && root.get("RandomSeed").is_none()
                && entries.len() == 1 =>
        {
            entries[0].1.clone()
        }
        _ => root,
    };
    let int = |key: &str| root.get(key).and_then(Nbt::as_i64);
    let generator = {
        let flat_layers = root.get("FlatWorldLayers").and_then(Nbt::as_str);
        let is_flat = int("Generator") == Some(2) || flat_layers.is_some();
        if is_flat {
            // A flat preset whose layers are all air is a void world.
            let void = flat_layers.map_or(false, |layers| {
                let lower = layers.to_ascii_lowercase();
                lower.contains("\"block_name\": \"minecraft:air\"")
                    || lower.contains("\"block_name\":\"minecraft:air\"")
            }) && flat_layers.map_or(false, |layers| {
                !layers.to_ascii_lowercase().contains("bedrock")
                    && !layers.to_ascii_lowercase().contains("dirt")
                    && !layers.to_ascii_lowercase().contains("grass")
            });
            if void {
                "void".to_string()
            } else {
                "flat".to_string()
            }
        } else {
            "normal".to_string()
        }
    };
    Ok(LevelDat {
        level_name: root
            .get("LevelName")
            .and_then(Nbt::as_str)
            .unwrap_or("")
            .to_string(),
        seed: int("RandomSeed").unwrap_or(0),
        spawn: [
            int("SpawnX").unwrap_or(0) as f64 + 0.5,
            int("SpawnY").unwrap_or(64) as f64,
            int("SpawnZ").unwrap_or(0) as f64 + 0.5,
        ],
        gamemode: int("GameType").map(|v| v as i32),
        difficulty: int("Difficulty").map(|v| v as i32),
        generator,
        time: int("Time"),
    })
}

/// `dir` itself, or its single nested world subfolder.
fn resolve_world_dir(dir: &Path) -> Option<PathBuf> {
    if is_bedrock_world_dir(dir) {
        return Some(dir.to_path_buf());
    }
    let mut found: Option<PathBuf> = None;
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        if path.is_dir() && is_bedrock_world_dir(&path) {
            if found.is_some() {
                return None; // ambiguous
            }
            found = Some(path);
        }
    }
    found
}

/// Extract only `level.dat`, `levelname.txt`, and `db/*` regular
/// files from a zip-shaped archive into `staging`, honouring a single
/// nested top folder. Zip-slip paths and symlink entries are
/// rejected; entry/total sizes are capped.
fn extract_archive(source: &Path, staging: &Path) -> Result<(), String> {
    let file = File::open(source).map_err(|e| format!("open {}: {e}", source.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("{} is not a readable zip/mcworld: {e}", source.display()))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err("archive: entry count over cap".into());
    }
    // First pass: validate every name, find the world prefix
    // ("" or "folder/") from the shallowest level.dat.
    let mut prefix: Option<String> = None;
    let mut total_uncompressed: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("archive entry {i}: {e}"))?;
        let name = entry.name().to_string();
        validate_zip_name(&name)?;
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(format!("archive: symlink entry {name:?} rejected"));
            }
        }
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        if total_uncompressed > MAX_ZIP_TOTAL_UNCOMPRESSED {
            return Err("archive: total uncompressed size over cap".into());
        }
        if entry.size() > MAX_ZIP_ENTRY_UNCOMPRESSED {
            return Err(format!("archive: entry {name:?} over size cap"));
        }
        let normalized = name.replace('\\', "/");
        if normalized == "level.dat" || normalized.ends_with("/level.dat") {
            let candidate = normalized[..normalized.len() - "level.dat".len()].to_string();
            // Only root or a single top folder.
            if candidate.matches('/').count() <= 1 {
                match &prefix {
                    None => prefix = Some(candidate),
                    Some(existing) if candidate.len() < existing.len() => {
                        prefix = Some(candidate)
                    }
                    _ => {}
                }
            }
        }
    }
    let prefix = prefix.ok_or("archive: no level.dat (not a Bedrock world)")?;

    std::fs::create_dir_all(staging.join("db"))
        .map_err(|e| format!("create staging: {e}"))?;
    let mut copied_total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("archive entry {i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let normalized = entry.name().replace('\\', "/");
        let Some(relative) = normalized.strip_prefix(&prefix) else {
            continue;
        };
        // Only the files the importer reads; everything else in a
        // downloaded map (packs, screenshots) stays in the archive.
        let destination = if relative == "level.dat" || relative == "levelname.txt" {
            staging.join(relative)
        } else if let Some(db_file) = relative.strip_prefix("db/") {
            if db_file.is_empty() || db_file.contains('/') {
                continue;
            }
            staging.join("db").join(db_file)
        } else {
            continue;
        };
        let cap = if relative == "level.dat" {
            MAX_LEVEL_DAT
        } else {
            MAX_ZIP_ENTRY_UNCOMPRESSED
        };
        let mut out = File::create(&destination)
            .map_err(|e| format!("create {}: {e}", destination.display()))?;
        let mut limited = (&mut entry).take(cap + 1);
        let copied = std::io::copy(&mut limited, &mut out)
            .map_err(|e| format!("extract {relative}: {e}"))?;
        if copied > cap {
            return Err(format!("archive: entry {relative:?} over size cap"));
        }
        copied_total = copied_total.saturating_add(copied);
        if copied_total > MAX_ZIP_TOTAL_UNCOMPRESSED {
            return Err("archive: total uncompressed size over cap".into());
        }
    }
    if !is_bedrock_world_dir(staging) {
        return Err("archive: level.dat present but db/ missing or empty".into());
    }
    Ok(())
}

fn validate_zip_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("archive: empty entry name".into());
    }
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') && normalized[1..].starts_with('/') {
        return Err(format!("archive: absolute entry path {name:?} rejected"));
    }
    for component in normalized.split('/') {
        if component == ".." {
            return Err(format!("archive: zip-slip entry {name:?} rejected"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Import driver
// ---------------------------------------------------------------------

fn import_world_dir(
    world_dir: &Path,
    target_dir: &Path,
    source: &Path,
) -> Result<ImportedMetadata, String> {
    let level_dat_path = world_dir.join("level.dat");
    let level_dat_len = std::fs::metadata(&level_dat_path)
        .map_err(|e| format!("stat {}: {e}", level_dat_path.display()))?
        .len();
    if level_dat_len > MAX_LEVEL_DAT {
        return Err("level.dat over size cap".into());
    }
    let level_dat_bytes = std::fs::read(&level_dat_path)
        .map_err(|e| format!("read {}: {e}", level_dat_path.display()))?;
    let level = parse_level_dat(&level_dat_bytes)?;

    let level_name = if !level.level_name.trim().is_empty() {
        level.level_name.clone()
    } else if let Ok(text) = std::fs::read_to_string(world_dir.join("levelname.txt")) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            fallback_level_name(source)
        } else {
            trimmed
        }
    } else {
        fallback_level_name(source)
    };

    let db = LevelDb::open(&world_dir.join("db"))?;

    // Group live keys per chunk; collect actor storage on the side.
    let mut chunks: BTreeMap<(i32, i32, i32), ChunkKeys> = BTreeMap::new();
    let mut actor_keys: HashMap<i64, Vec<u8>> = HashMap::new();
    let mut digp: HashMap<(i32, i32, i32), Vec<u8>> = HashMap::new();
    for (key, (_seq, loc)) in &db.index {
        if loc.is_none() {
            continue; // deleted
        }
        if let Some(rest) = key.strip_prefix(b"actorprefix") {
            if rest.len() == 8 {
                let uid = i64::from_le_bytes(rest.try_into().unwrap());
                actor_keys.insert(uid, key.clone());
            }
            continue;
        }
        if let Some(rest) = key.strip_prefix(b"digp") {
            if let Some((dim, cx, cz)) = parse_chunk_coords(rest) {
                digp.insert((dim, cx, cz), key.clone());
            }
            continue;
        }
        let Some((dim, cx, cz, tag, sub)) = parse_chunk_key(key) else {
            continue;
        };
        if !(0..=2).contains(&dim) {
            continue;
        }
        match tag {
            TAG_SUBCHUNK | TAG_DATA2D | TAG_DATA3D | TAG_BLOCK_ENTITY | TAG_ENTITY
            | TAG_PENDING_TICKS | TAG_HARDCODED_SPAWN_AREAS => {}
            _ => continue,
        }
        let entry = chunks.entry((dim, cx, cz)).or_default();
        match tag {
            TAG_SUBCHUNK => {
                if let Some(sub) = sub {
                    entry.subchunks.insert(sub, key.clone());
                }
            }
            TAG_DATA2D => entry.data2d = Some(key.clone()),
            TAG_DATA3D => entry.data3d = Some(key.clone()),
            TAG_BLOCK_ENTITY => entry.block_entity = Some(key.clone()),
            TAG_ENTITY => entry.entity = Some(key.clone()),
            TAG_PENDING_TICKS => entry.pending_ticks = Some(key.clone()),
            TAG_HARDCODED_SPAWN_AREAS => entry.hardcoded_spawn_areas = true,
            _ => unreachable!(),
        }
    }
    if chunks.len() > MAX_CHUNKS {
        return Err("world: chunk count over cap".into());
    }

    // Stream payloads into a temp .dat with the index area reserved,
    // then seek back and fill the index. Rename into place only when
    // complete (json last, as the commit marker).
    let nonce = staging_nonce();
    let tmp_dat = target_dir.join(format!(".{STORE_DAT}.tmp-{}-{nonce}", std::process::id()));
    let tmp_json = target_dir.join(format!(".{STORE_JSON}.tmp-{}-{nonce}", std::process::id()));
    let result = (|| -> Result<ImportedMetadata, String> {
        let mut out = File::create(&tmp_dat)
            .map_err(|e| format!("create {}: {e}", tmp_dat.display()))?;
        let index_len = chunks.len() as u64 * INDEX_ENTRY_LEN;
        out.seek(SeekFrom::Start(HEADER_LEN + index_len))
            .map_err(|e| format!("seek temp store: {e}"))?;
        let mut offset = HEADER_LEN + index_len;
        let mut index: Vec<IndexEntry> = Vec::with_capacity(chunks.len());
        let mut dimension_chunk_counts = [0usize; 3];
        let mut unknown_blocks = 0usize;
        let mut substituted_blocks = 0usize;
        for (&(dim, cx, cz), keys) in &chunks {
            let actor_uids = match digp.get(&(dim, cx, cz)) {
                Some(digp_key) => match db.get(digp_key)? {
                    Some(value) => value
                        .chunks_exact(8)
                        .map(|b| i64::from_le_bytes(b.try_into().unwrap()))
                        .collect::<Vec<i64>>(),
                    None => Vec::new(),
                },
                None => Vec::new(),
            };
            let converted = convert_chunk(
                &db,
                dim,
                cx,
                cz,
                keys,
                &actor_uids,
                &actor_keys,
                level.seed,
            )
            .map_err(|e| format!("chunk ({dim},{cx},{cz}): {e}"))?;
            unknown_blocks += converted.unknown_blocks;
            substituted_blocks += converted.substituted_blocks;
            dimension_chunk_counts[dim as usize] += 1;
            let payload = deflate(&encode_chunk_payload(&converted))?;
            out.write_all(&payload).map_err(|e| format!("write store: {e}"))?;
            index.push(IndexEntry {
                dimension: dim,
                chunk_x: cx,
                chunk_z: cz,
                offset,
                len: payload.len() as u32,
            });
            offset += payload.len() as u64;
        }
        out.seek(SeekFrom::Start(0)).map_err(|e| format!("seek temp store: {e}"))?;
        out.write_all(STORE_MAGIC).map_err(|e| format!("write store: {e}"))?;
        out.write_all(&(index.len() as u32).to_le_bytes())
            .map_err(|e| format!("write store: {e}"))?;
        for entry in &index {
            let mut raw = [0u8; INDEX_ENTRY_LEN as usize];
            raw[0..4].copy_from_slice(&entry.dimension.to_le_bytes());
            raw[4..8].copy_from_slice(&entry.chunk_x.to_le_bytes());
            raw[8..12].copy_from_slice(&entry.chunk_z.to_le_bytes());
            raw[12..20].copy_from_slice(&entry.offset.to_le_bytes());
            raw[20..24].copy_from_slice(&entry.len.to_le_bytes());
            out.write_all(&raw).map_err(|e| format!("write store: {e}"))?;
        }
        out.sync_all().map_err(|e| format!("sync store: {e}"))?;
        drop(out);

        let metadata = ImportedMetadata {
            level_name: level_name.clone(),
            seed: level.seed,
            spawn: level.spawn,
            gamemode: level.gamemode,
            difficulty: level.difficulty,
            generator: level.generator.clone(),
            time: level.time,
            chunk_count: index.len(),
            dimension_chunk_counts,
            unknown_blocks,
            substituted_blocks,
        };
        std::fs::write(&tmp_json, metadata_to_json(&metadata))
            .map_err(|e| format!("write {}: {e}", tmp_json.display()))?;
        std::fs::rename(&tmp_dat, target_dir.join(STORE_DAT))
            .map_err(|e| format!("install store: {e}"))?;
        std::fs::rename(&tmp_json, target_dir.join(STORE_JSON))
            .map_err(|e| format!("install metadata: {e}"))?;
        Ok(metadata)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_dat);
        let _ = std::fs::remove_file(&tmp_json);
    }
    result
}

fn fallback_level_name(source: &Path) -> String {
    source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Imported World".to_string())
}

/// Chunk coordinates without a tag byte (the `digp` key shape).
fn parse_chunk_coords(key: &[u8]) -> Option<(i32, i32, i32)> {
    let cx = i32::from_le_bytes(key.get(0..4)?.try_into().ok()?);
    let cz = i32::from_le_bytes(key.get(4..8)?.try_into().ok()?);
    match key.len() {
        8 => Some((0, cx, cz)),
        12 => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            if (0..=2).contains(&dim) {
                Some((dim, cx, cz))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------
// Tests (synthetic LevelDB/NBT/zip fixtures)
// ---------------------------------------------------------------------

#[cfg(test)]
pub(crate) fn write_test_bedrock_world(dir: &Path) {
    tests::write_world(dir, false);
}

#[cfg(test)]
pub(crate) fn write_test_mcworld(path: &Path) {
    tests::zip_world(path, "");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-import-test-{}-{}-{label}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // -- NBT writer ---------------------------------------------------
    fn nbt_name(out: &mut Vec<u8>, name: &str) {
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    fn t_byte(name: &str, v: i8) -> Vec<u8> {
        let mut out = vec![1];
        nbt_name(&mut out, name);
        out.push(v as u8);
        out
    }
    fn t_int(name: &str, v: i32) -> Vec<u8> {
        let mut out = vec![3];
        nbt_name(&mut out, name);
        out.extend_from_slice(&v.to_le_bytes());
        out
    }
    fn t_long(name: &str, v: i64) -> Vec<u8> {
        let mut out = vec![4];
        nbt_name(&mut out, name);
        out.extend_from_slice(&v.to_le_bytes());
        out
    }
    fn t_string(name: &str, v: &str) -> Vec<u8> {
        let mut out = vec![8];
        nbt_name(&mut out, name);
        nbt_name(&mut out, v);
        out
    }
    fn t_compound(name: &str, children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![10];
        nbt_name(&mut out, name);
        for child in children {
            out.extend_from_slice(child);
        }
        out.push(0);
        out
    }
    fn t_list_double(name: &str, values: &[f64]) -> Vec<u8> {
        let mut out = vec![9];
        nbt_name(&mut out, name);
        out.push(6);
        out.extend_from_slice(&(values.len() as i32).to_le_bytes());
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
    fn t_list_float(name: &str, values: &[f32]) -> Vec<u8> {
        let mut out = vec![9];
        nbt_name(&mut out, name);
        out.push(5);
        out.extend_from_slice(&(values.len() as i32).to_le_bytes());
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
    fn t_list_compound(name: &str, items: &[Vec<u8>]) -> Vec<u8> {
        // items are compound bodies (children + End byte)
        let mut out = vec![9];
        nbt_name(&mut out, name);
        out.push(10);
        out.extend_from_slice(&(items.len() as i32).to_le_bytes());
        for item in items {
            out.extend_from_slice(item);
        }
        out
    }
    fn compound_body(children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for child in children {
            out.extend_from_slice(child);
        }
        out.push(0);
        out
    }
    fn nbt_root(children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![10, 0, 0];
        out.extend_from_slice(&compound_body(children));
        out
    }

    fn palette_entry(name: &str, states: &[Vec<u8>]) -> Vec<u8> {
        nbt_root(&[
            t_string("name", name),
            t_compound("states", states),
            t_int("version", 18168865),
        ])
    }

    // -- storage / subchunk writers -----------------------------------
    fn storage(indices: &[u16; 4096], palette: &[Vec<u8>]) -> Vec<u8> {
        let bits = match palette.len() {
            1 => 0,
            2 => 1,
            3..=4 => 2,
            5..=8 => 3,
            9..=16 => 4,
            _ => 8,
        };
        let mut out = vec![(bits << 1) as u8];
        if bits > 0 {
            let per_word = 32 / bits;
            for word_index in 0..4096usize.div_ceil(per_word) {
                let mut word: u32 = 0;
                for slot in 0..per_word {
                    let index = word_index * per_word + slot;
                    if index < 4096 {
                        word |= (indices[index] as u32) << (slot * bits);
                    }
                }
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        out.extend_from_slice(&(palette.len() as i32).to_le_bytes());
        for entry in palette {
            out.extend_from_slice(entry);
        }
        out
    }

    fn filled_storage(palette_index: u16, palette: &[Vec<u8>]) -> Vec<u8> {
        storage(&[palette_index; 4096], palette)
    }

    fn subchunk_v9(y_index: i8, layers: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![9, layers.len() as u8, y_index as u8];
        for layer in layers {
            out.extend_from_slice(layer);
        }
        out
    }
    fn subchunk_v8(layers: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![8, layers.len() as u8];
        for layer in layers {
            out.extend_from_slice(layer);
        }
        out
    }
    fn subchunk_v1(layer: &[u8]) -> Vec<u8> {
        let mut out = vec![1];
        out.extend_from_slice(layer);
        out
    }

    fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        (lx << 8) | (lz << 4) | ly
    }

    // -- LevelDB writer ------------------------------------------------
    fn internal_key(user: &[u8], seq: u64, kind: u8) -> Vec<u8> {
        let mut key = user.to_vec();
        key.extend_from_slice(&((seq << 8) | kind as u64).to_le_bytes());
        key
    }
    fn chunk_key(dim: i32, cx: i32, cz: i32, tag: u8, sub: Option<i8>) -> Vec<u8> {
        let mut key = Vec::new();
        key.extend_from_slice(&cx.to_le_bytes());
        key.extend_from_slice(&cz.to_le_bytes());
        if dim != 0 {
            key.extend_from_slice(&dim.to_le_bytes());
        }
        key.push(tag);
        if let Some(sub) = sub {
            key.push(sub as u8);
        }
        key
    }
    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            if v < 0x80 {
                out.push(v as u8);
                return out;
            }
            out.push((v as u8 & 0x7f) | 0x80);
            v >>= 7;
        }
    }
    fn leveldb_block(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut restarts = vec![0u32];
        let mut last_key: &[u8] = &[];
        for (i, (key, value)) in entries.iter().enumerate() {
            let shared = if i % 16 == 0 {
                if i > 0 {
                    restarts.push(out.len() as u32);
                }
                0
            } else {
                last_key
                    .iter()
                    .zip(key.iter())
                    .take_while(|(a, b)| a == b)
                    .count()
            };
            out.extend_from_slice(&varint(shared as u64));
            out.extend_from_slice(&varint((key.len() - shared) as u64));
            out.extend_from_slice(&varint(value.len() as u64));
            out.extend_from_slice(&key[shared..]);
            out.extend_from_slice(value);
            last_key = key;
        }
        for restart in &restarts {
            out.extend_from_slice(&restart.to_le_bytes());
        }
        out.extend_from_slice(&(restarts.len() as u32).to_le_bytes());
        out
    }
    fn snappy_literal(data: &[u8]) -> Vec<u8> {
        let mut out = varint(data.len() as u64);
        let mut pos = 0;
        while pos < data.len() {
            let chunk = (data.len() - pos).min(60);
            out.push(((chunk - 1) as u8) << 2);
            out.extend_from_slice(&data[pos..pos + chunk]);
            pos += chunk;
        }
        if data.is_empty() {
            out.push(0);
        }
        out
    }
    /// One data block (optionally snappy) + index block + footer.
    fn leveldb_table(entries: &[(Vec<u8>, Vec<u8>)], snappy: bool) -> Vec<u8> {
        let mut sorted = entries.to_vec();
        sorted.sort();
        let block = leveldb_block(&sorted);
        let mut out = Vec::new();
        let (payload, compression) = if snappy {
            (snappy_literal(&block), 1u8)
        } else {
            (block, 0u8)
        };
        let block_len = payload.len() as u64;
        out.extend_from_slice(&payload);
        out.push(compression);
        out.extend_from_slice(&[0; 4]);
        // Index block: separator = last key, value = block handle.
        let index_offset = out.len() as u64;
        let mut handle = varint(0);
        handle.extend_from_slice(&varint(block_len));
        let separator = sorted.last().map(|(k, _)| k.clone()).unwrap_or_default();
        let index_block = leveldb_block(&[(separator, handle)]);
        let index_len = index_block.len() as u64;
        out.extend_from_slice(&index_block);
        out.push(0);
        out.extend_from_slice(&[0; 4]);
        // Footer: metaindex handle (0,0), index handle, pad, magic.
        let mut footer = varint(0);
        footer.extend_from_slice(&varint(0));
        footer.extend_from_slice(&varint(index_offset));
        footer.extend_from_slice(&varint(index_len));
        footer.resize(40, 0);
        footer.extend_from_slice(&LEVELDB_MAGIC.to_le_bytes());
        out.extend_from_slice(&footer);
        out
    }
    fn leveldb_log(batches: &[(u64, Vec<(u8, Vec<u8>, Option<Vec<u8>>)>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (seq, ops) in batches {
            let mut batch = Vec::new();
            batch.extend_from_slice(&seq.to_le_bytes());
            batch.extend_from_slice(&(ops.len() as u32).to_le_bytes());
            for (kind, key, value) in ops {
                batch.push(*kind);
                batch.extend_from_slice(&varint(key.len() as u64));
                batch.extend_from_slice(key);
                if let Some(value) = value {
                    batch.extend_from_slice(&varint(value.len() as u64));
                    batch.extend_from_slice(value);
                }
            }
            // Single full record (fixtures stay under 32 KiB).
            assert!(batch.len() < 32 * 1024 - 7);
            out.extend_from_slice(&[0; 4]); // crc ignored
            out.extend_from_slice(&(batch.len() as u16).to_le_bytes());
            out.push(1);
            out.extend_from_slice(&batch);
        }
        out
    }

    // -- world fixture --------------------------------------------------
    fn level_dat() -> Vec<u8> {
        let nbt = nbt_root(&[
            t_string("LevelName", "Test Map"),
            t_long("RandomSeed", 424242),
            t_int("SpawnX", 8),
            t_int("SpawnY", 70),
            t_int("SpawnZ", -3),
            t_int("GameType", 1),
            t_int("Difficulty", 2),
            t_int("Generator", 1),
            t_long("Time", 6000),
        ]);
        let mut out = Vec::new();
        out.extend_from_slice(&10u32.to_le_bytes());
        out.extend_from_slice(&(nbt.len() as u32).to_le_bytes());
        out.extend_from_slice(&nbt);
        out
    }

    /// Entries for the shared fixture world. `seq` base for the table.
    fn world_entries() -> Vec<(Vec<u8>, Vec<u8>)> {
        let air = palette_entry("minecraft:air", &[]);
        let stone = palette_entry("minecraft:stone", &[]);
        let grass = palette_entry("minecraft:grass_block", &[]);
        let water = palette_entry("minecraft:water", &[]);
        let unknown = palette_entry("minecraft:totally_new_block_xyz", &[]);
        // Newer acacia_door states (cardinal_direction): only the
        // downgrade substitute table knows this exact state.
        let door = palette_entry(
            "minecraft:acacia_door",
            &[
                t_string("minecraft:cardinal_direction", "north"),
                t_byte("door_hinge_bit", 1),
                t_byte("open_bit", 0),
                t_byte("upper_block_bit", 1),
            ],
        );
        let bedrock = palette_entry("minecraft:bedrock", &[]);

        let mut entries: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut push = |key: Vec<u8>, value: Vec<u8>| entries.push((key, value));

        // Overworld chunk (0,0): v9 bedrock floor at y=-64.
        push(
            chunk_key(0, 0, 0, TAG_SUBCHUNK, Some(-4)),
            subchunk_v9(-4, &[filled_storage(0, &[bedrock.clone()])]),
        );
        // v8 at y=0: stone/grass/unknown/door + water layer.
        let mut indices = [0u16; 4096];
        for lx in 0..16 {
            for lz in 0..16 {
                indices[idx(lx, 0, lz)] = 2; // grass_block floor
            }
        }
        indices[idx(1, 1, 1)] = 1; // stone (waterlogged below)
        indices[idx(2, 1, 2)] = 3; // unknown x3
        indices[idx(3, 1, 3)] = 3;
        indices[idx(4, 1, 4)] = 3;
        indices[idx(5, 1, 5)] = 4; // newer door
        let mut water_indices = [0u16; 4096];
        water_indices[idx(1, 1, 1)] = 1; // water over stone
        water_indices[idx(6, 1, 6)] = 1; // water over air -> water block
        push(
            chunk_key(0, 0, 0, TAG_SUBCHUNK, Some(0)),
            subchunk_v8(&[
                storage(&indices, &[air.clone(), stone.clone(), grass, unknown, door]),
                storage(&water_indices, &[air.clone(), water.clone()]),
            ]),
        );
        // Data3D: 24 biome storages, desert(2) surface, taiga(5) deep.
        let mut data3d = vec![0u8; 512];
        for sub in 0..24 {
            let biome: i32 = if sub == 0 { 5 } else { 2 };
            data3d.push(0); // bits=0
            data3d.extend_from_slice(&1i32.to_le_bytes());
            data3d.extend_from_slice(&biome.to_le_bytes());
        }
        push(chunk_key(0, 0, 0, TAG_DATA3D, None), data3d);
        // Block entity: chest with loot table.
        push(
            chunk_key(0, 0, 0, TAG_BLOCK_ENTITY, None),
            nbt_root(&[
                t_string("id", "Chest"),
                t_int("x", 1),
                t_int("y", 2),
                t_int("z", 3),
                t_string("LootTable", "loot_tables/chests/simple_dungeon"),
                t_long("LootTableSeed", 99),
            ]),
        );
        // Entity (legacy tag): zombie.
        push(
            chunk_key(0, 0, 0, TAG_ENTITY, None),
            nbt_root(&[
                t_string("identifier", "minecraft:zombie"),
                t_list_double("Pos", &[1.5, 65.0, 2.5]),
                t_list_float("Rotation", &[90.0, 10.0]),
                t_byte("Persistent", 1),
            ]),
        );
        // Modern actor storage: pig via digp + actorprefix.
        let mut digp_key = b"digp".to_vec();
        digp_key.extend_from_slice(&0i32.to_le_bytes());
        digp_key.extend_from_slice(&0i32.to_le_bytes());
        push(digp_key, 777i64.to_le_bytes().to_vec());
        let mut actor_key = b"actorprefix".to_vec();
        actor_key.extend_from_slice(&777i64.to_le_bytes());
        push(
            actor_key,
            nbt_root(&[
                t_string("identifier", "minecraft:pig"),
                t_list_double("Pos", &[3.5, 65.0, 3.5]),
                t_list_float("Rotation", &[0.0, 0.0]),
            ]),
        );
        // Pending tick on stone.
        push(
            chunk_key(0, 0, 0, TAG_PENDING_TICKS, None),
            nbt_root(&[
                t_long("currentTick", 100),
                t_list_compound(
                    "tickList",
                    &[compound_body(&[
                        t_int("x", 1),
                        t_int("y", 1),
                        t_int("z", 1),
                        t_long("time", 140),
                        t_compound(
                            "blockState",
                            &[
                                t_string("name", "minecraft:stone"),
                                t_compound("states", &[]),
                            ],
                        ),
                    ])],
                ),
            ]),
        );
        // Overworld chunk (1,0): Data2D biomes only + v1 subchunk.
        let mut data2d = vec![0u8; 512];
        let mut biome_bytes = [1u8; 256];
        biome_bytes[3 * 16 + 5] = 7; // z=3,x=5 -> river
        data2d.extend_from_slice(&biome_bytes);
        push(chunk_key(0, 1, 0, TAG_DATA2D, None), data2d);
        push(
            chunk_key(0, 1, 0, TAG_SUBCHUNK, Some(4)),
            subchunk_v1(&filled_storage(0, &[stone.clone()])),
        );
        // Nether chunk (0,0) dim 1: v1 netherrack.
        let netherrack = palette_entry("minecraft:netherrack", &[]);
        push(
            chunk_key(1, 0, 0, TAG_SUBCHUNK, Some(0)),
            subchunk_v1(&filled_storage(0, &[netherrack])),
        );
        entries
    }

    pub(crate) fn write_world(dir: &Path, snappy: bool) {
        std::fs::create_dir_all(dir.join("db")).unwrap();
        std::fs::write(dir.join("level.dat"), level_dat()).unwrap();
        let entries: Vec<(Vec<u8>, Vec<u8>)> = world_entries()
            .into_iter()
            .enumerate()
            .map(|(i, (key, value))| (internal_key(&key, 10 + i as u64, 1), value))
            .collect();
        std::fs::write(dir.join("db/000001.ldb"), leveldb_table(&entries, snappy)).unwrap();
    }

    fn runtime(name: &str) -> i32 {
        crate::registry::registry().runtime_id_strict(name, &[]).unwrap()
    }

    #[test]
    fn folder_import_full() {
        let root = temp_dir("folder");
        let world = root.join("world");
        write_world(&world, false);
        assert!(is_bedrock_world_dir(&world));
        let target = root.join("target");
        let metadata = import_source(&world, &target).unwrap();
        assert_eq!(metadata.level_name, "Test Map");
        assert_eq!(metadata.seed, 424242);
        assert_eq!(metadata.spawn, [8.5, 70.0, -2.5]);
        assert_eq!(metadata.gamemode, Some(1));
        assert_eq!(metadata.difficulty, Some(2));
        assert_eq!(metadata.generator, "normal");
        assert_eq!(metadata.time, Some(6000));
        assert_eq!(metadata.chunk_count, 3);
        assert_eq!(metadata.dimension_chunk_counts, [2, 1, 0]);
        assert_eq!(metadata.unknown_blocks, 3);
        assert_eq!(metadata.substituted_blocks, 1);

        let store = ImportedWorldStore::open_native(&target).unwrap().unwrap();
        assert_eq!(store.metadata(), &metadata);
        assert!(store.contains(0, 0, 0));
        assert!(store.contains(1, 0, 0));
        assert!(!store.contains(0, 9, 9));
        assert!(store.chunk(0, 9, 9).is_none());

        let imported = store.chunk(0, 0, 0).unwrap().unwrap();
        let chunk = &imported.chunk;
        // v9 negative-y bedrock floor.
        assert_eq!(chunk.block_at(0, -64, 0), runtime("minecraft:bedrock"));
        assert_eq!(chunk.block_at(15, -49, 15), runtime("minecraft:bedrock"));
        // v8 layer.
        assert_eq!(chunk.block_at(0, 0, 0), runtime("minecraft:grass_block"));
        assert_eq!(chunk.block_at(1, 1, 1), runtime("minecraft:stone"));
        // Unknown became air; newer door via substitute table.
        assert_eq!(chunk.block_at(2, 1, 2), crate::registry::air_hash());
        assert_eq!(chunk.block_at(5, 1, 5), -1284053080);
        // Water over air became a water block.
        assert_eq!(chunk.block_at(6, 1, 6), runtime("minecraft:water"));
        // Waterlogged bitmap: stone cell set, water cell not.
        let bit = |lx: usize, y: i32, lz: usize| {
            let sub = ((y + 64) / 16) as usize;
            let ly = ((y + 64) % 16) as usize;
            let index = sub * 4096 + idx(lx, ly, lz);
            imported.water.get(index / 8).map_or(0, |b| b >> (index % 8) & 1)
        };
        assert_eq!(bit(1, 1, 1), 1);
        assert_eq!(bit(6, 1, 6), 0);
        // Biomes: desert surface, taiga cave quart at the bottom.
        assert_eq!(chunk.biomes[0], 2);
        assert_eq!(chunk.cave_quarts[0], Some(5));
        assert_eq!(chunk.heights[0], 0);
        // Block entity / entities / ticks preserved.
        assert_eq!(imported.block_entities.len(), 1);
        let be = &imported.block_entities[0];
        assert_eq!((be.x, be.y, be.z), (1, 2, 3));
        assert_eq!(be.loot_table, "loot_tables/chests/simple_dungeon");
        assert_eq!(be.loot_seed, Some(99));
        assert!(be.data_json.contains("\"Chest\""));
        assert_eq!(imported.entities.len(), 2);
        assert_eq!(imported.entities[0].identifier, "minecraft:zombie");
        assert!(imported.entities[0].persistent);
        assert_eq!(imported.entities[1].identifier, "minecraft:pig");
        assert_eq!(imported.ticks.len(), 1);
        assert_eq!(imported.ticks[0].delay, 40);
        assert_eq!(imported.ticks[0].block_hash, runtime("minecraft:stone"));

        // Data2D chunk: biome transpose z*16+x -> lx*16+lz, v1 stone.
        let other = store.chunk(0, 1, 0).unwrap().unwrap();
        assert_eq!(other.chunk.biomes[5 * 16 + 3], 7);
        assert_eq!(other.chunk.block_at(0, 64, 0), runtime("minecraft:stone"));

        // Nether chunk.
        let nether = store.chunk(1, 0, 0).unwrap().unwrap();
        assert_eq!(nether.chunk.block_at(0, 0, 0), runtime("minecraft:netherrack"));

        // Metadata file round-trip.
        assert_eq!(read_metadata_file(&target).unwrap(), Some(metadata));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn snappy_table_and_log_override_and_deletion() {
        let root = temp_dir("log");
        let world = root.join("world");
        write_world(&world, true); // snappy-compressed table block
        // Log: newer seq replaces overworld (0,0) y=0 subchunk with
        // dirt; deletion removes nether chunk's only subchunk.
        let dirt = palette_entry("minecraft:dirt", &[]);
        let replacement = subchunk_v8(&[filled_storage(0, &[dirt])]);
        let log = leveldb_log(&[(
            1000,
            vec![
                (1, chunk_key(0, 0, 0, TAG_SUBCHUNK, Some(0)), Some(replacement)),
                (0, chunk_key(1, 0, 0, TAG_SUBCHUNK, Some(0)), None),
            ],
        )]);
        std::fs::write(world.join("db/000002.log"), log).unwrap();
        let target = root.join("target");
        let metadata = import_source(&world, &target).unwrap();
        assert_eq!(metadata.dimension_chunk_counts, [2, 0, 0]);
        let store = ImportedWorldStore::open_native(&target).unwrap().unwrap();
        let imported = store.chunk(0, 0, 0).unwrap().unwrap();
        assert_eq!(imported.chunk.block_at(0, 0, 0), runtime("minecraft:dirt"));
        assert!(!store.contains(1, 0, 0));
        std::fs::remove_dir_all(&root).ok();
    }

    pub(crate) fn zip_world(path: &Path, prefix: &str) {
        let root = temp_dir("zip-src");
        let world = root.join("world");
        write_world(&world, false);
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, disk) in [
            ("level.dat", world.join("level.dat")),
            ("db/000001.ldb", world.join("db/000001.ldb")),
        ] {
            zip.start_file(format!("{prefix}{name}"), options).unwrap();
            zip.write_all(&std::fs::read(&disk).unwrap()).unwrap();
        }
        zip.finish().unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn zip_mcworld_nested_equivalence() {
        let root = temp_dir("archives");
        let mut metadatas = Vec::new();
        let mut first_blocks = Vec::new();
        for (label, file_name, prefix) in [
            ("zip", "map.zip", ""),
            ("mcworld", "map.mcworld", ""),
            ("nested", "nested.zip", "My Map/"),
            ("template", "map.mctemplate", "tpl/"),
        ] {
            let archive = root.join(file_name);
            zip_world(&archive, prefix);
            let target = root.join(label);
            let metadata = import_source(&archive, &target).unwrap();
            let store = ImportedWorldStore::open_native(&target).unwrap().unwrap();
            let imported = store.chunk(0, 0, 0).unwrap().unwrap();
            first_blocks.push(imported.chunk.blocks.clone());
            metadatas.push(metadata);
            // Source archive untouched.
            assert!(archive.is_file());
        }
        for metadata in &metadatas[1..] {
            assert_eq!(metadata, &metadatas[0]);
        }
        for blocks in &first_blocks[1..] {
            assert_eq!(blocks, &first_blocks[0]);
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn zip_slip_and_symlink_rejected() {
        let root = temp_dir("slip");
        for (label, evil_name, symlink) in [
            ("slip", "../evil.txt", false),
            ("abs", "/evil.txt", false),
            ("link", "db/link.ldb", true),
        ] {
            let archive = root.join(format!("{label}.zip"));
            let file = File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("level.dat", options).unwrap();
            zip.write_all(&level_dat()).unwrap();
            if symlink {
                let link_options =
                    zip::write::SimpleFileOptions::default().unix_permissions(0o120777);
                zip.start_file(evil_name, link_options).unwrap();
                zip.write_all(b"/etc/passwd").unwrap();
            } else {
                zip.start_file(evil_name, options).unwrap();
                zip.write_all(b"evil").unwrap();
            }
            zip.finish().unwrap();
            let target = root.join(label);
            let result = import_source(&archive, &target);
            assert!(result.is_err(), "{label} must be rejected: {result:?}");
            // No partial store left behind.
            assert!(!target.join(STORE_DAT).exists());
            assert!(!target.join(STORE_JSON).exists());
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn in_place_import_and_open_native_none() {
        let root = temp_dir("inplace");
        assert_eq!(ImportedWorldStore::open_native(&root).unwrap().map(|_| ()), None);
        assert_eq!(read_metadata_file(&root).unwrap(), None);
        let world = root.join("world");
        write_world(&world, false);
        let metadata = import_source(&world, &world).unwrap();
        assert_eq!(metadata.chunk_count, 3);
        // Original world files still there, store alongside.
        assert!(is_bedrock_world_dir(&world));
        let store = ImportedWorldStore::open_native(&world).unwrap().unwrap();
        assert!(store.contains(0, 0, 0));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn snappy_copy_decode() {
        // "abc" literal + copy offset 3 len 6 => "abcabcabc".
        let data = [9u8, (2 << 2), b'a', b'b', b'c', (5 << 2) | 2, 3, 0];
        assert_eq!(snappy_decompress(&data, 1024).unwrap(), b"abcabcabc");
    }
}
