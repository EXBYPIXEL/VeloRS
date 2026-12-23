//! The dedicated server's profiler console words: `horizon-report`
//! and `horizon-trace`.
//!
//! Horizon copy, harmonized for Bedrock: the words and their
//! recording semantics follow Horizon's dedicated console
//! (`interface/dedicated/mod.rs` + `report.rs`, whose word parser
//! is vendored verbatim in [`report`]). There is ONE recording,
//! shared by both words: starting either while the other records
//! is refused, `stop` under either word stops it, only
//! `horizon-report` takes `status` (`horizon-trace status` is a
//! usage error, as Horizon's `parse_trace` rejects it), and every
//! recording turns the report spans on
//! (`tick_profile::SPANS_REPORT`, Horizon's `Recording::start` —
//! never `SPANS_SESSION`, which is the separate profiler
//! session's) and samples mob costs one tick in
//! `tick_profile::SAMPLE_EVERY` whatever `--no-samples` says:
//! in Horizon that flag only drops the stack sampler, the mob
//! costs are always in the capture. The malformed-word replies
//! and the idle `stop`/`status` reply are Horizon's own lines.
//!
//! Live wiring: `execute` in `src/main.rs` routes every parsed
//! console `(cmd, args)` pair through [`execute_console_command`]
//! before plugin routing, and `src/lib.rs` splices
//! [`CONSOLE_ENTRIES`] into help/tab-completion, so both words are
//! accepted, listed, and run by the Bedrock console. A `Record`
//! starts a real recording owned here: a sampler thread reads
//! this process's own counters (`/proc/self/stat` CPU ticks and
//! thread count, `/proc/self/status` RSS) four times a second
//! until the requested window ends or `stop` lands, then writes
//! the summary (elapsed, sample count, CPU-tick delta, peak RSS,
//! thread range, the per-mob costs drained from
//! `tick_profile`'s global report bridge — the production mob
//! loop times every mob by kind/dimension on sampled ticks —
//! and the timeline rows when asked) to
//! `horizon-<kind>-<unix>-<pid>-<gen>.txt` in
//! `$HORIZON_REPORT_DIR` (created if missing; opened create-new,
//! with a numeric suffix if that name already exists, so a
//! restart reusing a pid within the same second cannot overwrite
//! the earlier report) or the working directory, and keeps it
//! for `horizon-report status`, so a recording that expired on its own (the sampler
//! thread has no console to print to, and Bedrock has no tick
//! loop logging saved captures as Horizon does) still hands its
//! summary and report path back on request. If the sampler
//! thread is starved past the window's end (the loaded server
//! being profiled is exactly when that happens), the next
//! `status` or start finalizes the expired recording itself
//! instead of reporting it as still recording past its window
//! or refusing the new start until the sampler wakes. While
//! that finalize
//! runs on the sampler thread, a new start is refused and both
//! `status` and a racing `stop` report the finishing recording
//! (never the idle line), where Horizon's synchronous finalize
//! leaves no such window to interleave in.
//!
//! Honest limits: no stack sampler and no `.hzperf` capture —
//! `--no-samples` stops the process-counter reads (endpoints
//! only, unless a timeline needs its rows) instead of Horizon's
//! stack samples; the mod/session sampling sets have no Bedrock
//! caller.
//! Each process counter is independently optional: a platform
//! without `/proc`, or one exposing only some of the CPU, RSS,
//! and thread fields, omits the missing summary fields and shows
//! `-` for them in timeline rows instead of zero-filling them,
//! and a non-UTF-8 process name in either `/proc` file drops
//! none of them (both files are read and parsed as bytes).
//! `report::LOOSE_ENTITIES` remains vendored-only (no
//! level counter reads it).
//!
//! Visibility audit (grep over `src/` + `crates/`): this module's
//! only `pub` surfaces are [`CONSOLE_ENTRIES`] and
//! [`execute_console_command`], and both have production callers,
//! so neither is demotable without breaking them:
//! [`CONSOLE_ENTRIES`] is chained (not re-typed — this table is
//! the single owner of both entries, no duplicate copy exists in
//! `src/` or `crates/`) into `command_names` and `help_entries`
//! in `src/lib.rs`, and [`execute_console_command`] is called by
//! `execute` in `src/main.rs` before the other console words and
//! plugin routing. The vendored word parser stays behind the
//! private `report` submodule: its `pub` items are not reachable
//! outside this module, and `report::LOOSE_ENTITIES` in
//! particular has no caller anywhere in `src/` or `crates/` —
//! vendored-only, kept for parity, not live wiring.

mod report;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// `(name, description, usage)` for `horizon-report` / `horizon-trace`,
/// in `CONSOLE_COMMANDS` (`src/lib.rs`) shape: bare name, slash usage.
/// The single owner of these strings: help/completion splice this
/// table instead of re-typing them.
pub const CONSOLE_ENTRIES: &[(&str, &str, &str)] = &[
    (
        "horizon-report",
        "Record a profiler report (samples + optional timeline)",
        "/horizon-report [seconds|stop|status] [--no-samples] [--timeline] [--profile]",
    ),
    (
        "horizon-trace",
        "Record a timeline-only profiler trace",
        "/horizon-trace [seconds|stop]",
    ),
];

/// A dedicated-console profiler word, already parsed. `Report` and
/// `Trace` stay distinct for naming the recording and its file,
/// but they drive the one shared recording (Horizon's single
/// `state.report`): either word's `Stop` stops it, and starting
/// either while the other records is refused.
#[derive(Debug, PartialEq)]
enum ConsoleCommand {
    Report(report::Command),
    Trace(report::Command),
}

/// Dispatch an already-parsed console `(cmd, args)` pair — the shape
/// `execute` in `src/main.rs` holds after its own `parse_console_line`
/// (BOM and exactly one slash already stripped, `cmd` lowercased,
/// `args` case preserved; that normalization is owned there, not
/// duplicated here). A `cmd` still carrying a slash is what the
/// router produces for `//horizon-report` and stays foreign.
/// `cmd` matching is case-insensitive, and argument words are
/// lowercased (every argument of these two commands is a keyword,
/// flag, or number — never free text whose case matters).
/// `None` means "not ours, fall through to the other console
/// commands"; `Some(Err(usage))` means "ours, but malformed: print
/// this line" (Horizon's own wording). That split is the part a
/// router must not reinvent: treating an unknown word as a report error would
/// swallow every other console command, and treating a malformed
/// report word as fall-through would silently drop it.
fn parse_console_command(
    cmd: &str,
    args: &str,
) -> Option<Result<ConsoleCommand, &'static str>> {
    let entry = CONSOLE_ENTRIES
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(cmd))?;
    // Lowercase the whole argument string at most once, and only
    // when it actually carries an ASCII uppercase letter: the
    // common console line (digits and lowercase flags) then
    // splits straight out of `args` with no string allocation
    // at all, where lowercasing token by token allocated a
    // `String` per argument plus a second `Vec` of references
    // into them. ASCII lowercasing cannot move a
    // `split_whitespace` boundary (it rewrites only `A-Z`), and
    // non-ASCII bytes pass through untouched either way, so the
    // tokens the parser sees are identical.
    let lowered;
    let args = if args.bytes().any(|b| b.is_ascii_uppercase()) {
        lowered = args.to_ascii_lowercase();
        &lowered
    } else {
        args
    };
    // Tokens land in a stack buffer, not a fresh `Vec`: every
    // accepted line carries at most four distinct words (one
    // positional plus the three report flags; trace takes one),
    // so collecting into a `Vec` allocated on every console
    // command for a handful of references. The parser does
    // accept repeated flags, though, so a line past the buffer
    // spills into a `Vec` holding every token in order — the
    // parser sees exactly the tokens `collect` handed it,
    // however many there are, and a malformed word beyond the
    // buffer still rejects the line instead of being truncated
    // away into an accepted one.
    let mut stack = [""; 8];
    let mut count = 0;
    let mut spilled: Option<Vec<&str>> = None;
    for token in args.split_whitespace() {
        if let Some(tokens) = &mut spilled {
            tokens.push(token);
        } else if count < stack.len() {
            stack[count] = token;
            count += 1;
        } else {
            let mut tokens = Vec::with_capacity(count + 1);
            tokens.extend_from_slice(&stack[..count]);
            tokens.push(token);
            spilled = Some(tokens);
        }
    }
    let rest: &[&str] = match &spilled {
        Some(tokens) => tokens,
        None => &stack[..count],
    };
    // Horizon's own malformed-word lines (its console log), with
    // `report::MAX_SECONDS` = 600 spelled out; the help entries
    // above keep the Bedrock console's slash-usage shape instead.
    let (parsed, wrap, usage): (
        Result<report::Command, ()>,
        fn(report::Command) -> ConsoleCommand,
        &'static str,
    ) = match entry.0 {
        "horizon-report" => (
            report::parse(rest),
            ConsoleCommand::Report,
            "horizon-report [SECONDS | stop | status] [--no-samples] [--timeline]: \
             1 to 600 seconds, 60 by default",
        ),
        _ => (
            report::parse_trace(rest),
            ConsoleCommand::Trace,
            "horizon-trace [SECONDS | stop]: 1 to 600 seconds, 30 by default",
        ),
    };
    Some(parsed.map(wrap).map_err(|()| usage))
}

/// Route one parsed console pair: `None` = not ours (fall through),
/// `Some(reply)` = ours, print this. The production caller is
/// `execute` in `src/main.rs`, before plugin routing.
pub fn execute_console_command(cmd: &str, args: &str) -> Option<String> {
    match parse_console_command(cmd, args)? {
        Err(usage) => Some(usage.to_string()),
        Ok(ConsoleCommand::Report(command)) => Some(run(0, command)),
        Ok(ConsoleCommand::Trace(command)) => Some(run(1, command)),
    }
}

/// Recording kinds, for naming the recording and its file:
/// 0 = report, 1 = trace. One recording at a time, whichever
/// word started it (Horizon's single `state.report`).
const KINDS: [&str; 2] = ["report", "trace"];

struct Sample {
    at_ms: u64,
    cpu_ticks: Option<u64>,
    rss_kib: Option<u64>,
    threads: Option<u64>,
}

