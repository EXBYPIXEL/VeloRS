//! The Bedrock-flavored LevelDB behind world storage.
//!
//! Mojang's leveldb fork registers zlib compressors in the block trailer's
//! compressor-id byte: 2 = zlib with header, 4 = raw deflate (`SERIALIZE_ID`
//! constants in leveldb-mcpe `zlib_compressor.h`; modern saves write 4, pmmp
//! opens with `LEVELDB_ZLIB_RAW_COMPRESSION`). rusty-leveldb dispatches reads
//! through the same per-block id, so registering ids 0/1/2/4 makes vanilla
//! world databases readable and our writes vanilla-compatible.
//!
//! `rusty_leveldb::DB` is single-threaded (`Rc` internals), so the database
//! runs on a dedicated thread behind a command channel; [`Db`] is a cheap
//! `Send + Clone` handle.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;

use rusty_leveldb::compressor::{NoneCompressor, SnappyCompressor};
use rusty_leveldb::{Compressor, CompressorList, Options, WriteBatch};

use crate::error::WorldError;

/// Compressor id for zlib with header (legacy Bedrock saves).
const COMPRESSOR_ZLIB: u8 = 2;
/// Compressor id for raw deflate (modern Bedrock saves; what we write).
const COMPRESSOR_ZLIB_RAW: u8 = 4;

struct ZlibCompressor;

impl Compressor for ZlibCompressor {
    fn encode(&self, block: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&block).map_err(|e| db_status(&e))?;
        enc.finish().map_err(|e| db_status(&e))
    }

    fn decode(&self, block: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(block.len() * 3);
        flate2::read::ZlibDecoder::new(block.as_slice())
            .read_to_end(&mut out)
            .map_err(|e| db_status(&e))?;
        Ok(out)
    }
}

struct ZlibRawCompressor;

impl Compressor for ZlibRawCompressor {
    fn encode(&self, block: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut enc =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&block).map_err(|e| db_status(&e))?;
        enc.finish().map_err(|e| db_status(&e))
    }

    fn decode(&self, block: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(block.len() * 3);
        flate2::read::DeflateDecoder::new(block.as_slice())
            .read_to_end(&mut out)
            .map_err(|e| db_status(&e))?;
        Ok(out)
    }
}

fn db_status(e: &std::io::Error) -> rusty_leveldb::Status {
    rusty_leveldb::Status::new(rusty_leveldb::StatusCode::CompressionError, &e.to_string())
}

fn bedrock_options() -> Options {
    let mut list = CompressorList::new();
    list.set(NoneCompressor);
    list.set(SnappyCompressor);
    list.set_with_id(COMPRESSOR_ZLIB, ZlibCompressor);
    list.set_with_id(COMPRESSOR_ZLIB_RAW, ZlibRawCompressor);

    Options {
        compressor: COMPRESSOR_ZLIB_RAW,
        compressor_list: Rc::new(list),
        create_if_missing: true,
        ..Options::default()
    }
}

enum Command {
    Get(Vec<u8>, mpsc::Sender<Option<Vec<u8>>>),
    Write(
        Vec<(Vec<u8>, Option<Vec<u8>>)>,
        mpsc::Sender<Result<(), String>>,
    ),
    Flush(mpsc::Sender<Result<(), String>>),
}

/// A `Send + Clone` handle to the database thread.
///
/// Field order matters: `tx` drops before `joiner`, so when the last clone
/// drops, the command channel closes, the thread finishes `DB::close`, and
/// [`ThreadJoiner`] blocks until the file lock is actually released — an
/// immediate reopen of the same directory must never race the close.
#[derive(Clone)]
pub struct Db {
    tx: mpsc::Sender<Command>,
    // Held only for its `Drop`: the last clone joins the database thread.
    #[allow(dead_code)]
    joiner: std::sync::Arc<ThreadJoiner>,
}

struct ThreadJoiner(std::sync::Mutex<Option<std::thread::JoinHandle<()>>>);

impl Drop for ThreadJoiner {
    fn drop(&mut self) {
        if let Ok(mut handle) = self.0.lock()
            && let Some(handle) = handle.take()
        {
            let _ = handle.join();
        }
    }
}

