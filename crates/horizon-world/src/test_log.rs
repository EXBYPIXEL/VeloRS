//! The one logger this crate's tests share: `log` takes a single logger per process, and the
//! tests that read what was logged run side by side, so each reads only its own thread's lines.
use std::cell::{Cell, RefCell};

type Record = (log::Level, String);

thread_local! {
    static RECORDS: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
    /// Lines logged while `RECORDS` was borrowed (from inside [`with_records`]): a logger is
    /// called implicitly by the code under test, so it must neither panic on the borrow nor
    /// lose the line; these surface, in order, at the next [`with_records`] or log call.
    static PENDING: RefCell<Vec<Record>> = const { RefCell::new(Vec::new()) };
    /// A [`clear`] asked for while `RECORDS` was borrowed (from inside [`with_records`]):
    /// the snapshot the outer call holds cannot be cleared under it, so the clear is
    /// applied at the next [`with_records`] or log call instead of panicking on the borrow.
    static CLEAR_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// Moves any [`PENDING`] lines into `records`, ahead of whatever is logged next.
fn flush_pending(records: &mut Vec<Record>) {
    let _ = PENDING.try_with(|pending| {
        if let Ok(mut pending) = pending.try_borrow_mut() {
            records.append(&mut pending);
        }
    });
}

/// Brings `records` up to date before it is read or appended to: a deferred [`clear`]
/// first (so lines logged after it, held in [`PENDING`], survive), then the pending lines.
fn prepare(records: &mut Vec<Record>) {
    if CLEAR_PENDING
        .try_with(|pending| pending.replace(false))
        .unwrap_or(false)
    {
        records.clear();
    }
    flush_pending(records);
}

struct Capture;
impl log::Log for Capture {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // Only errors are captured (see `capture`), so nothing else is even formatted,
        // whatever the process-wide max level is later raised to.
        metadata.level() == log::Level::Error
    }
    fn log(&self, record: &log::Record<'_>) {
        if record.level() != log::Level::Error {
            return;
        }
        // Format before borrowing: formatting the arguments may itself log, and that inner
        // line must not find `RECORDS` already borrowed.
        let line = (record.level(), record.args().to_string());
        // `try_with`, not `with`: logging from a thread-local destructor after `RECORDS`
        // was destroyed must drop the line, not panic inside the logger.
        let _ = RECORDS.try_with(|records| match records.try_borrow_mut() {
            Ok(mut records) => {
                prepare(&mut records);
                records.push(line);
            }
            Err(_) => {
                let _ = PENDING.try_with(|pending| {
                    if let Ok(mut pending) = pending.try_borrow_mut() {
                        pending.push(line);
                    }
                });
            }
        });
    }
    fn flush(&self) {}
}

static CAPTURE: Capture = Capture;
static INSTALL: std::sync::Once = std::sync::Once::new();

/// Installs the logger (once per process) and empties this thread's lines. The error
/// level is re-asserted on every call, not only at install: code under test may have
/// changed the process-wide max level since the last `capture`, and lowering it (say to
/// `Off`) would otherwise silently drop every line this capture is meant to record.
pub(crate) fn capture() {
    INSTALL.call_once(|| {
        log::set_logger(&CAPTURE).expect("only test_log installs a logger");
    });
    log::set_max_level(log::LevelFilter::Error);
    clear();
}

/// Forgets this thread's lines. Called from inside [`with_records`], where the records
/// are borrowed, it neither panics nor disturbs the snapshot that call is holding: lines
/// logged up to here are forgotten at the next read or log call, and lines logged after
/// this clear are kept.
pub(crate) fn clear() {
    // `try_with`, not `with`: clearing from a thread-local destructor after `RECORDS`
    // was destroyed has nothing left to forget and must not panic either.
    let cleared = RECORDS
        .try_with(|records| match records.try_borrow_mut() {
            Ok(mut records) => {
                records.clear();
                true
            }
            Err(_) => false,
        })
        .unwrap_or(true);
    let _ = CLEAR_PENDING.try_with(|pending| pending.set(!cleared));
    // Pending lines predate this clear, so they are forgotten now; any logged after it
    // (while still borrowed) land in the emptied `PENDING` and survive the deferred clear.
    let _ = PENDING.try_with(|pending| {
        if let Ok(mut pending) = pending.try_borrow_mut() {
            pending.clear();
        }
    });
}