struct Session {
    kind: usize,
    started: Instant,
    seconds: u32,
    samples_on: bool,
    timeline: bool,
    generation: u64,
    samples: Vec<Sample>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// `(generation, summary)` of the last finished recording:
/// generations only grow, so a slow `finalize` of an older
/// recording can never overwrite the summary a newer one
/// already stored for `status`. An `Arc<str>`, not a `String`:
/// `status` clones it under the session lock (its snapshot
/// must pair with the slot/finalizing state), and a timeline
/// summary runs to ~2400 rows — cloning that `String` held
/// the session lock for the whole memcpy, blocking the
/// sampler's push and any start/stop behind a status reply.
/// The `Arc` clone is a refcount bump; the copy into the
/// reply `String` happens after the locks drop. `finalize`
/// pays the same one copy storing it as it did cloning its
/// summary into a `String` slot.
static LAST: Mutex<Option<(u64, Arc<str>)>> = Mutex::new(None);
/// Newest generation ever started; `start` mints each recording's
/// generation by incrementing this one counter (under the session
/// lock), so there is no second counter to drift from it. A delayed
/// `finalize` must compare against this, not just the slot's
/// current occupant:
/// the occupant may be a third recording (or none) by then, and
/// the span switch / mob sink belong to the newest recording
/// that claimed them, whose own finalize may not have run yet.
static LATEST_GENERATION: AtomicU64 = AtomicU64::new(0);
/// `(generation, kind)` of a recording taken out of the slot whose
/// `finalize` has not finished. Horizon finalizes synchronously on
/// its tick thread, so no start/status can interleave; here the
/// sampler thread finalizes an expired recording while the console
/// stays live, and without this gate a start landing between the
/// take and the drain would clear the mob sink under the finishing
/// recording (its costs lost as "superseded") and `status` would
/// answer with the previous summary. Set atomically with the take
/// (under the session lock), cleared by `finalize`'s guard after
/// `LAST` is stored. Lock order: SESSION before FINALIZING, never
/// the reverse.
static FINALIZING: Mutex<Option<(u64, usize)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Upfront capacity for the two `/proc` read buffers. The
/// endpoint reads (`start`/`finalize`, via [`process_counters`])
/// and the sampler's first tick used to start from empty
/// buffers, so `read_to_end` grew them in doubling steps from
/// a 32-byte first read — ten reallocations and a fragmented
/// read sequence for every endpoint pair, on the loaded server
/// being profiled. `/proc/self/stat` runs a few hundred bytes
/// and `/proc/self/status` ~1.5 KiB, so these hints hold a
/// typical file in one read with no growth. They are hints,
/// not limits: a larger file (a status with many groups, say)
/// still reads whole, `read_to_end` growing past the hint as
/// before.
const STAT_BUFFER_CAPACITY: usize = 1024;
const STATUS_BUFFER_CAPACITY: usize = 4096;

/// This process's counters now: (CPU ticks utime+stime, RSS KiB,
/// thread count). Each is `None` where its `/proc` field is
/// unavailable, independently of the others: a missing RSS must
/// not turn a real CPU/thread reading into a fabricated zero
/// peak, and vice versa. Read as bytes, not text: both files
/// carry the process name (`comm` / `Name:`), which need not be
/// UTF-8, and a text read failing on the name would drop every
/// counter behind it and report a working `/proc` as
/// unavailable.
fn process_counters() -> (Option<u64>, Option<u64>, Option<u64>) {
    process_counters_reusing(
        &mut Vec::with_capacity(STAT_BUFFER_CAPACITY),
        &mut Vec::with_capacity(STATUS_BUFFER_CAPACITY),
    )
}

/// [`process_counters`] into caller-owned buffers: the sampler
/// ticks four times a second for up to 600s, and `fs::read`
/// allocated a fresh `Vec` for each `/proc` file on every tick.
/// Reusing the two buffers keeps their capacity across ticks, so
/// after the first read the tick allocates nothing for the file
/// contents. Each buffer is cleared before its read (and again
/// if the read fails), so a shorter later file — or a vanished
/// one — can never resurrect counters from the previous tick's
/// bytes.
fn process_counters_reusing(
    stat: &mut Vec<u8>,
    status: &mut Vec<u8>,
) -> (Option<u64>, Option<u64>, Option<u64>) {
    process_counters_from_paths(
        std::path::Path::new("/proc/self/stat"),
        std::path::Path::new("/proc/self/status"),
        stat,
        status,
    )
}

fn process_counters_from_paths(
    stat_path: &std::path::Path,
    status_path: &std::path::Path,
    stat: &mut Vec<u8>,
    status: &mut Vec<u8>,
) -> (Option<u64>, Option<u64>, Option<u64>) {
    read_into(stat_path, stat);
    read_into(status_path, status);
    process_counters_from(stat, status)
}

/// Read `path` into `buf`, replacing whatever it held. A failed
/// open or read leaves `buf` empty — no counters, exactly as the
/// old `fs::read(..).unwrap_or_default()` — never the previous
/// tick's bytes and never a partial read parsed as whole.
fn read_into(path: &std::path::Path, buf: &mut Vec<u8>) {
    use std::io::Read as _;
    buf.clear();
    let read = std::fs::File::open(path).and_then(|mut file| file.read_to_end(buf));
    if read.is_err() {
        buf.clear();
    }
}

fn process_counters_from(
    stat: &[u8],
    status: &[u8],
) -> (Option<u64>, Option<u64>, Option<u64>) {
    let (cpu_ticks, threads) = parse_stat_counters(stat);
    (cpu_ticks, parse_rss_kib(status), threads)
}

/// One numeric `/proc` field; anything else (including non-UTF-8
/// bytes) is no reading, never a zero. Parsed byte by byte, not
/// via UTF-8 validation plus the generic integer parser: the
/// sampler runs this on every counter four times a second, and
/// a kernel counter field is plain unsigned decimal — no sign,
/// no whitespace (callers hand over one split field), leading
/// zeros allowed. A sign or any non-digit is therefore a
/// malformed field (`None`, as a failed parse was), an empty
/// field is `None` rather than a fabricated zero, and overflow
/// is `None` rather than a wrapped small reading.
fn parse_u64_field(field: &[u8]) -> Option<u64> {
    if field.is_empty() {
        return None;
    }
    let mut value: u64 = 0;
    for &byte in field {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit <= 9)?;
        value = value.checked_mul(10)?.checked_add(u64::from(digit))?;
    }
    Some(value)
}

/// RSS KiB from `/proc/self/status` bytes: the `VmRSS:` line's
/// first value, independently of whatever bytes the `Name:` line
/// (or any other line) carries.
fn parse_rss_kib(status: &[u8]) -> Option<u64> {
    status.split(|b| *b == b'\n').find_map(|line| {
        line.strip_prefix(b"VmRSS:".as_slice())?
            .split(|b| b.is_ascii_whitespace())
            .find(|field| !field.is_empty())
            .and_then(parse_u64_field)
    })
}

/// `(CPU ticks utime+stime, thread count)` from `/proc/self/stat`
/// bytes. The sampler reads this four times a second, so walk the
/// field iterator only as far as `num_threads` instead of
/// collecting all ~52 fields into a `Vec` per tick. Each counter
/// stays independently optional: a malformed or missing `utime`
/// drops the CPU sum, never the thread count behind it.
fn parse_stat_counters(stat: &[u8]) -> (Option<u64>, Option<u64>) {
    // The comm in parentheses may itself contain spaces, `)`, and
    // non-UTF-8 bytes, so the fields start after the LAST `)`, at
    // field 3 (state): utime=14 (index 11), stime=15 (next),
    // num_threads=20 (five fields after stime).
    let Some(close) = stat.iter().rposition(|&b| b == b')') else {
        return (None, None);
    };
    let mut fields = stat[close + 1..]
        .split(|b| b.is_ascii_whitespace())
        .filter(|field| !field.is_empty());
    let utime = fields.nth(11).and_then(parse_u64_field);
    let stime = fields.next().and_then(parse_u64_field);
    let threads = fields.nth(4).and_then(parse_u64_field);
    let cpu_ticks = match (utime, stime) {
        (Some(utime), Some(stime)) => utime.checked_add(stime),
        _ => None,
    };
    (cpu_ticks, threads)
}

/// The summary's process line, naming only the counters the
/// platform actually exposed. The CPU delta spans the first and
/// last samples that actually carry a CPU reading (a transiently
/// missing endpoint reading must not drop the whole line, and a
/// lone reading is no delta at all, never `cpu +0`); RSS and
/// threads aggregate whichever samples have them. No counter at
/// all is the unavailable line, never zeros.
/// Test-only owned form of [`write_process_summary`]: production
/// (`finalize`) writes the line straight into the summary buffer
/// instead of allocating this `String` and copying it in.
#[cfg(test)]
fn process_summary(samples: &[Sample]) -> String {
    let mut out = String::with_capacity(64);
    write_process_summary(&mut out, samples);
    out
}

fn write_process_summary(out: &mut String, samples: &[Sample]) {
    // One pass, no allocation: this used to walk the samples
    // four times (CPU endpoints, RSS peak, thread min, thread
    // max) and build a `String` per part plus a joined copy on
    // top of the summary buffer the line lands in. A 600s
    // timeline holds ~2400 samples, so the extra passes and
    // throwaway strings were finalize-time work for bytes that
    // are written once either way. `cpu_last` stays `None`
    // until a second CPU reading lands, so a lone reading is
    // still no delta.
    let mut cpu_first: Option<u64> = None;
    let mut cpu_last: Option<u64> = None;
    let mut peak_rss: Option<u64> = None;
    let mut threads_min: Option<u64> = None;
    let mut threads_max: Option<u64> = None;
    for sample in samples {
        if let Some(cpu) = sample.cpu_ticks {
            if cpu_first.is_none() {
                cpu_first = Some(cpu);
            } else {
                cpu_last = Some(cpu);
            }
        }
        if let Some(rss) = sample.rss_kib {
            peak_rss = Some(peak_rss.map_or(rss, |peak| peak.max(rss)));
        }
        if let Some(threads) = sample.threads {
            threads_min = Some(threads_min.map_or(threads, |min| min.min(threads)));
            threads_max = Some(threads_max.map_or(threads, |max| max.max(threads)));
        }
    }
    if cpu_last.is_none() && peak_rss.is_none() && threads_min.is_none() {
        out.push_str("process counters unavailable on this platform (no /proc)");
        return;
    }
    use std::fmt::Write as _;
    out.push_str("process:");
    let mut separator = " ";
    if let (Some(first), Some(last)) = (cpu_first, cpu_last) {
        let _ = write!(out, "{separator}cpu +{} ticks", last.saturating_sub(first));
        separator = ", ";
    }
    if let Some(peak_rss) = peak_rss {
        let _ = write!(out, "{separator}peak RSS {peak_rss} KiB");
        separator = ", ";
    }
    if let (Some(threads_min), Some(threads_max)) = (threads_min, threads_max) {
        let _ = write!(out, "{separator}threads {threads_min}-{threads_max}");
    }
}

/// Upfront capacity for a `finalize` summary: header, process
/// line, mob-cost header, timeline header and the `wrote ...`
/// tail fit the fixed part, each mob row ~80 bytes and each
/// timeline row ~32. The per-row estimates must cover the rows
/// `finalize` actually formats, not just short ones: a timeline
/// row late in a 600s window with a long-lived process's
/// counters (`\n600000 3153600000 67108864 999`) is 31 bytes and
/// a mob row with a namespaced kind
/// (`\nthe_nether minecraft:wither_skeleton 1234.567 ms over
/// 123456 mob ticks`) is 71, so the old 24/48 estimates (and a
/// 256-byte fixed part the headers plus tail already exceed)
/// still let the buffer grow mid-summary — reallocating, and
/// copying the ~60-77 KiB built so far whenever it could not
/// extend in place — for a size known before the first byte.
/// The mob/timeline reserves also used to land after the header
/// (and, for the timeline, after the mob rows) were already
/// written, with the same growth. Saturating arithmetic:
/// capacity is only a hint, and a bogus row count must not
/// overflow into a panic or a tiny buffer; a row past its
/// estimate (a longer report path, say) still grows the buffer
/// as before, never truncates.
fn summary_capacity(mob_rows: usize, timeline_rows: usize) -> usize {
    384usize
        .saturating_add(mob_rows.saturating_mul(80))
        .saturating_add(timeline_rows.saturating_mul(32))
}