impl Db {
    /// Opens (creating if missing) the LevelDB at `path` on its own thread.
    pub fn open(path: &Path) -> Result<Self, WorldError> {
        let (tx, rx) = mpsc::channel::<Command>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let path = path.to_path_buf();

        let handle = std::thread::Builder::new()
            .name("velors-leveldb".into())
            .spawn(move || {
                let mut db = match rusty_leveldb::DB::open(&path, bedrock_options()) {
                    Ok(db) => {
                        let _ = ready_tx.send(Ok(()));
                        db
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                // Runs until every handle is dropped, then closes cleanly.
                while let Ok(command) = rx.recv() {
                    match command {
                        Command::Get(key, reply) => {
                            let _ = reply.send(db.get(&key).map(|b| b.to_vec()));
                        }
                        Command::Write(entries, reply) => {
                            let mut batch = WriteBatch::default();
                            for (key, value) in &entries {
                                match value {
                                    Some(value) => batch.put(key, value),
                                    None => batch.delete(key),
                                }
                            }
                            let _ = reply.send(db.write(batch, false).map_err(|e| e.to_string()));
                        }
                        Command::Flush(reply) => {
                            let _ = reply.send(db.flush().map_err(|e| e.to_string()));
                        }
                    }
                }
                let _ = db.close();
            })?;

        ready_rx
            .recv()
            .map_err(|_| WorldError::Db("database thread died during open".into()))?
            .map_err(WorldError::Db)?;
        Ok(Self {
            tx,
            joiner: std::sync::Arc::new(ThreadJoiner(std::sync::Mutex::new(Some(handle)))),
        })
    }

    fn round_trip<T>(
        &self,
        make: impl FnOnce(mpsc::Sender<T>) -> Command,
    ) -> Result<T, WorldError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(make(reply_tx))
            .map_err(|_| WorldError::Db("database thread is gone".into()))?;
        reply_rx
            .recv()
            .map_err(|_| WorldError::Db("database thread dropped the reply".into()))
    }

    /// Reads a record.
    pub fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, WorldError> {
        self.round_trip(|reply| Command::Get(key.to_vec(), reply))
    }

    /// Applies puts (`Some`) and deletes (`None`) atomically.
    pub fn write_batch(&self, entries: Vec<(Vec<u8>, Option<Vec<u8>>)>) -> Result<(), WorldError> {
        self.round_trip(|reply| Command::Write(entries, reply))?
            .map_err(WorldError::Db)
    }

    /// Persists a single record.
    pub fn put(&self, key: &[u8], value: &[u8]) -> Result<(), WorldError> {
        self.write_batch(vec![(key.to_vec(), Some(value.to_vec()))])
    }

    /// Forces memtable contents to disk.
    pub fn flush(&self) -> Result<(), WorldError> {
        self.round_trip(Command::Flush)?.map_err(WorldError::Db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_survives_reopen_with_zlib_raw() {
        let dir = tempfile::tempdir().unwrap();
        let payload = vec![7u8; 32 * 1024]; // compressible, spans blocks

        {
            let db = Db::open(dir.path()).unwrap();
            db.put(b"chunk", &payload).unwrap();
            db.put(b"tiny", b"x").unwrap();
            db.flush().unwrap();
        }

        let db = Db::open(dir.path()).unwrap();
        assert_eq!(
            db.get(b"chunk").unwrap().as_deref(),
            Some(payload.as_slice())
        );
        assert_eq!(db.get(b"tiny").unwrap().as_deref(), Some(&b"x"[..]));
        assert_eq!(db.get(b"missing").unwrap(), None);
    }

    #[test]
    fn batch_applies_puts_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        db.put(b"a", b"1").unwrap();
        db.write_batch(vec![
            (b"a".to_vec(), None),
            (b"b".to_vec(), Some(b"2".to_vec())),
        ])
        .unwrap();
        assert_eq!(db.get(b"a").unwrap(), None);
        assert_eq!(db.get(b"b").unwrap().as_deref(), Some(&b"2"[..]));
    }

    #[test]
    fn zlib_compressors_roundtrip() {
        for compressor in [&ZlibCompressor as &dyn Compressor, &ZlibRawCompressor] {
            let data = b"the same bytes the same bytes the same bytes".to_vec();
            let packed = compressor.encode(data.clone()).unwrap();
            assert_ne!(packed, data);
            assert_eq!(compressor.decode(packed).unwrap(), data);
        }
    }
}