/// `f` given what this thread logged since [`capture`] or [`clear`].
pub(crate) fn with_records<R>(f: impl FnOnce(&Vec<Record>) -> R) -> R {
    // Surface lines logged while `RECORDS` was borrowed; a nested call finds it borrowed
    // and simply reads the snapshot the outer call is holding.
    let _ = RECORDS.try_with(|records| {
        if let Ok(mut records) = records.try_borrow_mut() {
            prepare(&mut records);
        }
    });
    RECORDS.with_borrow(f)
}

#[test]
fn logging_while_formatting_or_reading_records_neither_panics_nor_loses_lines() {
    use log::Log as _;

    struct LogsWhileFormatting;
    impl std::fmt::Display for LogsWhileFormatting {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            log::error!("inner");
            write!(f, "outer")
        }
    }

    capture();
    // The inner line is logged while the outer record's arguments are being formatted.
    log::error!("{LogsWhileFormatting}");
    with_records(|records| {
        assert_eq!(
            records.as_slice(),
            &[
                (log::Level::Error, "inner".into()),
                (log::Level::Error, "outer".into())
            ]
        )
    });

    // Logging from inside `with_records`, while the records are borrowed, is kept and
    // surfaces at the next read instead of panicking on the borrow.
    clear();
    with_records(|records| {
        assert!(records.is_empty());
        log::error!("inside");
    });
    with_records(|records| {
        assert_eq!(records.as_slice(), &[(log::Level::Error, "inside".into())])
    });

    // Only errors are captured: a warning is neither enabled nor recorded, even when
    // handed to the logger directly, past the process-wide max level.
    clear();
    let warning = log::Metadata::builder()
        .level(log::Level::Warn)
        .target("test_log")
        .build();
    assert!(!CAPTURE.enabled(&warning));
    CAPTURE.log(
        &log::Record::builder()
            .args(format_args!("not captured"))
            .level(log::Level::Warn)
            .target("test_log")
            .build(),
    );
    with_records(|records| assert!(records.is_empty()));

    // Clearing from inside `with_records`, while the records are borrowed, neither
    // panics nor disturbs the snapshot being held; the line logged after the clear
    // survives it, and everything before it is gone at the next read.
    clear();
    log::error!("before-clear");
    with_records(|records| {
        assert_eq!(
            records.as_slice(),
            &[(log::Level::Error, "before-clear".into())]
        );
        clear();
        log::error!("after-clear");
        with_records(|records| {
            assert_eq!(
                records.as_slice(),
                &[(log::Level::Error, "before-clear".into())]
            )
        });
    });
    with_records(|records| {
        assert_eq!(
            records.as_slice(),
            &[(log::Level::Error, "after-clear".into())]
        )
    });

    // The same deferred clear is applied by the next log call, not only by a read,
    // and `capture` (which clears) is likewise safe from inside `with_records`.
    with_records(|_| clear());
    log::error!("fresh");
    with_records(|records| {
        assert_eq!(records.as_slice(), &[(log::Level::Error, "fresh".into())])
    });
    with_records(|_| capture());
    with_records(|records| assert!(records.is_empty()));
    clear();
}

#[test]
fn capture_reasserts_error_level_after_max_level_changed() {
    capture();
    // Perturb the process-wide max level upward rather than to `Off`, so a parallel
    // test's errors are never suppressed while this one runs; `capture` re-asserts the
    // level unconditionally, so this covers a lowered level by the same path.
    log::set_max_level(log::LevelFilter::Warn);
    capture();
    assert_eq!(log::max_level(), log::LevelFilter::Error);
    log::error!("after-level-change");
    with_records(|records| {
        assert_eq!(
            records.as_slice(),
            &[(log::Level::Error, "after-level-change".into())]
        )
    });
    clear();
}