/// One unsigned value's decimal digits, straight into `out`:
/// the digits are built back-to-front in a stack buffer (20
/// bytes cover `u64::MAX`) and copied in as one slice, so the
/// row writer below pays no `core::fmt` machinery — no
/// `Arguments`, no `Formatter`, no `Display` dispatch — for
/// each of a timeline's four numbers. A 600s timeline holds
/// ~2400 rows, so the old `write!` per row ran that machinery
/// ~9600 times per finalize for bytes that land in the
/// summary buffer either way; the digits written are exactly
/// the ones `Display` produced, zero included.
fn write_u64(out: &mut String, mut value: u64) {
    if value == 0 {
        out.push('0');
        return;
    }
    let mut digits = [0u8; 20];
    let mut start = digits.len();
    while value > 0 {
        start -= 1;
        digits[start] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    // Every byte written above is an ASCII digit.
    out.push_str(std::str::from_utf8(&digits[start..]).unwrap());
}

/// One timeline counter: its value, or `-` where the platform
/// did not expose it (a real zero still prints as `0`).
fn write_counter(out: &mut String, counter: Option<u64>) {
    match counter {
        Some(value) => write_u64(out, value),
        None => out.push('-'),
    }
}

/// One timeline row (`\n<ms> <cpu> <rss> <threads>`), written
/// straight into the summary buffer: no throwaway `String`
/// per row and no `write!` per row (see [`write_u64`]).
fn write_timeline_row(out: &mut String, sample: &Sample) {
    out.push('\n');
    write_u64(out, sample.at_ms);
    out.push(' ');
    write_counter(out, sample.cpu_ticks);
    out.push(' ');
    write_counter(out, sample.rss_kib);
    out.push(' ');
    write_counter(out, sample.threads);
}

fn run(kind: usize, command: report::Command) -> String {
    match command {
        report::Command::Record {
            seconds,
            samples,
            timeline,
        } => start(kind, seconds, samples, timeline),
        // Either word's `stop` stops the one recording (Horizon).
        // A stop racing the sampler thread's expiry finalize is
        // not idle: the recording exists and is finishing, and
        // answering Horizon's idle line would tell the operator
        // there is nothing to retrieve moments before `status`
        // hands back its summary.
        report::Command::Stop => match take_session() {
            TakeOutcome::Taken(session) => finalize(session),
            TakeOutcome::Finalizing(finishing_kind) => format!(
                "horizon-{}: previous recording is finishing; \
                 'horizon-report status' in a moment for its summary",
                KINDS[finishing_kind]
            ),
            TakeOutcome::Idle => "No performance report is being recorded".to_string(),
        },
        report::Command::Status => status(),
    }
}

/// Capacity for a recording's sample vector, reserved once in
/// `start` before the session lock is taken. The vector used to
/// start as `vec![initial]`, so the sampler's pushes grew it
/// under the session lock — eleven reallocations copying the
/// samples so far over a 600s recording, each one blocking
/// console status/stop/start for
/// the copy, and the doubling growth ended holding capacity
/// for ~4096 samples where ~2401 ever land. With samples to
/// take the whole recording is known up front: the initial
/// sample, one per anchored 250ms tick strictly inside the
/// window, and `finalize`'s closing sample, plus one spare
/// for tick jitter. Without them (`--no-samples`, no
/// timeline) only the two endpoints ever land, so no
/// window-sized buffer is reserved for a recording that will
/// never fill it. The window is capped at the parser's own
/// maximum: capacity is only a hint (the vector still grows
/// if a future caller ever pushes past it), and an uncapped
/// hint would let a huge `seconds` demand a huge upfront
/// allocation for a recording the parser would never accept.
fn sample_capacity(seconds: u32, samples_on: bool, timeline: bool) -> usize {
    if samples_on || timeline {
        seconds.min(report::MAX_SECONDS) as usize * 4 + 2
    } else {
        2
    }
}

/// A recording's initial sample and the instant its window
/// starts. `started` is taken before the counter reads, so
/// the sample's `at_ms` is the reading's real offset into the
/// recording instead of a fabricated 0 for a reading taken
/// before the recording existed. `start` calls this before
/// taking the session lock: the reads are `/proc` file IO,
/// and running them under that lock (as the initial sample
/// used to be read) blocked console status/stop/start and
/// the sampler's push for both file reads on every accepted
/// recording — the exact hold the sampler's own unlocked
/// reads exist to avoid.
fn initial_sample(
    read_counters: impl FnOnce() -> (Option<u64>, Option<u64>, Option<u64>),
) -> (Instant, Sample) {
    let started = Instant::now();
    let (cpu_ticks, rss_kib, threads) = read_counters();
    let sample = Sample {
        at_ms: started.elapsed().as_millis() as u64,
        cpu_ticks,
        rss_kib,
        threads,
    };
    (started, sample)
}

fn start(kind: usize, seconds: u32, samples_on: bool, timeline: bool) -> String {
    // An expired recording the sampler has not finalized yet
    // (starved under the load being profiled) must not refuse
    // this start: finalize it here, its summary riding along
    // as a prefix so the operator still gets its report path.
    // The expiry is re-checked under the session lock, not
    // only in `take_expired_session` before it: a start
    // descheduled between that check and this lock (the loaded
    // server being profiled is exactly when that happens)
    // otherwise refused the new recording with the expired
    // one's elapsed past its window, until the sampler woke.
    // Looping back through the take finalizes it instead;
    // each turn either finalizes a recording or reaches a
    // gate below, so the loop cannot spin on one recording.
    let mut prefix = String::new();
    // Reserved before the loop, hence before the session lock:
    // the allocation itself must not run under that lock
    // either, and the buffer survives the expired-finalize
    // retry turns instead of being re-reserved each turn. A
    // refused start drops it unused — one console-rate
    // allocation, against growth copies under the lock on
    // every accepted recording (see `sample_capacity`).
    let mut samples = Vec::with_capacity(sample_capacity(seconds, samples_on, timeline));
    let generation = loop {
        if let Some(expired) = take_expired_session() {
            // Straight into `prefix`: `push_str(&format!(...))`
            // copied the whole expired summary into a throwaway
            // `String` first.
            use std::fmt::Write as _;
            let _ = writeln!(prefix, "{}", finalize(expired));
            continue;
        }
        // The initial counter read runs before the session
        // lock, not under it (see `initial_sample`). A refused
        // start — or a retry turn that finalizes an expired
        // recording first — drops the reading and re-reads
        // fresh on the next turn, so the published recording's
        // window never starts from a stale sample; that is one
        // console-rate `/proc` pair against file IO under the
        // lock on every accepted recording. `started` predates
        // the lock wait by that read, so the anchored sampler
        // ticks and the expiry count from the window's real
        // start, and the initial row stays ahead of every
        // sampler row.
        let (started, initial) = initial_sample(process_counters);
        let mut session = lock(&SESSION);
        if let Some(active) = &*session {
            // One elapsed reading decides expiry and fills the
            // refusal line: reading the clock twice could
            // refuse with an elapsed past the window the first
            // reading had just judged unexpired. The line is
            // formatted after the lock drops — allocation and
            // formatting under it only stall the sampler's
            // push and a racing stop behind a refusal.
            let elapsed = active.started.elapsed();
            if window_expired(elapsed, active.seconds) {
                drop(session);
                continue;
            }
            let (active_kind, active_seconds) = (active.kind, active.seconds);
            drop(session);
            return format!(
                "{prefix}A performance report is already being recorded \
                 (horizon-{}, {:.1}s of {}s); stop it first",
                KINDS[active_kind],
                elapsed.as_secs_f64(),
                active_seconds
            );
        }
        if let Some((_, finishing_kind)) = *lock(&FINALIZING) {
            drop(session);
            return format!(
                "{prefix}horizon-{}: the previous recording is still finishing; \
                 retry in a moment",
                KINDS[finishing_kind]
            );
        }
        let generation = LATEST_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        // Spans and mob-cost sampling on while still holding the
        // session lock, before the recording is visible: a `stop`
        // racing this start can only take the recording after
        // both, so its switch-off in `finalize` can never land
        // before these and leave them stuck on with nothing
        // recording. Both are unconditional (Horizon's
        // `Recording::start`): `--no-samples` drops only the
        // process-counter sampling, never the mob costs.
        super::tick_profile::want_spans(super::tick_profile::SPANS_REPORT, true);
        super::tick_profile::set_global_report_sampling(true);
        samples.push(initial);
        *session = Some(Session {
            kind,
            started,
            seconds,
            samples_on,
            timeline,
            generation,
            samples,
        });
        break generation;
    };
    if let Err(e) = std::thread::Builder::new()
        .name(format!("horizon-{}-sampler", KINDS[kind]))
        .spawn(move || sampler(generation))
    {
        // No sampler means nothing would ever expire this
        // recording: close it now (spans/sampling off, summary
        // kept) instead of leaving it "recording" until a
        // manual stop. The finalize summary (with the report
        // path) rides along in the reply instead of being
        // discarded, so the operator need not guess that
        // `status` holds it; a racing `stop` that already took
        // the recording finalized it itself.
        return match take_session_if(generation) {
            Some(session) => format!(
                "{prefix}horizon-{}: could not start sampler thread: {e}\n{}",
                KINDS[kind],
                finalize(session)
            ),
            None => format!(
                "{prefix}horizon-{}: could not start sampler thread: {e} \
                 (recording already stopped)",
                KINDS[kind]
            ),
        };
    }
    format!(
        "{prefix}horizon-{}: recording for {seconds}s (samples {}, timeline {}); \
         'horizon-{} stop' ends it early, 'horizon-report status' shows progress",
        KINDS[kind],
        if samples_on { "on" } else { "off" },
        if timeline { "on" } else { "off" },
        KINDS[kind],
    )
}

/// How long the sampler sleeps before its next tick, anchored to
/// the recording's start: ticks fall at 250ms multiples of
/// `started` (capped at the expiry deadline), so the counter
/// reads and lock time of earlier ticks shorten the next sleep
/// instead of pushing every later tick — and the expiry itself —
/// late by their accumulated total. A tick overrun past several
/// multiples skips the missed ones rather than burst-sampling to
/// catch up; at or past the deadline the delay is zero and the
/// caller's expiry check finalizes immediately.
fn next_sampler_delay(elapsed: Duration, seconds: u32) -> Duration {
    const TICK_MS: u128 = 250;
    let next_tick_ms = (elapsed.as_millis() / TICK_MS + 1) * TICK_MS;
    let next_tick = Duration::from_millis(u64::try_from(next_tick_ms).unwrap_or(u64::MAX));
    next_tick
        .min(Duration::from_secs(u64::from(seconds)))
        .saturating_sub(elapsed)
}

/// How long the sampler sleeps before its next tick. With
/// samples to take that is the anchored 250ms tick above; with
/// none (`--no-samples` and no timeline to feed, so only the
/// endpoints `start`/`finalize` read) there is no tick work to
/// wake for, and waking four times a second for up to 600s --
/// 2400 wakeups and session-lock rounds that only re-check the
/// generation -- was pure profiler overhead on the server being
/// profiled. Sleep toward the deadline instead, in chunks of
/// at most 5s so a recording stopped early still retires its
/// sampler thread within one chunk instead of leaving it
/// parked for the whole window; the last chunk ends exactly
/// at the deadline, so expiry finalizes on time either way.
/// `samples_on`/`timeline` never change mid-recording, so the
/// snapshot this decision rides on cannot go stale.
fn sampler_sleep_delay(elapsed: Duration, seconds: u32, need_sample: bool) -> Duration {
    if need_sample {
        return next_sampler_delay(elapsed, seconds);
    }
    Duration::from_secs(u64::from(seconds))
        .saturating_sub(elapsed)
        .min(Duration::from_secs(5))
}

/// What one sampler tick does, decided from the elapsed time
/// after its sleep. At or past the deadline the tick expires the
/// recording without sampling first: `finalize` appends the
/// closing endpoint sample itself, so a sampler read here was a
/// second `/proc` pair read moments before that endpoint — and,
/// when the sampler woke late past the window, a timeline row
/// timestamped after the recording it belongs to, followed by
/// the closing row after it again.
#[derive(Debug, PartialEq)]
enum SamplerTick {
    Sample,
    SkipSample,
    Expire,
}

/// The one expiry boundary every gate shares: the sampler's
/// tick, `take_expired_session`, and the re-checks in `start`
/// and `status` under the session lock. At the deadline the
/// window is over, never one tick of grace past it.
fn window_expired(elapsed: Duration, seconds: u32) -> bool {
    elapsed >= Duration::from_secs(u64::from(seconds))
}

fn sampler_tick(elapsed: Duration, seconds: u32, need_sample: bool) -> SamplerTick {
    if window_expired(elapsed, seconds) {
        SamplerTick::Expire
    } else if need_sample {
        SamplerTick::Sample
    } else {
        SamplerTick::SkipSample
    }
}

/// Whether a sampler sample just read belongs in the recording.
/// `sampler_tick` only gates the read's start: a read begun
/// inside the window can itself cross the deadline on the loaded
/// server being profiled, and keeping that sample put a timeline
/// row at/after the window's end, with `finalize`'s closing
/// endpoint row right behind it — the double endpoint
/// `sampler_tick` exists to prevent. The closing sample
/// supersedes it, so at/after the deadline the sampler sample
/// is dropped. Rows also stay ordered: a sample stamped before
/// the previous row is dropped, never inserted out of order.
fn keep_sampler_sample(last_at_ms: Option<u64>, sample_at_ms: u64, seconds: u32) -> bool {
    sample_at_ms < u64::from(seconds) * 1_000
        && last_at_ms.is_none_or(|last| last <= sample_at_ms)
}

/// Sample the process 4x/s until the window ends (finalizing then)
/// or the recording is stopped/replaced under us.
fn sampler(generation: u64) {
    // Counter-read buffers live for the whole recording, not one
    // tick (see `process_counters_reusing`), and start pre-sized
    // so even the first tick skips `read_to_end`'s growth steps
    // (see `STAT_BUFFER_CAPACITY`).
    let mut stat_buf = Vec::with_capacity(STAT_BUFFER_CAPACITY);
    let mut status_buf = Vec::with_capacity(STATUS_BUFFER_CAPACITY);
    loop {
        // Snapshot what this tick needs, then drop the lock: the
        // counter reads below are file IO, and holding SESSION
        // across them 4x/s would block console status/stop/start
        // (and finalize's lock) for every read.
        let (started, seconds, need_sample) = {
            let session = lock(&SESSION);
            match &*session {
                Some(session) if session.generation == generation => (
                    session.started,
                    session.seconds,
                    // `--no-samples` (and no timeline to feed) keeps
                    // only the endpoints: the initial sample from
                    // `start` and the final one `finalize` appends,
                    // so the flag actually stops the 4x/s counter
                    // reads instead of merely relabelling the
                    // summary. A timeline (every trace) still gets
                    // its rows.
                    session.samples_on || session.timeline,
                ),
                _ => return, // stopped or replaced; stop already finalized
            }
        };
        // Sleep to the next anchored tick (see
        // `next_sampler_delay`), not a fixed 250ms from now --
        // or, with no samples to take, toward the deadline in
        // bounded chunks (see `sampler_sleep_delay`).
        let delay = sampler_sleep_delay(started.elapsed(), seconds, need_sample);
        if !delay.is_zero() {
            std::thread::sleep(delay);
            // A stop may have landed during the sleep; its
            // finalize already appended the endpoint sample, so
            // do not spend a counter read on a dead recording.
            let session = lock(&SESSION);
            if !session
                .as_ref()
                .is_some_and(|s| s.generation == generation)
            {
                return;
            }
        }
        match sampler_tick(started.elapsed(), seconds, need_sample) {
            // At or past the deadline (including a sample read
            // that itself crossed it, seen on the next loop
            // turn): finalize now, with no sampler read first —
            // `finalize`'s closing sample is the one endpoint.
            SamplerTick::Expire => {
                if let Some(session) = take_session_if(generation) {
                    finalize(session);
                }
                return;
            }
            SamplerTick::SkipSample => {}
            SamplerTick::Sample => {
                let (cpu_ticks, rss_kib, threads) =
                    process_counters_reusing(&mut stat_buf, &mut status_buf);
                let sample = Sample {
                    at_ms: started.elapsed().as_millis() as u64,
                    cpu_ticks,
                    rss_kib,
                    threads,
                };
                let mut session = lock(&SESSION);
                match &mut *session {
                    Some(session) if session.generation == generation => {
                        // Only this thread pushes mid-recording and
                        // `at_ms` grows with `started`, so rows stay
                        // ordered; the guard keeps that true even if a
                        // future pusher appears, and drops a sample
                        // whose read crossed the deadline (see
                        // `keep_sampler_sample`): the next loop turn
                        // expires and `finalize`'s closing sample is
                        // the one endpoint row.
                        if keep_sampler_sample(
                            session.samples.last().map(|s| s.at_ms),
                            sample.at_ms,
                            session.seconds,
                        ) {
                            session.samples.push(sample);
                        }
                    }
                    // Stopped (or replaced) during the unlocked read:
                    // that stop's finalize appended its own endpoint
                    // sample, so discarding this one loses nothing.
                    _ => return,
                }
            }
        }
    }
}

/// What a `stop` found, decided in one critical section: checking
/// the slot and the finalizing mark separately would let an expiry
/// finalize complete (or a new recording start) between the two
/// reads and misreport which state the stop actually raced.
enum TakeOutcome {
    Taken(Session),
    Finalizing(usize),
    Idle,
}

/// Take the recording out of the slot for `finalize`, marking it
/// finalizing in the same critical section so no start can slip
/// between the take and the drain (see [`FINALIZING`]). The caller
/// finalizes a taken session immediately; `finalize`'s guard
/// clears the mark.
fn take_session() -> TakeOutcome {
    let mut session = lock(&SESSION);
    match session.take() {
        Some(taken) => {
            *lock(&FINALIZING) = Some((taken.generation, taken.kind));
            TakeOutcome::Taken(taken)
        }
        None => match *lock(&FINALIZING) {
            Some((_, finishing_kind)) => TakeOutcome::Finalizing(finishing_kind),
            None => TakeOutcome::Idle,
        },
    }
}

/// Take the recording if its window has already ended but the
/// sampler thread has not finalized it yet, marking it
/// finalizing in the same critical section as the other takes.
/// The sampler's own expiry check uses the same boundary, and
/// its generation checks make losing this race harmless: it
/// discards its in-flight sample and exits.
fn take_expired_session() -> Option<Session> {
    let mut session = lock(&SESSION);
    let expired = session
        .as_ref()
        .is_some_and(|s| window_expired(s.started.elapsed(), s.seconds));
    if !expired {
        return None;
    }
    let taken = session.take();
    if let Some(taken) = &taken {
        *lock(&FINALIZING) = Some((taken.generation, taken.kind));
    }
    taken
}

fn take_session_if(generation: u64) -> Option<Session> {
    let mut session = lock(&SESSION);
    if session
        .as_ref()
        .is_some_and(|s| s.generation == generation)
    {
        let taken = session.take();
        if let Some(taken) = &taken {
            *lock(&FINALIZING) = Some((taken.generation, taken.kind));
        }
        taken
    } else {
        None
    }
}

fn status() -> String {
    // Same expiry enforcement as `start`: a recording past its
    // window whose sampler has not run yet is finished, and
    // its summary is the answer, never "recording, 65s of 60s".
    // The expiry is re-checked under the session lock, not
    // only in `take_expired_session` before it: a status
    // descheduled between that check and this lock otherwise
    // reported the just-expired recording as still recording
    // past its window. Looping back through the take
    // finalizes it instead; each turn either finalizes a
    // recording or reaches a snapshot below, so the loop
    // cannot spin on one recording.
    loop {
        if let Some(expired) = take_expired_session() {
            return finalize(expired);
        }
        // One snapshot under the session lock (lock order SESSION
        // before FINALIZING/LAST, as everywhere here): reading the
        // three slots in separate critical sections could answer with
        // the previous summary after a new recording had already
        // started, or call a finishing recording idle. Only the
        // snapshot is taken under the lock, though: the reply is
        // formatted, and the stored summary copied into it, after
        // the lock drops, so neither the formatting allocation
        // nor a ~2400-row timeline summary's memcpy stalls the
        // sampler's push or a racing start/stop behind a status
        // reply (the `Arc` clone under the lock is a refcount
        // bump, see `LAST`). `finalize` stores `LAST` before its
        // guard clears FINALIZING, so a cleared mark always pairs
        // with the finished summary.
        let session = lock(&SESSION);
        if let Some(active) = &*session {
            // One elapsed reading decides expiry and fills the
            // line, as in `start`'s refusal.
            let elapsed = active.started.elapsed();
            if window_expired(elapsed, active.seconds) {
                drop(session);
                continue;
            }
            let (kind, seconds, sample_count) =
                (active.kind, active.seconds, active.samples.len());
            drop(session);
            return format!(
                "horizon-{}: recording, {:.1}s of {}s elapsed, {} samples",
                KINDS[kind],
                elapsed.as_secs_f64(),
                seconds,
                sample_count
            );
        }
        if let Some((_, finishing_kind)) = *lock(&FINALIZING) {
            drop(session);
            return format!(
                "horizon-{}: previous recording is finishing; \
                 'horizon-report status' again in a moment",
                KINDS[finishing_kind]
            );
        }
        let last = lock(&LAST)
            .as_ref()
            .map(|(_, summary)| Arc::clone(summary));
        drop(session);
        return match last {
            Some(summary) => summary.to_string(),
            None => "No performance report is being recorded".to_string(),
        };
    }
}

/// Where a finished recording's summary lands. The pid is part
/// of the name, not decoration: generations restart at 1 in
/// every process, so `<unix>-<gen>` alone collides when the
/// server restarts within the same second, or two servers share
/// one report dir. The pid separates live processes;
/// [`write_report`]'s create-new suffix covers a reused pid.
fn report_path(
    dir: &std::path::Path,
    kind: usize,
    unix: u64,
    pid: u32,
    generation: u64,
) -> std::path::PathBuf {
    dir.join(format!(
        "horizon-{}-{unix}-{pid}-{generation}.txt",
        KINDS[kind]
    ))
}

/// Write `body` to `path` without ever overwriting an existing
/// report: the name already carries kind, second, pid, and
/// generation, but a restart can reuse a pid within the same
/// second and reach generation 1 again, so an existing name
/// takes a numeric suffix (`-1`, `-2`, ...) instead of
/// truncating the earlier capture. A failed write removes its
/// partial file so it cannot masquerade as a finished report.
/// Syncing covers the parent directory too (on Unix): syncing
/// only the file flushes its contents, but the new name itself
/// lives in the directory, so a crash could still lose the
/// whole capture from an existing report dir while the summary
/// claimed it was safely on disk. A failed sync after a
/// complete write is not a failed write: the capture is whole
/// and readable (a report dir on a filesystem without fsync,
/// say), so it is kept and the sync error rides along for the
/// summary to warn with, instead of deleting the very report
/// the operator asked for. The two syncs are independent — a
/// filesystem may refuse one and honour the other — so a failed
/// file sync never skips the directory sync (or vice versa);
/// the first failure is the warning reported.
fn write_report(
    path: &std::path::Path,
    body: &str,
) -> Result<
    (std::path::PathBuf, Option<std::io::Error>),
    (std::path::PathBuf, std::io::Error),
> {
    write_report_syncing(path, body, |file| file.sync_all())
}

fn write_report_syncing(
    path: &std::path::Path,
    body: &str,
    mut sync: impl FnMut(&std::fs::File) -> std::io::Result<()>,
) -> Result<
    (std::path::PathBuf, Option<std::io::Error>),
    (std::path::PathBuf, std::io::Error),
> {
    use std::io::Write as _;
    for attempt in 0..=100 {
        let candidate = if attempt == 0 {
            path.to_path_buf()
        } else {
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "horizon-report".to_string());
            path.with_file_name(format!("{stem}-{attempt}.txt"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => match file.write_all(body.as_bytes()) {
                Ok(()) => {
                    // Both syncs run even if the first fails:
                    // contents and directory entry are separate
                    // durability, and either may succeed where
                    // the other is refused. Returning early on a
                    // file-sync error left the new name unsynced
                    // for no reason.
                    let file_warning = sync(&file).err();
                    let dir_warning = sync_parent_dir(&candidate, &mut sync);
                    return Ok((candidate, file_warning.or(dir_warning)));
                }
                Err(e) => {
                    drop(file);
                    let _ = std::fs::remove_file(&candidate);
                    return Err((candidate, e));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err((candidate, e)),
        }
    }
    Err((
        path.to_path_buf(),
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "report path and 100 suffixed variants already exist",
        ),
    ))
}

/// Sync the directory holding a just-written report so its new
/// name is durable, not just its contents (see [`write_report`]).
/// A bare filename's parent is the empty path, meaning the
/// working directory. Non-Unix platforms have no std route to
/// sync a directory, so there the file sync stands alone.
fn sync_parent_dir(
    candidate: &std::path::Path,
    sync: &mut dyn FnMut(&std::fs::File) -> std::io::Result<()>,
) -> Option<std::io::Error> {
    #[cfg(unix)]
    {
        let parent = candidate
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        std::fs::File::open(parent)
            .and_then(|dir| sync(&dir))
            .err()
    }
    #[cfg(not(unix))]
    {
        let _ = (candidate, sync);
        None
    }
}

/// Closing endpoint sample: the last sampler tick can be 250ms
/// stale (and with `--no-samples` there is no tick at all), so
/// the CPU delta / timeline end at the real stop moment. The
/// timestamp is taken after the counter read, as in `start` and
/// `sampler`: stamping it before the read would place the
/// endpoint counters earlier than they were measured, by however
/// long the `/proc` reads take on the loaded server being
/// profiled. A last sample already at the stop moment suppresses
/// both the endpoint and the read.
fn append_closing_sample(
    samples: &mut Vec<Sample>,
    started: Instant,
    read_counters: impl FnOnce() -> (Option<u64>, Option<u64>, Option<u64>),
) {
    let elapsed_ms = started.elapsed().as_millis() as u64;
    if samples.last().is_some_and(|s| s.at_ms >= elapsed_ms) {
        return;
    }
    let (cpu_ticks, rss_kib, threads) = read_counters();
    samples.push(Sample {
        at_ms: started.elapsed().as_millis() as u64,
        cpu_ticks,
        rss_kib,
        threads,
    });
}

/// Close a recording: spans/sampling off, summary built from the
/// real samples, written to a report file, kept for `status`, and
/// returned.
fn finalize(mut session: Session) -> String {
    // Clear the finalizing mark on every exit (including a panic
    // mid-write), but only our own generation's: the mark is what
    // keeps a new start from clearing the mob sink before the
    // drain below, and `LAST` is stored before this guard drops,
    // so `status` never sees the stale summary in between.
    struct FinalizingGuard(u64);
    impl Drop for FinalizingGuard {
        fn drop(&mut self) {
            let mut finalizing = lock(&FINALIZING);
            if finalizing.is_some_and(|(generation, _)| generation == self.0) {
                *finalizing = None;
            }
        }
    }
    let _finalizing = FinalizingGuard(session.generation);
    let kind = session.kind;
    // Switch off and drain only if no newer recording has ever
    // started: a newer `start` already turned spans/sampling on
    // for itself (inside the session lock, clearing the mob
    // sink), and an unconditional off/drain here would switch
    // them off under it and steal its sums — or, if it already
    // ended, repeat its own finalize's off harmlessly but still
    // claim ownership it no longer has. Comparing generations,
    // not the current occupant, also covers a third recording
    // occupying the slot while the second's finalize is still
    // pending. Holding the lock across the check-and-off blocks
    // a start that has not published yet until after the off,
    // so its on still lands last. The drain itself runs after
    // the lock drops: every production path into `finalize`
    // took the session through a `take_*` that set the
    // FINALIZING mark under the session lock first, and the
    // guard above clears it only after `LAST` is stored, so a
    // start landing between the disable and the drain is
    // refused by that mark — its enable (which clears the
    // sink) cannot slip in and lose either recording's sums.
    // Holding the session lock across the drain instead made
    // console status/start/stop queue behind its allocation
    // and sort, and kept `status` from reporting this
    // recording as finishing for exactly that span.
    let drain_mob_costs = {
        let _session = lock(&SESSION);
        if session.generation == LATEST_GENERATION.load(Ordering::Relaxed) {
            super::tick_profile::want_spans(super::tick_profile::SPANS_REPORT, false);
            super::tick_profile::set_global_report_sampling(false);
            true
        } else {
            false
        }
    };
    let (mob_costs, mob_superseded) = if drain_mob_costs {
        (Some(super::tick_profile::take_global_report()), false)
    } else {
        (None, true)
    };
    append_closing_sample(&mut session.samples, session.started, process_counters);
    // After the endpoint read, so the recorded duration covers
    // the moment its counters were taken, not the moment before
    // the read began.
    let elapsed = session.started.elapsed().as_secs_f64();
    // Sized once, before the first byte (see `summary_capacity`):
    // header, process line, mob rows, timeline rows, and the
    // `wrote ...` tail all land in this one allocation.
    let mut out = String::with_capacity(summary_capacity(
        mob_costs.as_ref().map_or(0, |costs| costs.len()),
        if session.timeline {
            session.samples.len()
        } else {
            0
        },
    ));
    // Rows below format straight into `out` (timeline rows via
    // `write_timeline_row`, without even a `write!`):
    // `push_str(&format!(...))` allocated a throwaway `String`
    // per mob/timeline row on top of the buffer being built.
    use std::fmt::Write as _;
    let _ = write!(
        out,
        "horizon-{}: recorded {elapsed:.1}s of {}s, {} samples (samples {}, timeline {})",
        KINDS[kind],
        session.seconds,
        session.samples.len(),
        if session.samples_on { "on" } else { "off" },
        if session.timeline { "on" } else { "off" },
    );
    out.push('\n');
    write_process_summary(&mut out, &session.samples);
    if let Some(costs) = &mob_costs {
        let _ = write!(
            out,
            "\nmob costs (sampled 1/{} ticks, sampler overhead {:.0} ns/mob):",
            super::tick_profile::SAMPLE_EVERY,
            super::tick_profile::sample_cost_nanos()
        );
        if costs.is_empty() {
            out.push_str("\nno mob ticks sampled");
        }
        for c in costs {
            let _ = write!(
                out,
                "\n{} {} {:.3} ms over {} mob ticks",
                c.dimension,
                c.kind,
                c.nanos as f64 / 1_000_000.0,
                c.mob_ticks
            );
        }
    }
    if mob_superseded {
        out.push_str(
            "\nmob costs unavailable: a newer recording superseded this one",
        );
    }
    if session.timeline {
        out.push_str("\ntimeline (ms cpu_ticks rss_kib threads):");
        for s in &session.samples {
            write_timeline_row(&mut out, s);
        }
    }
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = std::env::var_os("HORIZON_REPORT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let path = report_path(&dir, kind, unix, std::process::id(), session.generation);
    // A configured report dir that does not exist yet is the
    // operator's intent, not a write failure: create it (the
    // working-directory default already exists, so this is a
    // no-op there). A creation error still surfaces through the
    // write below, naming the path that could not be written.
    let _ = std::fs::create_dir_all(&dir);
    // The file body is the summary plus one newline; pushing it
    // onto `out` for the write and popping it after avoids
    // `format!("{out}\n")` copying the whole summary (a 600s
    // timeline makes that ~2400 rows) for a single byte. The
    // returned/stored summary keeps no trailing newline, as
    // before.
    out.push('\n');
    let written = write_report(&path, &out);
    out.pop();
    match written {
        Ok((written, None)) => {
            let _ = write!(out, "\nwrote {}", written.display());
        }
        Ok((written, Some(e))) => {
            let _ = write!(
                out,
                "\nwrote {} (could not sync it to disk: {e})",
                written.display()
            );
        }
        Err((failed, e)) => {
            let _ = write!(out, "\ncould not write {}: {e}", failed.display());
        }
    }
    {
        let mut last = lock(&LAST);
        if last
            .as_ref()
            .is_none_or(|(generation, _)| *generation < session.generation)
        {
            *last = Some((session.generation, Arc::from(out.as_str())));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_routes_both_words() {
        assert_eq!(
            parse_console_command("horizon-report", "30 --no-samples"),
            Some(Ok(ConsoleCommand::Report(report::Command::Record {
                seconds: 30,
                samples: false,
                timeline: false,
            })))
        );
        assert_eq!(
            parse_console_command("horizon-trace", "45"),
            Some(Ok(ConsoleCommand::Trace(report::Command::Record {
                seconds: 45,
                samples: false,
                timeline: true,
            })))
        );
        // Both words' `stop` parse; they stop the one recording.
        assert_eq!(
            parse_console_command("horizon-report", "stop"),
            Some(Ok(ConsoleCommand::Report(report::Command::Stop)))
        );
        assert_eq!(
            parse_console_command("horizon-trace", "stop"),
            Some(Ok(ConsoleCommand::Trace(report::Command::Stop)))
        );
        // Only `horizon-report` takes `status` (Horizon's
        // `parse_trace` rejects it): the trace word gets its
        // usage line, never a status of its own.
        assert_eq!(
            parse_console_command("horizon-report", "STATUS"),
            Some(Ok(ConsoleCommand::Report(report::Command::Status)))
        );
        assert_eq!(
            execute_console_command("horizon-trace", "status"),
            Some(
                "horizon-trace [SECONDS | stop]: 1 to 600 seconds, 30 by default"
                    .to_string()
            )
        );
    }

    #[test]
    fn foreign_and_malformed_split_is_exact() {
        // Exactly what `execute` in `src/main.rs` holds: lowercased
        // cmd, case-preserved args, BOM/one slash already stripped.
        // A slash-carrying cmd (`//horizon-report` at the router)
        // stays foreign; no second normalization claims it.
        for cmd in ["stop", "horizon-reports", "/horizon-report", "", "\u{feff}horizon-report"] {
            assert_eq!(parse_console_command(cmd, "30"), None, "{cmd:?}");
            assert_eq!(execute_console_command(cmd, "30"), None, "{cmd:?}");
        }
        assert_eq!(
            parse_console_command("horizon-report", "30 --NO-SAMPLES --profile"),
            Some(Ok(ConsoleCommand::Report(report::Command::Record {
                seconds: 30,
                samples: false,
                timeline: false,
            })))
        );
        // Argument lowercasing is whole-string and conditional
        // now (no per-token `String` when the line is already
        // lowercase): both paths must hand the parser identical
        // tokens, across tabs and runs of spaces, and a
        // non-ASCII byte in a flag stays untouched (still
        // malformed) on either path.
        for args in [
            "30\t--no-samples   --timeline",
            "30\t--No-Samples   --TIMELINE",
        ] {
            assert_eq!(
                parse_console_command("horizon-report", args),
                Some(Ok(ConsoleCommand::Report(report::Command::Record {
                    seconds: 30,
                    samples: false,
                    timeline: true,
                }))),
                "{args:?}"
            );
        }
        for args in ["30 --no-samples\u{e9}", "30 --NO-SAMPLES\u{e9}"] {
            assert!(
                matches!(
                    parse_console_command("horizon-report", args),
                    Some(Err(_))
                ),
                "{args:?}"
            );
        }
        // Tokens sit in an 8-slot stack buffer now, spilling to
        // a `Vec` past it (repeated flags are accepted words,
        // so a long line can still be valid): exactly at the
        // buffer, one past it, and well past it must all parse
        // as the collected tokens did, and a malformed word
        // beyond the buffer must still reject the line rather
        // than be truncated away into an accepted recording.
        let record = Some(Ok(ConsoleCommand::Report(report::Command::Record {
            seconds: 30,
            samples: true,
            timeline: true,
        })));
        assert_eq!(
            parse_console_command(
                "horizon-report",
                "30 --timeline --timeline --timeline --timeline \
                 --timeline --timeline --timeline"
            ),
            record
        );
        assert_eq!(
            parse_console_command(
                "horizon-report",
                "30 --timeline --timeline --timeline --timeline \
                 --timeline --timeline --timeline --timeline"
            ),
            record
        );
        assert!(matches!(
            parse_console_command(
                "horizon-report",
                "30 --timeline --timeline --timeline --timeline \
                 --timeline --timeline --timeline --bogus"
            ),
            Some(Err(_))
        ));
        assert!(matches!(
            parse_console_command("horizon-trace", "45 45 45 45 45 45 45 45 45"),
            Some(Err(_))
        ));
        // Malformed ours yields Horizon's own line, never
        // fall-through; the bound it names is `report::MAX_SECONDS`.
        assert_eq!(report::MAX_SECONDS, 600);
        assert_eq!(
            execute_console_command("horizon-report", "0"),
            Some(
                "horizon-report [SECONDS | stop | status] [--no-samples] [--timeline]: \
                 1 to 600 seconds, 60 by default"
                    .to_string()
            )
        );
        assert_eq!(
            execute_console_command("horizon-trace", "status --timeline"),
            Some(
                "horizon-trace [SECONDS | stop]: 1 to 600 seconds, 30 by default"
                    .to_string()
            )
        );
        // Help entries name their own command and every accepted
        // report flag, so spliced help cannot drift from the
        // parser; the trace entry offers no `status`.
        assert!(CONSOLE_ENTRIES[0].2.contains("[--profile]"));
        assert!(!CONSOLE_ENTRIES[1].2.contains("status"));
        for (name, _, usage) in CONSOLE_ENTRIES {
            assert!(usage.starts_with(&format!("/{name}")), "{usage}");
            assert!(parse_console_command(name, "").is_some(), "{name}");
        }
    }

    #[test]
    fn report_path_never_collides_across_restarts() {
        let dir = std::path::Path::new("reports");
        // Same second, same first generation, different process
        // (a restart, or a second server sharing the dir): the
        // paths must differ or the later write overwrites the
        // earlier report.
        assert_ne!(
            report_path(dir, 0, 1_700_000_000, 111, 1),
            report_path(dir, 0, 1_700_000_000, 222, 1)
        );
        assert_ne!(
            report_path(dir, 0, 1_700_000_000, 111, 1),
            report_path(dir, 1, 1_700_000_000, 111, 1)
        );
        assert_eq!(
            report_path(dir, 1, 1_700_000_000, 111, 3),
            dir.join("horizon-trace-1700000000-111-3.txt")
        );
    }

    #[test]
    fn partial_process_counters_are_omitted_not_zero_filled() {
        let sample = |cpu_ticks, rss_kib, threads| Sample {
            at_ms: 0,
            cpu_ticks,
            rss_kib,
            threads,
        };
        // RSS missing (e.g. a platform exposing stat but no
        // VmRSS): CPU and threads still report, no fabricated
        // "peak RSS 0 KiB" joins them.
        assert_eq!(
            process_summary(&[
                sample(Some(10), None, Some(2)),
                sample(Some(25), None, Some(4)),
            ]),
            "process: cpu +15 ticks, threads 2-4"
        );
        // Only RSS exposed: no invented CPU delta or thread range.
        assert_eq!(
            process_summary(&[sample(None, Some(512), None)]),
            "process: peak RSS 512 KiB"
        );
        // Nothing exposed is the unavailable line, and a real
        // zero stays distinguishable from a missing counter.
        assert_eq!(
            process_summary(&[sample(None, None, None)]),
            "process counters unavailable on this platform (no /proc)"
        );
        // The direct digit writer behind the timeline rows
        // (no `write!`/`Display` per counter now) keeps a real
        // zero, a missing counter, and the widest value exact.
        let mut counter = String::new();
        write_counter(&mut counter, Some(0));
        write_counter(&mut counter, None);
        write_counter(&mut counter, Some(u64::MAX));
        assert_eq!(counter, "0-18446744073709551615");
        // A transiently missing endpoint CPU reading does not
        // drop the delta: it spans the readings that exist.
        assert_eq!(
            process_summary(&[
                sample(None, None, None),
                sample(Some(10), None, None),
                sample(Some(25), None, None),
                sample(None, None, None),
            ]),
            "process: cpu +15 ticks"
        );
        // A lone CPU reading is no delta, never a fabricated +0.
        assert_eq!(
            process_summary(&[sample(None, None, None), sample(Some(10), None, None)]),
            "process counters unavailable on this platform (no /proc)"
        );
        // The aggregates are gathered in one pass now; pin that
        // interleaved missing counters still pick each value
        // from the samples that carry it: CPU delta spans the
        // first/last CPU readings (10 -> 40, not the RSS-only
        // rows between), RSS is the peak wherever it appeared,
        // and the thread range spans min/max from different
        // rows. A pass that reset or short-circuited on a
        // missing field would change this line.
        assert_eq!(
            process_summary(&[
                sample(Some(10), Some(900), Some(8)),
                sample(None, Some(512), None),
                sample(Some(25), None, Some(3)),
                sample(None, None, Some(12)),
                sample(Some(40), Some(700), None),
            ]),
            "process: cpu +30 ticks, peak RSS 900 KiB, threads 3-12"
        );
        // A CPU counter that goes backwards (tick wrap/reset)
        // saturates at +0 rather than underflowing, and a lone
        // CPU reading beside real RSS/threads adds no CPU part.
        assert_eq!(
            process_summary(&[
                sample(Some(40), None, None),
                sample(Some(10), None, None),
            ]),
            "process: cpu +0 ticks"
        );
        assert_eq!(
            process_summary(&[
                sample(Some(10), Some(512), Some(2)),
                sample(None, Some(256), Some(5)),
            ]),
            "process: peak RSS 512 KiB, threads 2-5"
        );
    }

    #[test]
    fn stat_counters_parse_without_collecting_every_field() {
        // comm may contain spaces and `)`; the fields start after
        // the last `)`: state(3) then ten fields, utime(14)=100,
        // stime(15)=23, four fields, num_threads(20)=7.
        let stat = b"123 (my) weird proc) S 1 2 3 4 5 6 7 8 9 10 100 23 0 0 0 0 7 0";
        assert_eq!(parse_stat_counters(stat), (Some(123), Some(7)));
        // A malformed utime drops only the CPU sum; the thread
        // count behind it still parses (independently optional).
        let stat = b"123 (proc) S 1 2 3 4 5 6 7 8 9 10 x 23 0 0 0 0 7 0";
        assert_eq!(parse_stat_counters(stat), (None, Some(7)));
        // Truncated / absent stat bytes are no counters, not zeros.
        assert_eq!(parse_stat_counters(b"123 (proc) S 1 2"), (None, None));
        assert_eq!(parse_stat_counters(b""), (None, None));
        // The CPU sum is checked: wrapping would fabricate a
        // small tick count out of a huge one.
        let stat = format!(
            "123 (proc) S 1 2 3 4 5 6 7 8 9 10 {} 1 0 0 0 0 7 0",
            u64::MAX
        );
        assert_eq!(parse_stat_counters(stat.as_bytes()), (None, Some(7)));
        // The byte-wise field parser itself: a real zero and
        // leading zeros parse as the generic parser had them,
        // while an empty field is no reading (never a
        // fabricated zero), a sign or non-digit is malformed
        // for a kernel counter field, and one past `u64::MAX`
        // overflows to no reading instead of wrapping.
        assert_eq!(parse_u64_field(b"0"), Some(0));
        assert_eq!(parse_u64_field(b"00123"), Some(123));
        assert_eq!(parse_u64_field(b""), None);
        assert_eq!(parse_u64_field(b"+123"), None);
        assert_eq!(parse_u64_field(b"-1"), None);
        assert_eq!(parse_u64_field(b"12a"), None);
        assert_eq!(
            parse_u64_field(u64::MAX.to_string().as_bytes()),
            Some(u64::MAX)
        );
        assert_eq!(parse_u64_field(b"18446744073709551616"), None);
    }

    #[test]
    fn non_utf8_process_name_does_not_drop_process_counters() {
        // Both /proc files carry the process name, and a name
        // need not be UTF-8 (a non-UTF-8 binary name, or comm's
        // 15-byte truncation splitting a multibyte character).
        // Reading either file as text fails on the name and used
        // to drop every counter behind it, reporting a working
        // /proc as unavailable; the numeric fields are ASCII and
        // must still parse.
        let stat: &[u8] = b"123 (vel\xffrs) S 1 2 3 4 5 6 7 8 9 10 100 23 0 0 0 0 7 0";
        let status: &[u8] = b"Name:\tvel\xffrs\nVmRSS:\t  512 kB\nThreads:\t7\n";
        assert_eq!(
            process_counters_from(stat, status),
            (Some(123), Some(512), Some(7))
        );
        // Still independently optional: no VmRSS line is no RSS,
        // never a fabricated zero, and the rest still parse.
        assert_eq!(
            process_counters_from(stat, b"Name:\tvel\xffrs\n"),
            (Some(123), None, Some(7))
        );
        assert_eq!(process_counters_from(b"", b""), (None, None, None));
    }

    #[test]
    fn reused_counter_buffers_never_resurrect_stale_readings() {
        // The sampler reuses its two `/proc` buffers across ticks
        // instead of allocating fresh ones four times a second.
        // Reuse must never leak the previous tick's bytes into
        // the next reading: a shorter later file, a file that
        // lost its VmRSS line, and a vanished file all report
        // only what they actually contain now.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "velors-dedicated-buffers-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let stat_path = dir.join("stat");
        let status_path = dir.join("status");
        std::fs::write(
            &stat_path,
            "123 (proc) S 1 2 3 4 5 6 7 8 9 10 100 23 0 0 0 0 7 0",
        )
        .unwrap();
        std::fs::write(&status_path, "Name:\tproc\nVmRSS:\t  512 kB\n").unwrap();
        // Buffers start full of longer garbage: the first read
        // must replace it, not append behind it.
        let mut stat_buf = vec![b'x'; 4096];
        let mut status_buf = vec![b'y'; 4096];
        assert_eq!(
            process_counters_from_paths(
                &stat_path,
                &status_path,
                &mut stat_buf,
                &mut status_buf
            ),
            (Some(123), Some(512), Some(7))
        );
        // Same buffers, shorter files, VmRSS gone: the old RSS
        // and thread count must not survive into this reading.
        std::fs::write(
            &stat_path,
            "123 (proc) S 1 2 3 4 5 6 7 8 9 10 10 5 0 0 0 0 3 0",
        )
        .unwrap();
        std::fs::write(&status_path, "Name:\tproc\n").unwrap();
        assert_eq!(
            process_counters_from_paths(
                &stat_path,
                &status_path,
                &mut stat_buf,
                &mut status_buf
            ),
            (Some(15), None, Some(3))
        );
        // A vanished stat file is no CPU/thread reading (never
        // the stale buffer), while the status counters beside
        // it still parse independently.
        std::fs::write(&status_path, "Name:\tproc\nVmRSS:\t  256 kB\n").unwrap();
        assert_eq!(
            process_counters_from_paths(
                &dir.join("missing-stat"),
                &status_path,
                &mut stat_buf,
                &mut status_buf
            ),
            (None, Some(256), None)
        );
        assert!(stat_buf.is_empty());
        // The endpoint reads and the sampler's first tick start
        // from pre-sized buffers instead of empty ones, whose
        // `read_to_end` growth (a 32-byte first read, then
        // doubling) reallocated ten times per counter pair: a
        // typical stat/status pair now reads whole without
        // either buffer growing.
        std::fs::write(
            &stat_path,
            "123 (proc) S 1 2 3 4 5 6 7 8 9 10 100 23 0 0 0 0 7 0",
        )
        .unwrap();
        let mut stat_buf = Vec::with_capacity(STAT_BUFFER_CAPACITY);
        let mut status_buf = Vec::with_capacity(STATUS_BUFFER_CAPACITY);
        let (stat_capacity, status_capacity) = (stat_buf.capacity(), status_buf.capacity());
        assert_eq!(
            process_counters_from_paths(
                &stat_path,
                &status_path,
                &mut stat_buf,
                &mut status_buf
            ),
            (Some(123), Some(256), Some(7))
        );
        assert_eq!(stat_buf.capacity(), stat_capacity);
        assert_eq!(status_buf.capacity(), status_capacity);
        // The capacities are hints, not limits: a file larger
        // than the hint still reads whole, growing as before,
        // never truncated to the pre-sized buffer.
        std::fs::write(&status_path, vec![b'x'; STATUS_BUFFER_CAPACITY + 1]).unwrap();
        read_into(&status_path, &mut status_buf);
        assert_eq!(status_buf.len(), STATUS_BUFFER_CAPACITY + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_report_never_overwrites_an_existing_capture() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "velors-dedicated-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = report_path(&dir, 0, 1_700_000_000, 111, 1);
        let (first, _) = write_report(&path, "first\n").unwrap();
        assert_eq!(first, path);
        // Same name again (pid reused by a same-second restart):
        // the second capture lands beside the first, intact.
        let (second, _) = write_report(&path, "second\n").unwrap();
        assert_ne!(second, first);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "first\n");
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "second\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_report_keeps_a_complete_capture_when_sync_fails() {
        // A report dir whose filesystem cannot fsync (FUSE, some
        // network mounts): the write itself completed, so the
        // capture must survive with the sync error reported for
        // the summary's warning — deleting it would destroy the
        // only copy over a durability flush, and answering
        // "could not write" would deny a report that is sitting
        // there complete.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "velors-dedicated-sync-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = report_path(&dir, 0, 1_700_000_000, 111, 1);
        let (written, sync_error) = write_report_syncing(&path, "capture\n", |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "fsync unsupported",
            ))
        })
        .unwrap();
        assert_eq!(written, path);
        assert_eq!(
            sync_error.map(|e| e.kind()),
            Some(std::io::ErrorKind::Unsupported)
        );
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "capture\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_report_syncs_the_parent_directory_too() {
        // Syncing only the file flushes its contents; the new
        // name lives in the parent directory, so without a
        // second sync a crash can lose the whole capture while
        // the summary reported no sync warning. The injected
        // sync succeeds for the file and fails for the
        // directory: the capture is kept, the failure is the
        // warning, and both syncs must actually have run.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "velors-dedicated-dir-sync-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = report_path(&dir, 0, 1_700_000_000, 111, 1);
        let mut syncs = 0;
        let (written, sync_error) = write_report_syncing(&path, "capture\n", |_| {
            syncs += 1;
            if syncs == 1 {
                Ok(())
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "directory fsync unsupported",
                ))
            }
        })
        .unwrap();
        assert_eq!(syncs, 2);
        assert_eq!(written, path);
        assert_eq!(
            sync_error.map(|e| e.kind()),
            Some(std::io::ErrorKind::Unsupported)
        );
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "capture\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn write_report_syncs_the_directory_even_when_the_file_sync_fails() {
        // Contents and directory entry are independent
        // durability: a filesystem that refuses the file sync
        // may still honour the directory one, so the early
        // return on a file-sync error must not skip it — that
        // left the new report's name unsynced (a crash could
        // lose the whole capture) even though the sync that
        // protects the name was never attempted. Both syncs
        // run, the capture is kept, and the first failure is
        // the warning.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "velors-dedicated-both-sync-test-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = report_path(&dir, 0, 1_700_000_000, 111, 1);
        let mut syncs = 0;
        let (written, sync_error) = write_report_syncing(&path, "capture\n", |_| {
            syncs += 1;
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "fsync unsupported",
            ))
        })
        .unwrap();
        assert_eq!(syncs, 2);
        assert_eq!(written, path);
        assert_eq!(
            sync_error.map(|e| e.kind()),
            Some(std::io::ErrorKind::Unsupported)
        );
        assert_eq!(std::fs::read_to_string(&written).unwrap(), "capture\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn initial_sample_is_timestamped_after_its_counter_read() {
        // The initial read now runs before the session lock in
        // `start` instead of under it, but the window still
        // starts before the read: a read that itself takes 5ms
        // cannot produce an initial row stamped at 0ms, which
        // would place those counters before they were measured
        // (and ahead of the window they open).
        let (started, sample) = initial_sample(|| {
            std::thread::sleep(Duration::from_millis(5));
            (Some(10), Some(512), Some(2))
        });
        assert!(sample.at_ms >= 5, "{}", sample.at_ms);
        assert!(started.elapsed() >= Duration::from_millis(5));
        assert_eq!(sample.cpu_ticks, Some(10));
        assert_eq!(sample.rss_kib, Some(512));
        assert_eq!(sample.threads, Some(2));
    }

    #[test]
    fn closing_sample_is_timestamped_after_its_counter_read() {
        // A last sample already at the stop moment suppresses
        // the endpoint and its counter read entirely.
        let mut samples = vec![Sample {
            at_ms: u64::MAX,
            cpu_ticks: Some(1),
            rss_kib: None,
            threads: None,
        }];
        append_closing_sample(&mut samples, Instant::now(), || {
            panic!("counters must not be read for a suppressed endpoint")
        });
        assert_eq!(samples.len(), 1);
        // Otherwise the endpoint carries the read counters and a
        // timestamp from after the read: a read that itself takes
        // 5ms cannot produce a row stamped at 0ms, which would
        // place those counters before they were measured.
        let mut samples = Vec::new();
        append_closing_sample(&mut samples, Instant::now(), || {
            std::thread::sleep(Duration::from_millis(5));
            (Some(10), Some(512), Some(2))
        });
        assert_eq!(samples.len(), 1);
        assert!(samples[0].at_ms >= 5, "{}", samples[0].at_ms);
        assert_eq!(samples[0].cpu_ticks, Some(10));
        assert_eq!(samples[0].rss_kib, Some(512));
        assert_eq!(samples[0].threads, Some(2));
    }

    #[test]
    fn sampler_schedule_is_anchored_not_drifting() {
        // Ticks land on 250ms multiples of the recording start:
        // time already spent in earlier ticks' counter reads
        // shortens the next sleep instead of accumulating, so a
        // long recording's expiry is not late by the sum of its
        // reads (a fixed 250ms sleep per tick would be).
        assert_eq!(
            next_sampler_delay(Duration::ZERO, 60),
            Duration::from_millis(250)
        );
        assert_eq!(
            next_sampler_delay(Duration::from_millis(260), 60),
            Duration::from_millis(240)
        );
        // An overrun past several ticks skips the missed ones
        // instead of burst-sampling to catch up.
        assert_eq!(
            next_sampler_delay(Duration::from_millis(600), 60),
            Duration::from_millis(150)
        );
        // The last sleep ends at the expiry deadline, and at or
        // past it there is no sleep left: finalize immediately.
        assert_eq!(
            next_sampler_delay(Duration::from_millis(999), 1),
            Duration::from_millis(1)
        );
        assert_eq!(next_sampler_delay(Duration::from_secs(1), 1), Duration::ZERO);
        assert_eq!(
            next_sampler_delay(Duration::from_millis(1_500), 1),
            Duration::ZERO
        );
    }

    #[test]
    fn sampler_without_samples_sleeps_toward_the_deadline() {
        // `--no-samples` without a timeline takes no tick
        // samples, so the sampler must not wake every 250ms
        // just to re-check its generation: a 600s recording
        // slept in 5s chunks (at most 120 wakeups, not 2400),
        // which is profiler overhead removed from the server
        // being profiled. The chunk cap also bounds how long
        // a stopped recording's sampler thread lingers.
        assert_eq!(
            sampler_sleep_delay(Duration::ZERO, 600, false),
            Duration::from_secs(5)
        );
        assert_eq!(
            sampler_sleep_delay(Duration::from_millis(260), 60, false),
            Duration::from_secs(5)
        );
        // Near the end the sleep shrinks to land exactly on
        // the deadline, so expiry still finalizes on time;
        // at or past it there is no sleep left.
        assert_eq!(
            sampler_sleep_delay(Duration::from_secs(58), 60, false),
            Duration::from_secs(2)
        );
        assert_eq!(
            sampler_sleep_delay(Duration::from_millis(599_800), 600, false),
            Duration::from_millis(200)
        );
        assert_eq!(
            sampler_sleep_delay(Duration::from_secs(600), 600, false),
            Duration::ZERO
        );
        assert_eq!(
            sampler_sleep_delay(Duration::from_secs(601), 600, false),
            Duration::ZERO
        );
        // With samples to take the anchored 250ms tick is
        // unchanged, at the start and mid-window alike.
        assert_eq!(
            sampler_sleep_delay(Duration::ZERO, 600, true),
            Duration::from_millis(250)
        );
        assert_eq!(
            sampler_sleep_delay(Duration::from_millis(260), 60, true),
            Duration::from_millis(240)
        );
    }

    #[test]
    fn sampler_never_samples_at_or_past_the_deadline() {
        // Inside the window the tick follows `need_sample`
        // (`--no-samples` without a timeline skips the read).
        assert_eq!(
            sampler_tick(Duration::from_millis(999), 1, true),
            SamplerTick::Sample
        );
        assert_eq!(
            sampler_tick(Duration::from_millis(999), 1, false),
            SamplerTick::SkipSample
        );
        // At the deadline, and past it when the sampler woke
        // late, the tick expires instead of sampling: the old
        // order read the counters and pushed a row at/after the
        // window's end, then `finalize` read them again for its
        // closing endpoint row right behind it.
        assert_eq!(
            sampler_tick(Duration::from_secs(1), 1, true),
            SamplerTick::Expire
        );
        assert_eq!(
            sampler_tick(Duration::from_millis(1_500), 1, true),
            SamplerTick::Expire
        );
        assert_eq!(
            sampler_tick(Duration::from_secs(1), 1, false),
            SamplerTick::Expire
        );
        // A zero-length window is already expired at its start.
        assert_eq!(sampler_tick(Duration::ZERO, 0, true), SamplerTick::Expire);
    }

    #[test]
    fn expiry_boundary_is_shared_by_every_gate() {
        // The sampler tick, the expired take, and the
        // under-lock re-checks in `start`/`status` all decide
        // expiry through this one boundary: inside the window
        // is recording, at the deadline it is over. A gate
        // that used a later boundary would refuse a start (or
        // report "recording" past the window) for a recording
        // the sampler already considers expired, which is the
        // descheduled-between-locks race the re-checks close.
        assert!(!window_expired(Duration::ZERO, 1));
        assert!(!window_expired(Duration::from_millis(999), 1));
        assert!(window_expired(Duration::from_secs(1), 1));
        assert!(window_expired(Duration::from_millis(1_500), 1));
        // A zero-length window is expired at its start, and
        // the longest window keeps the same edge.
        assert!(window_expired(Duration::ZERO, 0));
        assert!(!window_expired(Duration::from_millis(599_999), 600));
        assert!(window_expired(Duration::from_secs(600), 600));
        // The sampler tick agrees at the same instants.
        assert_eq!(
            sampler_tick(Duration::from_millis(999), 1, true),
            SamplerTick::Sample
        );
        assert_eq!(
            sampler_tick(Duration::from_secs(1), 1, true),
            SamplerTick::Expire
        );
    }

    #[test]
    fn sampler_sample_whose_read_crossed_the_deadline_is_not_kept() {
        // `sampler_tick` gates the read's start, not its end: a
        // read begun at 999ms of a 1s window can finish past the
        // deadline, and the old push kept it — a timeline row
        // at/after the window's end, followed by `finalize`'s
        // closing endpoint row. Inside the window the sample is
        // kept; at or past the deadline it is dropped and the
        // closing sample is the one endpoint.
        assert!(keep_sampler_sample(Some(750), 999, 1));
        assert!(!keep_sampler_sample(Some(750), 1_000, 1));
        assert!(!keep_sampler_sample(Some(750), 1_500, 1));
        // No previous row, and a zero-length window, at the edges.
        assert!(keep_sampler_sample(None, 0, 1));
        assert!(!keep_sampler_sample(None, 0, 0));
        // Ordering is still guarded: an equal stamp keeps, an
        // earlier stamp never lands behind the previous row.
        assert!(keep_sampler_sample(Some(500), 500, 60));
        assert!(!keep_sampler_sample(Some(500), 499, 60));
    }

    #[test]
    fn sample_capacity_covers_the_recording_without_growth_under_the_lock() {
        // The sample vector is reserved once in `start`, before
        // the session lock: starting from `vec![initial]` made
        // the sampler's pushes reallocate and copy the samples
        // so far under that lock, eleven times over a 600s
        // recording, ending with capacity for ~4096 samples
        // where ~2401 ever land. The reservation covers the
        // initial sample, every anchored 250ms tick inside the
        // window, and the closing sample, plus one spare.
        assert_eq!(sample_capacity(600, true, false), 2_402);
        // A timeline feeds its rows even with `--no-samples`,
        // so it reserves the same window-sized buffer.
        assert_eq!(sample_capacity(600, false, true), 2_402);
        // Endpoints only: no window-sized buffer is reserved
        // for a recording that will never fill it.
        assert_eq!(sample_capacity(600, false, false), 2);
        assert_eq!(sample_capacity(1, true, false), 6);
        assert_eq!(sample_capacity(0, true, false), 2);
        // Capacity is a hint capped at the parser's maximum
        // window: a huge `seconds` must not demand a huge
        // upfront allocation for a recording the parser would
        // never accept.
        assert_eq!(sample_capacity(u32::MAX, true, false), 2_402);
        // A whole 600s recording's pushes — initial, the 2399
        // ticks strictly inside the window, closing — never
        // grow the reserved buffer, so no sampler push
        // reallocates under the session lock.
        let mut samples: Vec<Sample> =
            Vec::with_capacity(sample_capacity(600, true, false));
        let capacity = samples.capacity();
        let buffer = samples.as_ptr();
        for tick in 0..2_401u64 {
            samples.push(Sample {
                at_ms: tick * 250,
                cpu_ticks: Some(tick),
                rss_kib: None,
                threads: Some(1),
            });
        }
        assert_eq!(samples.len(), 2_401);
        assert_eq!(samples.capacity(), capacity);
        assert_eq!(samples.as_ptr(), buffer);
        // The endpoints-only reservation likewise holds both
        // endpoint samples without growing.
        let mut endpoints: Vec<Sample> =
            Vec::with_capacity(sample_capacity(600, false, false));
        let capacity = endpoints.capacity();
        for at_ms in [0, 600_000] {
            endpoints.push(Sample {
                at_ms,
                cpu_ticks: None,
                rss_kib: None,
                threads: None,
            });
        }
        assert_eq!(endpoints.capacity(), capacity);
    }

    #[test]
    fn one_recording_lifecycle_writes_a_real_report() {
        // One lifecycle test: the recording is process-global and
        // shared by both words. Reports land in the test cwd (or
        // $HORIZON_REPORT_DIR) and are removed via the reply path.
        let started = execute_console_command("horizon-trace", "600").unwrap();
        assert!(started.contains("recording for 600s"), "{started}");
        // Horizon: one recording — the other word cannot start a
        // second, and `horizon-report status` sees the trace.
        let again = execute_console_command("horizon-report", "10").unwrap();
        assert!(
            again.contains("A performance report is already being recorded"),
            "{again}"
        );
        assert!(again.contains("horizon-trace"), "{again}");
        let status = execute_console_command("horizon-report", "status").unwrap();
        assert!(status.contains("horizon-trace: recording"), "{status}");
        std::thread::sleep(Duration::from_millis(300));
        // Either word's `stop` stops the one recording; mob costs
        // are drained for a trace too (Horizon always records
        // them; `--no-samples`/trace only drops stack samples).
        let stopped = execute_console_command("horizon-report", "stop").unwrap();
        assert!(stopped.contains("horizon-trace: recorded"), "{stopped}");
        assert!(stopped.contains("mob costs"), "{stopped}");
        assert!(stopped.contains("wrote "), "{stopped}");
        let path = stopped.rsplit("wrote ").next().unwrap().trim();
        let body = std::fs::read_to_string(path).unwrap();
        assert!(body.contains("timeline (ms cpu_ticks rss_kib threads):"), "{body}");
        // The file body is the summary plus exactly one trailing
        // newline (pushed for the write, popped after, instead
        // of copying the whole summary to append it): no missing
        // newline, no doubled one, and the reply/`status`
        // summary itself carries none.
        assert!(body.ends_with('\n') && !body.ends_with("\n\n"), "{body:?}");
        assert!(!stopped.ends_with('\n'), "{stopped:?}");
        let _ = std::fs::remove_file(path);
        let idle = execute_console_command("horizon-trace", "stop").unwrap();
        assert_eq!(idle, "No performance report is being recorded");
        // The finished summary survives for `horizon-report
        // status`, with the report path the stop reply named —
        // an expired recording's only retrieval route.
        let last = execute_console_command("horizon-report", "status").unwrap();
        assert!(last.contains("recorded"), "{last}");
        assert!(last.contains("wrote "), "{last}");
        // The stored summary is handed back byte for byte (it
        // is shared through an `Arc` now and copied into the
        // reply after the locks drop, never re-rendered).
        assert_eq!(last, stopped);

        // While a taken recording is still finalizing (the sampler
        // thread expiring one while the console stays live), a new
        // start is refused instead of clearing the mob sink under
        // it, and `status` says so instead of repeating the stale
        // summary above. Folded into this test: the recording is
        // process-global, so no parallel test may start one.
        *lock(&FINALIZING) = Some((u64::MAX, 0));
        let refused = execute_console_command("horizon-report", "10").unwrap();
        assert!(refused.contains("still finishing"), "{refused}");
        let finishing = execute_console_command("horizon-report", "status").unwrap();
        assert!(finishing.contains("is finishing"), "{finishing}");
        // A `stop` racing that finalize likewise reports the
        // finishing recording, never the idle line.
        let stop = execute_console_command("horizon-trace", "stop").unwrap();
        assert!(stop.contains("is finishing"), "{stop}");
        assert_ne!(stop, "No performance report is being recorded");
        *lock(&FINALIZING) = None;

        // `--no-samples` without a timeline retains the initial
        // and closing process samples only, however many sampler
        // ticks pass in between; mob costs still drain.
        let generation_before = LATEST_GENERATION.load(Ordering::Relaxed);
        let started = execute_console_command("horizon-report", "600 --no-samples").unwrap();
        assert_eq!(
            LATEST_GENERATION.load(Ordering::Relaxed),
            generation_before + 1
        );
        assert!(started.contains("samples off"), "{started}");
        std::thread::sleep(Duration::from_millis(600));
        let stopped = execute_console_command("horizon-report", "stop").unwrap();
        assert!(stopped.contains("2 samples (samples off"), "{stopped}");
        assert!(stopped.contains("mob costs"), "{stopped}");
        let path = stopped.rsplit("wrote ").next().unwrap().trim();
        let _ = std::fs::remove_file(path);

        // An expired recording whose sampler has not run yet
        // (starved on the loaded server being profiled) is
        // finalized by the next status/start instead of being
        // reported as still recording past its window, or
        // refusing a new start. Shrinking the window into the
        // past stands in for the starved sampler; the outcome
        // is the same if the sampler wakes first and finalizes
        // it, so the assertions hold either way.
        let expire = |cmd: &str| {
            let started = execute_console_command(cmd, "600").unwrap();
            assert!(started.contains("recording for 600s"), "{started}");
            let mut session = lock(&SESSION);
            let active = session.as_mut().unwrap();
            active.seconds = 1;
            active.started = Instant::now() - Duration::from_secs(2);
        };
        expire("horizon-report");
        // Retry only past the sampler's own finalize landing
        // first ("is finishing"); the summary must follow.
        let mut expired = execute_console_command("horizon-report", "status").unwrap();
        for _ in 0..20 {
            if expired.contains("recorded") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            expired = execute_console_command("horizon-report", "status").unwrap();
        }
        assert!(expired.contains("recorded 2"), "{expired}");
        assert!(!expired.contains("recording,"), "{expired}");
        let path = expired.rsplit("wrote ").next().unwrap().trim();
        let _ = std::fs::remove_file(path);

        expire("horizon-trace");
        // The new start is not refused by the expired trace: it
        // finalizes it (summary riding along as a prefix) and
        // records -- or the sampler woke first and finalized it,
        // in which case the reply is the bare recording line.
        // Either way the trace summary is kept and the new
        // recording is running; a refusal would fail the
        // assertion.
        let mut restarted = execute_console_command("horizon-report", "600").unwrap();
        for _ in 0..20 {
            if restarted.contains("recording for 600s") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            restarted = execute_console_command("horizon-report", "600").unwrap();
        }
        assert!(
            restarted.contains("horizon-report: recording for 600s"),
            "{restarted}"
        );
        let last = lock(&LAST).clone().unwrap().1;
        assert!(last.contains("horizon-trace: recorded 2"), "{last}");
        let path = last.rsplit("wrote ").next().unwrap().trim();
        let _ = std::fs::remove_file(path);
        let stopped = execute_console_command("horizon-report", "stop").unwrap();
        let path = stopped.rsplit("wrote ").next().unwrap().trim();
        let _ = std::fs::remove_file(path);

        // The expiry take itself, deterministically: a fake
        // session has no sampler thread to race. An expired one
        // is taken and marked finalizing; a live one is left
        // exactly where it was.
        let fake = |seconds: u32, ago: Duration| Session {
            kind: 0,
            started: Instant::now() - ago,
            seconds,
            samples_on: false,
            timeline: false,
            generation: u64::MAX - 1,
            samples: Vec::new(),
        };
        *lock(&SESSION) = Some(fake(1, Duration::from_secs(2)));
        let taken = take_expired_session().unwrap();
        assert_eq!(taken.generation, u64::MAX - 1);
        assert_eq!(*lock(&FINALIZING), Some((u64::MAX - 1, 0)));
        *lock(&FINALIZING) = None;
        *lock(&SESSION) = Some(fake(600, Duration::ZERO));
        assert!(take_expired_session().is_none());
        assert!(lock(&SESSION).is_some());
        *lock(&SESSION) = None;
    }

    #[test]
    fn summary_is_built_in_one_reserved_buffer() {
        // `finalize` writes the process line straight into the
        // summary buffer (no throwaway `String` copied in) and
        // reserves the whole summary once up front, instead of
        // late `reserve`s reallocating and copying the header
        // and mob rows already written. Pin both: the direct
        // write appends exactly the owned form's bytes behind
        // whatever prefix is already there, and the capacity
        // covers header/process/tail plus every mob and
        // timeline row at the per-row estimates, saturating
        // instead of overflowing on a bogus row count.
        let sample = |cpu_ticks, rss_kib, threads| Sample {
            at_ms: 0,
            cpu_ticks,
            rss_kib,
            threads,
        };
        let samples = [
            sample(Some(10), Some(900), Some(8)),
            sample(Some(40), Some(700), Some(3)),
        ];
        let mut out = String::from("header\n");
        write_process_summary(&mut out, &samples);
        assert_eq!(out, format!("header\n{}", process_summary(&samples)));
        let mut out = String::from("header\n");
        write_process_summary(&mut out, &[sample(None, None, None)]);
        assert_eq!(
            out,
            "header\nprocess counters unavailable on this platform (no /proc)"
        );
        assert_eq!(summary_capacity(0, 0), 384);
        assert_eq!(summary_capacity(10, 2401), 384 + 800 + 2401 * 32);
        assert_eq!(summary_capacity(usize::MAX, usize::MAX), usize::MAX);
        // The estimates cover the rows `finalize` formats at
        // realistic counter widths, not just short ones: the
        // old 24/48 per-row estimates (and 256 fixed) were
        // below every one of these, so the reserved buffer
        // still grew mid-summary. Pin each estimate against
        // the formatted bytes it has to hold.
        // The row bytes come from the real row writer now
        // (direct digits, no `write!`), pinned exact against
        // the `Display`-formatted form they replaced, missing
        // counters included.
        let wide = Sample {
            at_ms: 600_000,
            cpu_ticks: Some(3_153_600_000),
            rss_kib: Some(67_108_864),
            threads: Some(999),
        };
        let mut timeline_row = String::new();
        write_timeline_row(&mut timeline_row, &wide);
        assert_eq!(
            timeline_row,
            format!(
                "\n{} {} {} {}",
                600_000u64, 3_153_600_000u64, 67_108_864u64, 999u64
            )
        );
        let mut missing = String::new();
        write_timeline_row(
            &mut missing,
            &Sample {
                at_ms: 0,
                cpu_ticks: None,
                rss_kib: Some(0),
                threads: None,
            },
        );
        assert_eq!(missing, "\n0 - 0 -");
        assert!(
            summary_capacity(0, 1) - summary_capacity(0, 0) >= timeline_row.len(),
            "{timeline_row:?}"
        );
        let mob_row = format!(
            "\n{} {} {:.3} ms over {} mob ticks",
            "the_nether", "minecraft:wither_skeleton", 1234.567f64, 123_456u64
        );
        assert!(
            summary_capacity(1, 0) - summary_capacity(0, 0) >= mob_row.len(),
            "{mob_row:?}"
        );
        let fixed = format!(
            "horizon-report: recorded {:.1}s of {}s, {} samples (samples {}, timeline {})\n\
             process: cpu +{} ticks, peak RSS {} KiB, threads {}-{}\
             \nmob costs (sampled 1/{} ticks, sampler overhead {:.0} ns/mob):\
             \ntimeline (ms cpu_ticks rss_kib threads):\
             \nwrote {}",
            600.0f64,
            600,
            2401,
            "on",
            "on",
            3_153_600_000u64,
            67_108_864u64,
            12,
            999,
            16,
            1234.0f64,
            "/home/user/reports/horizon-report-1700000000-12345-1.txt"
        );
        assert!(summary_capacity(0, 0) >= fixed.len(), "{fixed:?}");
        // A whole 600s timeline plus mob rows at those widths
        // fits the reservation without the buffer growing —
        // written through the real row writer, not by pushing
        // a pre-formatted row, so the formatting path itself
        // is what the capacity is pinned against.
        let mut summary = String::with_capacity(summary_capacity(40, 2401));
        let capacity = summary.capacity();
        summary.push_str(&fixed);
        for _ in 0..40 {
            summary.push_str(&mob_row);
        }
        for _ in 0..2401 {
            write_timeline_row(&mut summary, &wide);
        }
        assert_eq!(summary.capacity(), capacity);
        assert_eq!(
            summary.len(),
            fixed.len() + 40 * mob_row.len() + 2401 * timeline_row.len()
        );
    }
}
