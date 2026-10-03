//! Size-based rotating file writer.
//!
//! `tracing-appender` only rotates by time; server operators think in file
//! sizes (`rotate-max-size-mb`), so this writer rotates when the active file
//! exceeds a byte budget, keeping `velors.log.1` (newest) through
//! `velors.log.N` (oldest) like logrotate.
//!
//! Thread safety: the writer is wrapped in a `parking_lot::Mutex` by
//! [`crate::init`] and further decoupled from the tick loop via
//! `tracing-appender`'s non-blocking channel, so log I/O never stalls a tick.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

/// A `Write` implementation that rotates the underlying file by size.
#[derive(Debug)]
pub struct SizeRotatingWriter {
    path: PathBuf,
    max_bytes: u64,
    keep: u32,
    file: File,
    written: u64,
}

impl SizeRotatingWriter {
    /// Opens (appending) or creates the log file, creating parent directories.
    pub fn open(path: PathBuf, max_bytes: u64, keep: u32) -> io::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            path,
            max_bytes,
            keep,
            file,
            written,
        })
    }

    /// Renames `log.N-1` → `log.N` … `log` → `log.1`, dropping the oldest.
    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        for index in (1..self.keep).rev() {
            let from = self.numbered(index);
            if from.exists() {
                std::fs::rename(&from, self.numbered(index + 1))?;
            }
        }
        if self.keep >= 1 {
            std::fs::rename(&self.path, self.numbered(1))?;
        } else {
            std::fs::remove_file(&self.path)?;
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.written = 0;
        Ok(())
    }

    fn numbered(&self, index: u32) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{index}"));
        self.path.with_file_name(name)
    }
}

impl Write for SizeRotatingWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // Rotate between records, not mid-record: tracing hands us whole lines.
        if self.written >= self.max_bytes {
            self.rotate()?;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_at_the_size_budget_and_caps_kept_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs/velors.log");
        let mut writer = SizeRotatingWriter::open(path.clone(), 64, 2).unwrap();

        let line = [b'x'; 32];
        for _ in 0..10 {
            writer.write_all(&line).unwrap();
            writer.write_all(b"\n").unwrap();
        }
        writer.flush().unwrap();

        assert!(path.exists());
        assert!(path.with_file_name("velors.log.1").exists());
        assert!(path.with_file_name("velors.log.2").exists());
        assert!(
            !path.with_file_name("velors.log.3").exists(),
            "keep=2 drops the oldest"
        );
        assert!(
            std::fs::metadata(&path).unwrap().len() <= 64 + 33,
            "active file stays near the budget"
        );
    }

    #[test]
    fn no_data_is_lost_while_keep_covers_all_rotations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velors.log");
        let mut writer = SizeRotatingWriter::open(path.clone(), 64, 10).unwrap();

        for _ in 0..10 {
            writer.write_all(&[b'x'; 32]).unwrap();
            writer.write_all(b"\n").unwrap();
        }
        writer.flush().unwrap();

        let mut total = std::fs::metadata(&path).unwrap().len();
        for index in 1..=10 {
            let rotated = path.with_file_name(format!("velors.log.{index}"));
            if rotated.exists() {
                total += std::fs::metadata(rotated).unwrap().len();
            }
        }
        assert_eq!(total, 10 * 33);
    }

    #[test]
    fn appends_to_an_existing_file_without_truncating() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("velors.log");
        std::fs::write(&path, b"existing\n").unwrap();
        let mut writer = SizeRotatingWriter::open(path.clone(), 1024, 2).unwrap();
        writer.write_all(b"new\n").unwrap();
        writer.flush().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "existing\nnew\n");
    }
}
