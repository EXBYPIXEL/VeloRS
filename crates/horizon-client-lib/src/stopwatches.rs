//! Copied verbatim from upstream `horizon-client/src/stopwatches.rs`; see PROVENANCE.md.
//! `Stopwatches`: the named wall-clock timers of `/stopwatch`, saved in
//! `data/minecraft/stopwatches.dat` as the elapsed milliseconds of each.
use crate::save;
use horizon_core::nbt::{Compound, JavaString, Tag};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};

/// `Util.getMillis`, measured from the first call.
pub fn current_time() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stopwatch {
    creation_time: i64,
    accumulated: i64,
}
impl Stopwatch {
    fn elapsed_ms(self, now: i64) -> i64 {
        // Saturate: `accumulated` comes straight from the saved dat, so a
        // hand-edited/corrupt value near `i64::MAX` must not overflow here
        // (panic in debug, wrap to a negative elapsed in release) on the
        // next query or save.
        self.accumulated
            .saturating_add(now.saturating_sub(self.creation_time))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stopwatches {
    watches: BTreeMap<String, Stopwatch>,
    dirty: bool,
}
fn file(root: &Path) -> PathBuf {
    root.join("data/minecraft/stopwatches.dat")
}
impl Stopwatches {
    pub fn load(root: &Path) -> Self {
        let mut s = Self::default();
        let now = current_time();
        if let Some(Tag::Compound(data)) =
            save::read_saved_dat(&file(root)).and_then(|t| t.get("data").cloned())
            && let Some(Tag::Compound(map)) = data.get(&JavaString::from("stopwatches"))
        {
            for (k, v) in map.iter() {
                if let Tag::Long(ms) = v {
                    s.watches.insert(
                        k.to_string_lossy(),
                        Stopwatch {
                            creation_time: now,
                            accumulated: *ms,
                        },
                    );
                }
            }
        }
        s
    }
    pub fn save(&mut self, root: &Path) {
        if !self.dirty && self.watches.is_empty() {
            return;
        }
        let now = current_time();
        let map: Compound = self
            .watches
            .iter()
            .map(|(k, w)| (k.as_str().into(), Tag::Long(w.elapsed_ms(now))))
            .collect();
        // Clear `dirty` only once the write lands: after the last watch is
        // removed, a failed write with `dirty` already cleared would make
        // every later `save` return early above, so the removal would never
        // reach disk and the watch would resurrect on the next load.
        match save::write_dat(
            &file(root),
            Tag::compound([
                ("data", Tag::compound([("stopwatches", Tag::Compound(map))])),
                ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ]),
        ) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("Horizon: the stopwatches are not saved: {e}"),
        }
    }
    pub fn ids(&self) -> Vec<String> {
        self.watches.keys().cloned().collect()
    }
    /// `add`: false when the id exists.
    pub fn create(&mut self, id: &str) -> bool {
        if self.watches.contains_key(id) {
            return false;
        }
        self.watches.insert(
            id.to_owned(),
            Stopwatch {
                creation_time: current_time(),
                accumulated: 0,
            },
        );
        self.dirty = true;
        true
    }
    /// `update` with a fresh stopwatch.
    pub fn restart(&mut self, id: &str) -> bool {
        let Some(w) = self.watches.get_mut(id) else {
            return false;
        };
        *w = Stopwatch {
            creation_time: current_time(),
            accumulated: 0,
        };
        self.dirty = true;
        true
    }
    pub fn remove(&mut self, id: &str) -> bool {
        let removed = self.watches.remove(id).is_some();
        self.dirty |= removed;
        removed
    }
    /// `Stopwatch.elapsedSeconds`.
    pub fn elapsed_seconds(&self, id: &str) -> Option<f64> {
        self.watches
            .get(id)
            .map(|w| w.elapsed_ms(current_time()) as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_ms_saturates_instead_of_overflowing() {
        // Ordinary elapsed is unchanged.
        let w = Stopwatch {
            creation_time: 100,
            accumulated: 50,
        };
        assert_eq!(w.elapsed_ms(350), 300);
        // A saved `accumulated` at the limit (hand-edited/corrupt dat) plus
        // any further elapsed saturates instead of overflowing.
        let w = Stopwatch {
            creation_time: 0,
            accumulated: i64::MAX,
        };
        assert_eq!(w.elapsed_ms(1), i64::MAX);
        // The subtraction saturates too, rather than overflowing.
        let w = Stopwatch {
            creation_time: i64::MIN,
            accumulated: 0,
        };
        assert_eq!(w.elapsed_ms(0), i64::MAX);
    }

    #[test]
    fn failed_save_of_last_removal_is_retried() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "velors-stopwatches-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();

        let mut s = Stopwatches::default();
        assert!(s.create("a"));
        s.save(&root);
        assert!(!s.dirty);
        assert_eq!(Stopwatches::load(&root).ids(), ["a"]);

        // Remove the last watch, then block the write: `data` as a regular
        // file makes creating `data/minecraft` fail.
        assert!(s.remove("a"));
        std::fs::remove_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data"), b"blocked").unwrap();
        s.save(&root);
        assert!(s.dirty, "a failed write must stay dirty so it is retried");

        // Unblock: the next save must persist the now-empty map instead of
        // returning early and letting "a" resurrect on the next load.
        std::fs::remove_file(root.join("data")).unwrap();
        s.save(&root);
        assert!(!s.dirty);
        assert!(file(&root).exists());
        assert!(Stopwatches::load(&root).ids().is_empty());

        std::fs::remove_dir_all(&root).unwrap();
    }
}
