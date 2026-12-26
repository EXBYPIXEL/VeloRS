//! Optional, static texture pack for native (766) sessions.
//! Read once, never extract, never turn a client id into a file path.
use crate::codec::{Reader, Writer};
use crate::packets::*;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};
use std::path::Path;

const MAX_SIZE: usize = 16 * 1024 * 1024;
const CHUNK: usize = 32 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;

pub(crate) struct ResourcePack {
    pub id: String,
    uuid: [u8; 16],
    version: String,
    bytes: Vec<u8>,
    hash: [u8; 32],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transfer {
    Offered,
    Downloading(u32),
    Stacked,
}

impl ResourcePack {
    pub fn load(root: &Path) -> Result<Option<Self>, String> {
        let dir = root.join("resource_packs/served");
        let path = dir.join("server.mcpack");
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        if path.is_symlink() || dir.is_symlink()
            || root.join("resource_packs").is_symlink() || !path.is_file()
        {
            return Err("expected a regular file without symlinks".into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MAX_SIZE as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() > MAX_SIZE {
            return Err("pack exceeds 16 MiB".into());
        }
        Self::parse(bytes).map(Some)
    }

    fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))
            .map_err(|e| e.to_string())?;
        let mut total = 0u64;
        for i in 0..archive.len() {
            let file = archive.by_index(i).map_err(|e| e.to_string())?;
            total = total.saturating_add(file.size());
            if file.enclosed_name().is_none() || file.is_symlink()
                || file.name().contains('\\') || file.name().split('/').any(|p| p == "..")
                || total > 128 * 1024 * 1024
            {
                return Err("invalid archive path or expanded size".into());
            }
        }
        let mut json = Vec::new();
        archive.by_name("manifest.json").map_err(|e| e.to_string())?
            .take(MAX_MANIFEST + 1).read_to_end(&mut json)
            .map_err(|e| e.to_string())?;
        if json.len() as u64 > MAX_MANIFEST {
            return Err("manifest exceeds 64 KiB".into());
        }
        drop(archive);
        let manifest: serde_json::Value = serde_json::from_slice(&json)
            .map_err(|e| e.to_string())?;
        let header = &manifest["header"];
        let raw_id = header["uuid"].as_str().ok_or("missing header UUID")?;
        let uuid = parse_uuid_str(raw_id).ok_or("invalid header UUID")?;
        let id = uuid_to_string(&uuid);
        if uuid == [0; 16] || !raw_id.eq_ignore_ascii_case(&id) {
            return Err("invalid header UUID".into());
        }
        let [a, b, c]: [u32; 3] = serde_json::from_value(header["version"].clone())
            .map_err(|_| "expected header.version [major, minor, patch]")?;
        let modules = manifest["modules"].as_array().ok_or("missing modules")?;
        if modules.is_empty() || modules.iter().any(|m| m["type"] != "resources") {
            return Err("only resource modules can be served".into());
        }
        Ok(Self {
            id, uuid, version: format!("{a}.{b}.{c}"),
            hash: Sha256::digest(&bytes).into(), bytes,
        })
    }

    pub fn info(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.packet(PK_RESOURCE_PACKS_INFO);
        w.bool(false).bool(false).bool(false);
        w.bytes(&[0; 16]).string("").le16(1);
        w.uuid(&self.uuid).string(&self.version).le64(self.bytes.len() as u64);
        w.string("").string("").string("");
        w.bool(false).bool(false).bool(false).string("");
        w.finish()
    }

    fn matches(&self, name: &str) -> bool {
        let id = match name.split_once('_') {
            Some((id, version)) if version == self.version => id,
            Some(_) => return false,
            None => name,
        };
        id.eq_ignore_ascii_case(&self.id)
    }

    pub fn response(&self, state: &mut Transfer, payload: &[u8]) -> Option<Vec<u8>> {
        let mut r = Reader::new(payload);
        let status = r.u8()?;
        let count = r.le16()?;
        let mut w = Writer::new();
        match status {
            2 if *state == Transfer::Offered && count == 1 => {
                if !self.matches(&r.string_bounded(96)?) || r.remaining() != 0 {
                    return None;
                }
                w.packet(PK_RESOURCE_PACK_DATA_INFO);
                w.string(&self.id).le32(CHUNK as u32);
                w.le32(self.bytes.len().div_ceil(CHUNK) as u32);
                w.le64(self.bytes.len() as u64).bytes32(&self.hash);
                w.bool(false).u8(6); // non-premium texture pack
                *state = Transfer::Downloading(0);
            }
            1 | 3 if count == 0 && r.remaining() == 0 && *state != Transfer::Stacked => {
                *state = Transfer::Stacked;
                if status == 1 {
                    return Some(resource_pack_stack_packet()); // optional, declined
                }
                // A cached client may go straight from Offered to HAVE_ALL.
                w.packet(PK_RESOURCE_PACK_STACK);
                w.bool(false).varuint(0).varuint(1);
                w.string(&self.id).string(&self.version).string("");
                w.string(crate::config::MINECRAFT_VERSION);
                w.bytes(&experiments_bytes()).bool(false);
            }
            _ => return None,
        }
        Some(w.finish())
    }

    pub fn chunk(&self, state: &mut Transfer, payload: &[u8]) -> Option<Vec<u8>> {
        let Transfer::Downloading(next) = state else { return None };
        let mut r = Reader::new(payload);
        if !self.matches(&r.string_bounded(96)?) || r.le32()? != *next
            || r.remaining() != 0
        {
            return None;
        }
        let start = (*next as usize).checked_mul(CHUNK)?;
        if start >= self.bytes.len() {
            return None;
        }
        let end = (start + CHUNK).min(self.bytes.len());
        let mut w = Writer::with_capacity(end - start + 64);
        w.packet(PK_RESOURCE_PACK_CHUNK_DATA);
        w.string(&self.id).le32(*next).le64(start as u64);
        w.bytes32(&self.bytes[start..end]);
        *next += 1;
        Some(w.finish())
    }
}
