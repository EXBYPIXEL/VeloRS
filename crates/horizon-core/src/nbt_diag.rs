//! Diagnostics for NBT that a peer refuses: where in the bytes a read failed, and which
//! parts of a tag take its bytes. Only run once something is already wrong (a read error, or a
//! value written past a size worth reporting), so neither is on a hot path.
//!
//! The Horizon (Java) forms are the nameless big-endian network root
//! (`read_network` / `write_network`, modified UTF-8, mixed-list wrappers)
//! and the named big-endian file root (`read_named` / `write_named`).
//! The Bedrock harmonization mirrors the two Bedrock roots in `super`
//! exactly: `read_bedrock_named` (little-endian, `u16` UTF-8 names, fixed
//! counts) and `read_bedrock_network` (little-endian scalars, zigzag-varint
//! ints/longs/counts, unsigned-varint UTF-8 string lengths, homogeneous
//! lists, duplicate compound keys refused). One size engine serves all
//! three encodings; the path walk is a Java twin and a Bedrock twin
//! sharing `Step`/`render`, each mirroring its reader in `super` —
//! the least-payload, varint-overflow, duplicate-key and depth rules
//! are duplicated here because those reader internals are private, so
//! a reader change must be mirrored here (the tests below pin the
//! mirror). No other local diagnostic copy exists in `src/`+`crates/`.
//!
//! Limits: the path walks take no `Limits` — depth assumes the
//! readers' universal 512 and node/byte limits are not mirrored; the
//! offset still names the tag holding the refused byte. The size
//! accounting is as-if: a mixed/End-element list, an End compound
//! value, a collection past `i32::MAX`, an overlong string (named past
//! `u16`, network past `u32`, Java modified UTF-8 past `u16`), or a
//! lone surrogate is sized as-if instead of refused where a writer
//! refuses it (a lone surrogate only in Bedrock — Java modified UTF-8
//! writes it — and the Java named writer writes an overlong string
//! empty rather than refusing it, so `largest_parts` sizes the
//! network form).
//!
//! Visibility (grep of `src/` + `crates/`, excluding this file's tests):
//! none of the seven `pub` functions below is vendored-only or
//! caller-less, so none is demoted to `pub(crate)`/`cfg(test)` — each is
//! re-exported by `nbt.rs` (`pub use diag::{...}`) and called across a
//! crate boundary, which `pub(crate)` would break. Production callers:
//! `path_at_bedrock_named` from the server itself
//! (`src/persistence.rs`, `read_saved_nbt` error path) and from the
//! `horizon-world` CLI binary (`crates/horizon-world/src/main.rs`);
//! `path_at`, `path_at_named`, `path_at_bedrock_network`,
//! `largest_parts`, `largest_parts_bedrock` and
//! `largest_parts_bedrock_network` only from that CLI's
//! `nbt-*-copy` commands (a shipped binary, not the server tick/join
//! path, and not tests). Demoting any of them would require editing
//! the `nbt.rs` re-export and those callers, outside this file.
use super::{JavaString, Tag, modified_utf8};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt::Write as _,
    rc::Rc,
};

/// Which wire encoding a diagnostic walk / size accounting follows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Encoding {
    JavaNetwork,
    BedrockNamed,
    BedrockNetwork,
}

/// How deep [`path_at`] follows containers: the readers' own depth limit.
const MAX_DEPTH: usize = 512;

/// `Err(())`: the target was reached (or the bytes ended); `path` is where.
type Found = Result<(), ()>;

/// Steps over `len` bytes; the target is found when they hold it or run out.
/// Shared by the Java and Bedrock walks, whose skip rule is identical.
fn skip(bytes: &[u8], pos: &mut usize, target: usize, len: usize) -> Found {
    let end = pos.saturating_add(len);
    if end > target || end > bytes.len() {
        return Err(());
    }
    *pos = end;
    Ok(())
}

/// The readers refuse a container at the depth limit itself
/// (`depth >= max_depth`), while a scalar one level below the
/// deepest container is still read.
fn depth_refused(id: u8, depth: usize) -> bool {
    depth > MAX_DEPTH || (matches!(id, 9 | 10) && depth >= MAX_DEPTH)
}

/// Smallest payload an element of type `id` can take in `enc`
/// (`Reader::list_fits` / `BedrockReader::least`): a list header whose
/// elements cannot fit what is left at this size is refused at the
/// header itself, so no `[0]` is named for it.
fn least(enc: Encoding, id: u8) -> usize {
    match (enc, id) {
        (_, 1 | 10) => 1,
        (_, 2) => 2,
        (Encoding::BedrockNetwork, 3 | 4 | 7 | 8 | 11 | 12) => 1,
        (Encoding::BedrockNetwork, 9) => 2,
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 8) => 2,
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 3 | 7 | 11 | 12) => 4,
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 4) => 8,
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 9) => 5,
        (_, 5) => 4,
        (_, 6) => 8,
        _ => 0,
    }
}

/// Exact payload bytes of a fixed-size scalar element in `enc`, or
/// `None` for variable-size elements (strings, containers, arrays, and
/// Bedrock-network varint ints/longs). For these ids `least` is already
/// exact, so a list header that passed the fits check holds exactly
/// `n * len` payload bytes with no invalid values to stop on: when the
/// target lies past the whole list the walk steps over it in one skip
/// instead of pushing/popping a path step per element (a list of a
/// million longs before the failing tag was a million iterations).
/// A target inside the list still walks element by element, so the
/// `[i]` it names is unchanged.
fn fixed_scalar_len(enc: Encoding, id: u8) -> Option<usize> {
    match (enc, id) {
        (_, 1) => Some(1),
        (_, 2) => Some(2),
        (Encoding::BedrockNetwork, 5) => Some(4),
        (Encoding::BedrockNetwork, 6) => Some(8),
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 3 | 5) => Some(4),
        (Encoding::JavaNetwork | Encoding::BedrockNamed, 4 | 6) => Some(8),
        _ => None,
    }
}

/// The path (`a.b[3].c`, `<root>` for the root itself) of the tag whose bytes hold `offset` in
/// `bytes`, a nameless network root (type byte, then payload) as `read_network` reads it. This
/// is the tag a reader was in when it failed at `offset` (`Error::offset`). Bytes that end or
/// turn malformed before `offset` give the path reached so far.
pub fn path_at(bytes: &[u8], offset: usize) -> String {
    let mut walk = Walk {
        bytes,
        pos: 1,
        target: offset,
        path: Vec::new(),
        scans: Rc::default(),
        scanning: false,
    };
    if let Some(&id) = bytes.first()
        && offset >= 1
    {
        let _ = walk.payload(id, 0, false);
    }
    render(&walk.path)
}

/// [`path_at`] for a Java named file root (`read_named`): type byte,
/// modified-UTF-8 name, payload. An offset in the root name is `<root>`.
/// The reader skips that name unread (`root_name`: a name that is not
/// modified UTF-8 reads as empty, never refused), so the walk steps over
/// its bytes without decoding them — decoding strictly here would stop
/// at a name the reader accepts and never name the failing tag past it.
pub fn path_at_named(bytes: &[u8], offset: usize) -> String {
    let mut walk = Walk {
        bytes,
        pos: 1,
        target: offset,
        path: Vec::new(),
        scans: Rc::default(),
        scanning: false,
    };
    if let Some(&id) = bytes.first()
        && offset >= 1
        && (id == 0 || walk.skip_root_name().is_ok())
    {
        let _ = walk.payload(id, 0, false);
    }
    render(&walk.path)
}

/// [`path_at`] for a Bedrock little-endian named root (`read_bedrock_named`):
/// type byte, UTF-8 name, payload. An offset in the root name is `<root>`.
pub fn path_at_bedrock_named(bytes: &[u8], offset: usize) -> String {
    path_at_bedrock(bytes, offset, false)
}

/// [`path_at`] for a Bedrock network root (`read_bedrock_network`): as
/// [`path_at_bedrock_named`], with zigzag-varint ints/longs/counts and
/// unsigned-varint string lengths.
pub fn path_at_bedrock_network(bytes: &[u8], offset: usize) -> String {
    path_at_bedrock(bytes, offset, true)
}

fn path_at_bedrock(bytes: &[u8], offset: usize, network: bool) -> String {
    let mut walk = BedrockWalk {
        bytes,
        pos: 1,
        target: offset,
        path: Vec::new(),
        network,
    };
    if let Some(&id) = bytes.first()
        && offset >= 1
        && id != 0
        && walk.string_str().is_ok()
    {
        let _ = walk.payload(id, 0);
    }
    render(&walk.path)
}

/// The Bedrock twin of [`Walk`]: same target/path contract, Bedrock bytes.
/// No mixed-list wrapper stripping (Bedrock lists are homogeneous and the
/// writer refuses mixed ones) and duplicate compound keys stop the walk at
/// the repeated key, as `BedrockReader` refuses them before the payload.
struct BedrockWalk<'a> {
    bytes: &'a [u8],
    pos: usize,
    target: usize,
    path: Vec<Step<'a>>,
    network: bool,
}

impl<'a> BedrockWalk<'a> {
    fn skip(&mut self, len: usize) -> Found {
        skip(self.bytes, &mut self.pos, self.target, len)
    }
    fn byte(&mut self) -> Result<u8, ()> {
        let at = self.pos;
        self.skip(1)?;
        Ok(self.bytes[at])
    }
    /// Unsigned varint with the reader's overflow refusal (`var_u32` /
    /// `var_u64`): bits past the width, or a continuation past it, stop.
    fn var_u64(&mut self, wide: bool) -> Result<u64, ()> {
        let (shifts, last_bits) = if wide { (0..64, 1u64) } else { (0..32, 0x0f) };
        let mut value: u64 = 0;
        for shift in shifts.step_by(7) {
            let byte = self.byte()?;
            let bits = u64::from(byte & 0x7f);
            if shift + 7 >= if wide { 64 } else { 32 } && bits > last_bits {
                return Err(());
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(())
    }
    fn int(&mut self) -> Result<i64, ()> {
        if self.network {
            let value = self.var_u64(false)? as u32;
            Ok(i64::from(((value >> 1) as i32) ^ -((value & 1) as i32)))
        } else {
            let at = self.pos;
            self.skip(4)?;
            Ok(i64::from(i32::from_le_bytes(
                self.bytes[at..at + 4].try_into().unwrap(),
            )))
        }
    }
    fn long(&mut self) -> Result<i64, ()> {
        if self.network {
            let value = self.var_u64(true)?;
            Ok(((value >> 1) as i64) ^ -((value & 1) as i64))
        } else {
            let at = self.pos;
            self.skip(8)?;
            Ok(i64::from_le_bytes(
                self.bytes[at..at + 8].try_into().unwrap(),
            ))
        }
    }
    /// A collection length: negative stops, as does a count whose smallest
    /// possible payload (`least` bytes each) cannot fit what is left — the
    /// reader refuses that header itself, so no `[0]` is named for it.
    fn count(&mut self, least: usize) -> Result<usize, ()> {
        let n = usize::try_from(self.int()?).map_err(|_| ())?;
        if n.saturating_mul(least) > self.bytes.len().saturating_sub(self.pos) {
            return Err(());
        }
        Ok(n)
    }
    /// A string/name validated strict UTF-8, as the reader: invalid
    /// bytes are where it stopped, so the walk must not lossy-decode
    /// past them to a later sibling. Borrowed from the input, so a
    /// string value, the root name and compound keys alike are
    /// validated and named without allocating a copy of any of them.
    fn string_str(&mut self) -> Result<&'a str, ()> {
        let len = if self.network {
            usize::try_from(self.var_u64(false)?).map_err(|_| ())?
        } else {
            let at = self.pos;
            self.skip(2)?;
            u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]) as usize
        };
        let start = self.pos;
        self.skip(len)?;
        std::str::from_utf8(&self.bytes[start..start + len]).map_err(|_| ())
    }
    fn enc(&self) -> Encoding {
        if self.network {
            Encoding::BedrockNetwork
        } else {
            Encoding::BedrockNamed
        }
    }
    fn payload(&mut self, id: u8, depth: usize) -> Found {
        if depth_refused(id, depth) {
            return Err(());
        }
        match id {
            0 => Ok(()),
            1 => self.skip(1),
            2 => self.skip(2),
            3 => self.int().map(drop),
            4 => self.long().map(drop),
            5 => self.skip(4),
            6 => self.skip(8),
            7 => {
                let n = self.count(1)?;
                self.skip(n)
            }
            8 => self.string_str().map(drop),
            9 => {
                let element = self.byte()?;
                let n = self.count(least(self.enc(), element))?;
                if element > 12 || (element == 0 && n > 0) {
                    return Err(());
                }
                // Whole fixed-size list before the target: one skip
                // (the fits check in `count` already bounds it to the
                // bytes left). Inside it, walk per element for `[i]`.
                if let Some(each) = fixed_scalar_len(self.enc(), element) {
                    let total = n.saturating_mul(each);
                    if self.pos.saturating_add(total) <= self.target {
                        return self.skip(total);
                    }
                }
                for i in 0..n {
                    self.path.push(Step::Index(i));
                    self.payload(element, depth + 1)?;
                    self.path.pop();
                }
                Ok(())
            }
            10 => {
                // Borrowed keys: duplicate detection and the path
                // step both name the input bytes, no copy per key.
                let mut seen: HashSet<&'a str> = HashSet::new();
                loop {
                    let element = self.byte()?;
                    if element == 0 {
                        return Ok(());
                    }
                    let key = self.string_str()?;
                    let duplicate = !seen.insert(key);
                    self.path.push(Step::Key(Cow::Borrowed(key)));
                    if duplicate {
                        return Err(());
                    }
                    self.payload(element, depth + 1)?;
                    self.path.pop();
                }
            }
            11 => {
                let n = self.count(least(self.enc(), 3))?;
                if self.network {
                    for _ in 0..n {
                        self.int()?;
                    }
                    Ok(())
                } else {
                    self.skip(n.saturating_mul(4))
                }
            }
            12 => {
                let n = self.count(least(self.enc(), 4))?;
                if self.network {
                    for _ in 0..n {
                        self.long()?;
                    }
                    Ok(())
                } else {
                    self.skip(n.saturating_mul(8))
                }
            }
            _ => Err(()),
        }
    }
}

/// A path step: Bedrock keys borrow the input bytes, Java keys own
/// their modified-UTF-8 decoding, so neither walk copies a key twice.
enum Step<'a> {
    Key(Cow<'a, str>),
    Index(usize),
}

fn push_key(out: &mut String, key: &str) {
    // The plain set is ASCII, so a byte scan decides it: any non-ASCII
    // byte (hence any non-ASCII char) fails, as the char scan did.
    let plain = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'/'));
    if !out.is_empty() {
        out.push('.');
    }
    if plain {
        out.push_str(key);
    } else {
        let _ = write!(out, "{key:?}");
    }
}

fn push_index(out: &mut String, i: usize) {
    let _ = write!(out, "[{i}]");
}

fn render(path: &[Step<'_>]) -> String {
    if path.is_empty() {
        return "<root>".into();
    }
    let mut out = String::with_capacity(path.len().saturating_mul(8));
    for step in path {
        match step {
            Step::Key(key) => push_key(&mut out, key),
            Step::Index(i) => push_index(&mut out, *i),
        }
    }
    out
}

/// A [`sized`] path step: compound keys are borrowed from the tree, so
/// sizing a wide/deep tree neither lossy-converts every key nor renders
/// a path string per reported node — most of those parts are pruned
/// away, and only the retained top `n` are rendered (see
/// [`largest_parts_enc`]).
#[derive(Clone, Copy)]
enum SizedStep<'a> {
    Key(&'a JavaString),
    Index(usize),
}

fn render_sized(path: &[SizedStep<'_>]) -> String {
    if path.is_empty() {
        return "<root>".into();
    }
    let mut out = String::with_capacity(path.len().saturating_mul(8));
    for step in path {
        match step {
            SizedStep::Key(key) => push_key(&mut out, &key.to_string_lossy()),
            SizedStep::Index(i) => push_index(&mut out, *i),
        }
    }
    out
}

struct Walk<'a> {
    bytes: &'a [u8],
    pos: usize,
    target: usize,
    path: Vec<Step<'static>>,
    /// Memoized whole-value scans for [`Walk::sole_entry`], keyed by the
    /// value's start, type and depth, holding where the scan ended (`None`:
    /// it did not scan whole). Without this, nested mixed lists rescan their
    /// whole subtree at every level — and each such scan rescans its own
    /// nested wrappers — which is exponential in the nesting depth on a few
    /// crafted bytes per level.
    scans: Rc<RefCell<HashMap<(usize, u8, usize), Option<usize>>>>,
    /// This walk is a [`Walk::sole_entry`] scan: only where it ends matters,
    /// not the path, so it must not start scans of its own (see there).
    scanning: bool,
}

impl<'a> Walk<'a> {
    fn skip(&mut self, len: usize) -> Found {
        skip(self.bytes, &mut self.pos, self.target, len)
    }
    fn int(&mut self) -> Result<usize, ()> {
        let at = self.pos;
        self.skip(4)?;
        let n = i32::from_be_bytes(self.bytes[at..at + 4].try_into().unwrap());
        usize::try_from(n).map_err(|_| ())
    }
    fn string_bytes(&mut self) -> Result<&'a [u8], ()> {
        let at = self.pos;
        self.skip(2)?;
        let len = u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]]) as usize;
        let start = self.pos;
        self.skip(len)?;
        Ok(&self.bytes[start..start + len])
    }
    // The readers decode modified UTF-8 strictly: a NUL is `c0 80` and a
    // supplementary character is its surrogate pair at three bytes each,
    // neither of which is UTF-8, and bytes that are not modified UTF-8
    // at all are where the reader stopped, so the walk stops there too
    // instead of lossy-decoding past them to a later sibling.
    fn string(&mut self) -> Result<String, ()> {
        modified_utf8(self.string_bytes()?)
            .map(|units| units.to_string_lossy())
            .ok_or(())
    }
    /// A string value, whose text the path never names: validated by
    /// the same decoder, without the lossy copy `string` would make.
    fn skip_string(&mut self) -> Found {
        modified_utf8(self.string_bytes()?).map(drop).ok_or(())
    }
    /// Steps over a Java file root's name by length only, as `root_name`
    /// reads it: the bytes are never decoded, so a name that is not
    /// modified UTF-8 does not stop the walk.
    fn skip_root_name(&mut self) -> Found {
        let at = self.pos;
        self.skip(2)?;
        let len = u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]]) as usize;
        self.skip(len)
    }
    /// Whether the value of type `id` at the cursor is the compound's only
    /// entry: it scans whole (a target past the bytes, so only truncation or
    /// malformation stops it) and the next byte is the compound's End.
    fn sole_entry(&self, id: u8, depth: usize) -> bool {
        let key = (self.pos, id, depth);
        if let Some(&end) = self.scans.borrow().get(&key) {
            return end.is_some_and(|end| self.bytes.get(end) == Some(&0));
        }
        let mut scan = Walk {
            bytes: self.bytes,
            pos: self.pos,
            target: usize::MAX,
            path: Vec::new(),
            scans: Rc::clone(&self.scans),
            scanning: true,
        };
        let end = scan.payload(id, depth + 1, false).ok().map(|()| scan.pos);
        self.scans.borrow_mut().insert(key, end);
        end.is_some_and(|end| self.bytes.get(end) == Some(&0))
    }
    /// `as_list_element`: this payload is a mixed-list element, whose synthetic
    /// `""`-keyed wrapper compound the reader strips (`list_payload`), so that
    /// wrapper contributes no path step.
    fn payload(&mut self, id: u8, depth: usize, as_list_element: bool) -> Found {
        if depth_refused(id, depth) {
            return Err(());
        }
        match id {
            0 => Ok(()),
            1 => self.skip(1),
            2 => self.skip(2),
            3 | 5 => self.skip(4),
            4 | 6 => self.skip(8),
            7 => {
                let n = self.int()?;
                self.skip(n)
            }
            8 => self.skip_string(),
            9 => {
                let at = self.pos;
                self.skip(1)?;
                let element = self.bytes[at];
                let n = self.int()?;
                // The readers refuse a non-empty list of End and any element
                // type past LongArray, even in an empty list ("invalid list
                // element type"); End payloads consume no bytes, so looping
                // would spin `n` times on a handful of crafted bytes, and an
                // unknown element has no `[0]` to name. Stop here, as they do.
                if element > 12 || (element == 0 && n > 0) {
                    return Err(());
                }
                if n.saturating_mul(least(Encoding::JavaNetwork, element))
                    > self.bytes.len().saturating_sub(self.pos)
                {
                    return Err(());
                }
                // Whole fixed-size list before the target: one skip
                // (the fits check above already bounds it to the bytes
                // left; a `sole_entry` scan's target is past the end,
                // so scans take this too). Inside it, walk per element
                // for `[i]`.
                if let Some(each) = fixed_scalar_len(Encoding::JavaNetwork, element) {
                    let total = n.saturating_mul(each);
                    if self.pos.saturating_add(total) <= self.target {
                        return self.skip(total);
                    }
                }
                for i in 0..n {
                    self.path.push(Step::Index(i));
                    self.payload(element, depth + 1, element == 10)?;
                    self.path.pop();
                }
                Ok(())
            }
            10 => {
                let mut first = true;
                loop {
                    let at = self.pos;
                    self.skip(1)?;
                    let element = self.bytes[at];
                    if element == 0 {
                        return Ok(());
                    }
                    let key = self.string()?;
                    let first_entry = std::mem::replace(&mut first, false);
                    // A mixed-list element's synthetic wrapper has the empty key
                    // the reader strips, so it is not part of the logical tag's
                    // path. The reader (`list_payload`) strips only a compound
                    // whose sole entry is that key, though: a real element
                    // holding `""` beside other keys keeps it, so prove
                    // single-entry before stripping — `first_entry` proves no
                    // entry precedes it and `sole_entry` (the value scans whole
                    // and is followed by the compound's End) proves none
                    // follows; a `""` that merely comes last beside other keys
                    // is a real key, not a wrapper. Bytes that end or turn
                    // malformed first prove nothing, and the key stays.
                    // A scan never proves wrappers of its own: stripping only
                    // decides a path step, never how many bytes the value
                    // takes, so the scan's end is the same either way — and
                    // nested scans would stack a whole subtree walk per nesting
                    // level, which overflows the stack on a few hundred crafted
                    // wrappers. But a scan must record the wrapper candidates
                    // it passes: it walks each such value whole (or fails in
                    // it) at the same depth the main walk will query it from,
                    // so memoizing that end (or failure) is exact — and without
                    // it the main walk rescans the remaining subtree at every
                    // nesting level, quadratic in depth on crafted mixed lists.
                    if as_list_element && first_entry && key.is_empty() && self.scanning {
                        let start = self.pos;
                        let result = self.payload(element, depth + 1, false);
                        let end = result.is_ok().then_some(self.pos);
                        self.scans.borrow_mut().insert((start, element, depth), end);
                        result?;
                    } else if as_list_element
                        && first_entry
                        && key.is_empty()
                        && !self.scanning
                        && self.sole_entry(element, depth)
                    {
                        self.payload(element, depth + 1, false)?;
                    } else {
                        self.path.push(Step::Key(Cow::Owned(key)));
                        self.payload(element, depth + 1, false)?;
                        self.path.pop();
                    }
                }
            }
            11 => {
                let n = self.int()?;
                self.skip(n.saturating_mul(4))
            }
            12 => {
                let n = self.int()?;
                self.skip(n.saturating_mul(8))
            }
            _ => Err(()),
        }
    }
}

/// Modified UTF-8 length of a Java string (`DataOutput.writeUTF`).
fn utf_len(s: &JavaString) -> usize {
    s.0.iter()
        .map(|&u| match u {
            0x0001..=0x007f => 1,
            0x0000 | 0x0080..=0x07ff => 2,
            _ => 3,
        })
        .sum()
}

/// UTF-8 length of a Java string as the Bedrock writers emit it. A lone
/// surrogate (which they refuse) counts as the 3-byte replacement char, so
/// the diagnostic still sizes the tree instead of failing with the writer.
fn utf8_len(s: &JavaString) -> usize {
    let mut len = 0usize;
    let mut units = s.0.iter().copied().peekable();
    while let Some(u) = units.next() {
        len += match u {
            0x0000..=0x007f => 1,
            0x0080..=0x07ff => 2,
            0xd800..=0xdbff
                if units
                    .peek()
                    .is_some_and(|&next| (0xdc00..=0xdfff).contains(&next)) =>
            {
                units.next();
                4
            }
            _ => 3,
        };
    }
    len
}

/// Bytes of an unsigned varint holding `value`.
fn var_len(mut value: u64) -> usize {
    let mut len = 1;
    while value > 0x7f {
        value >>= 7;
        len += 1;
    }
    len
}

fn int_size(enc: Encoding, value: i32) -> usize {
    match enc {
        Encoding::BedrockNetwork => var_len(u64::from(((value << 1) ^ (value >> 31)) as u32)),
        _ => 4,
    }
}

fn long_size(enc: Encoding, value: i64) -> usize {
    match enc {
        Encoding::BedrockNetwork => var_len(((value << 1) ^ (value >> 63)) as u64),
        _ => 8,
    }
}

/// Collection-length prefix: fixed `i32` except Bedrock-network zigzag.
fn count_size(enc: Encoding, len: usize) -> usize {
    match enc {
        Encoding::BedrockNetwork => int_size(enc, i32::try_from(len).unwrap_or(i32::MAX)),
        _ => 4,
    }
}

/// Length prefix plus body of a string/name in `enc`.
fn string_size(enc: Encoding, s: &JavaString) -> usize {
    match enc {
        Encoding::JavaNetwork => 2usize.saturating_add(utf_len(s)),
        Encoding::BedrockNamed => 2usize.saturating_add(utf8_len(s)),
        Encoding::BedrockNetwork => {
            let len = utf8_len(s);
            var_len(len.min(u32::MAX as usize) as u64).saturating_add(len)
        }
    }
}

/// Whether the Java writer emits compound as `items`' element type
/// (a mixed list or an all-compound one), wrapping every element that
/// is not a plain compound — a sole-`""` compound included, since the
/// reader would strip it — in a synthetic sole-`""` compound (4
/// bytes: type, empty name, End). Bedrock lists are homogeneous and
/// never wrapped. Split in two so a list is scanned once, not per
/// element.
fn java_list_emits_compound(items: &[Tag]) -> bool {
    items.first().is_some_and(|first| {
        first.id() == 10 || items.iter().any(|value| value.id() != first.id())
    })
}

fn java_item_wrapped(item: &Tag) -> bool {
    item.id() != 10
        || matches!(item, Tag::Compound(map)
            if map.len() == 1 && map.contains_key(&JavaString::default()))
}

/// Payload size of a scalar/array `tag` in `enc`; containers return only
/// their own header/overhead and the caller adds the children (plus, for
/// a Java list, each wrapped element's 4 wrapper bytes).
fn own_size(enc: Encoding, tag: &Tag) -> usize {
    // Saturating throughout: a programmatically built tree can claim
    // sizes no encoding could hold, and a diagnostic must not panic on it.
    match tag {
        Tag::End => 0,
        Tag::Byte(_) => 1,
        Tag::Short(_) => 2,
        Tag::Int(v) => int_size(enc, *v),
        Tag::Float(_) => 4,
        Tag::Long(v) => long_size(enc, *v),
        Tag::Double(_) => 8,
        Tag::ByteArray(v) => count_size(enc, v.len()).saturating_add(v.len()),
        Tag::String(s) => string_size(enc, s),
        // Fixed-width encodings size an array by multiplication, not by
        // walking every element to add the same 4/8 bytes a million
        // times; only Bedrock-network varints vary per element.
        Tag::IntArray(v) => match enc {
            Encoding::BedrockNetwork => v
                .iter()
                .fold(count_size(enc, v.len()), |total, item| {
                    total.saturating_add(int_size(enc, *item))
                }),
            _ => count_size(enc, v.len()).saturating_add(v.len().saturating_mul(4)),
        },
        Tag::LongArray(v) => match enc {
            Encoding::BedrockNetwork => v
                .iter()
                .fold(count_size(enc, v.len()), |total, item| {
                    total.saturating_add(long_size(enc, *item))
                }),
            _ => count_size(enc, v.len()).saturating_add(v.len().saturating_mul(8)),
        },
        Tag::List(items) => 1usize.saturating_add(count_size(enc, items.len())),
        Tag::Compound(map) => map.iter().fold(1usize, |total, (key, _)| {
            total.saturating_add(1).saturating_add(string_size(enc, key))
        }),
    }
}

/// The `n` largest parts of `tag` as (path, encoded payload bytes), largest first: a part is
/// listed rather than its container when it holds at least 90% of the container's bytes, so a
/// value buried under single-entry wrappers shows at its own path. Sizes are exact Java
/// network payload bytes, mixed-list synthetic wrappers included (a wrapped element's
/// part carries its 4 wrapper bytes), short of the module header's as-if cases.
pub fn largest_parts(tag: &Tag, n: usize) -> Vec<(String, usize)> {
    largest_parts_enc(tag, n, Encoding::JavaNetwork)
}

/// [`largest_parts`] with Bedrock little-endian named-root sizes
/// (`write_bedrock_named` payload accounting).
pub fn largest_parts_bedrock(tag: &Tag, n: usize) -> Vec<(String, usize)> {
    largest_parts_enc(tag, n, Encoding::BedrockNamed)
}

/// [`largest_parts`] with Bedrock network sizes (`write_bedrock_network`
/// payload accounting: zigzag-varint ints/longs/counts).
pub fn largest_parts_bedrock_network(tag: &Tag, n: usize) -> Vec<(String, usize)> {
    largest_parts_enc(tag, n, Encoding::BedrockNetwork)
}

fn largest_parts_enc(tag: &Tag, n: usize, enc: Encoding) -> Vec<(String, usize)> {
    if n == 0 {
        return Vec::new();
    }
    // Paths stay as borrowed steps while sizing (see `SizedStep`):
    // rendering every reported node up front cost more than the sizing
    // itself on wide/deep trees, and pruning discards most of them.
    let mut parts = Vec::new();
    let mut path = Vec::new();
    let size = sized(enc, tag, &mut path, &mut parts, 0, n.max(64), 0);
    // A root container is suppressed in favour of its children, so an
    // empty one (or one holding only zero-size End values) would report
    // nothing for its header bytes; name the root itself then.
    if parts.is_empty() && size > 0 {
        parts.push((Vec::new(), size));
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.1));
    parts.truncate(n);
    parts
        .into_iter()
        .map(|(path, size)| (render_sized(&path), size))
        .collect()
}

/// The payload size of `tag` under the same accounting as [`sized`],
/// measured iteratively so arbitrarily deep trees cannot overflow the stack.
fn subtree_size(enc: Encoding, tag: &Tag) -> usize {
    let mut total = 0usize;
    let mut work = vec![tag];
    while let Some(tag) = work.pop() {
        total = total.saturating_add(own_size(enc, tag));
        match tag {
            Tag::List(items) => {
                if enc == Encoding::JavaNetwork && java_list_emits_compound(items) {
                    let wrapped = items.iter().filter(|item| java_item_wrapped(item)).count();
                    total = total.saturating_add(wrapped.saturating_mul(4));
                }
                work.extend(items.iter());
            }
            Tag::Compound(map) => work.extend(map.values()),
            _ => {}
        }
    }
    total
}

/// Keep `parts` small on huge trees: only the largest `keep` can be
/// reported, so pruning below that would short-change a caller who asked
/// for more than the old fixed 64. The threshold is `4 * keep`, not a
/// larger multiple: at `64 * keep` a request for 150 held all 4107 parts
/// of a wide tree (threshold 9600) without ever pruning, so the peak
/// live path clones were bounded by the tree, not by the request.
/// Sorting `4 * keep` every `3 * keep` pushes keeps the amortized sort
/// work in the same order while bounding that peak near `keep`.
fn prune<T>(parts: &mut Vec<(T, usize)>, keep: usize) {
    if parts.len() > keep.saturating_mul(4) {
        parts.sort_by_key(|part| std::cmp::Reverse(part.1));
        parts.truncate(keep);
    }
}

/// The payload size of `tag`; pushes `tag` itself to `parts` (unless it is a container root,
/// whose parts are its children) when no child takes 90% of it. Below the reporting depth
/// the whole subtree is pushed at the boundary and only its size is measured.
fn sized<'a>(
    enc: Encoding,
    tag: &'a Tag,
    path: &mut Vec<SizedStep<'a>>,
    parts: &mut Vec<(Vec<SizedStep<'a>>, usize)>,
    depth: usize,
    keep: usize,
    wrapper: usize,
) -> usize {
    // Below the reporting depth only the size is wanted, and a
    // programmatically built tree can nest far past any reader limit:
    // measure that subtree with an explicit stack instead of recursing
    // until the call stack gives out.
    if depth > 64 {
        // Report the subtree at the boundary itself: its ancestors are
        // suppressed whenever it holds 90% of them, so returning only the
        // size would lose a large value buried under deep wrappers entirely.
        let size = subtree_size(enc, tag).saturating_add(wrapper);
        if size > 0 {
            parts.push((path.clone(), size));
            prune(parts, keep);
        }
        return size;
    }
    let mut largest_child = 0;
    let mut size = own_size(enc, tag).saturating_add(wrapper);
    match tag {
        Tag::List(items) => {
            let wraps = enc == Encoding::JavaNetwork && java_list_emits_compound(items);
            for (i, item) in items.iter().enumerate() {
                path.push(SizedStep::Index(i));
                let child_wrapper = if wraps && java_item_wrapped(item) { 4 } else { 0 };
                let child = sized(enc, item, path, parts, depth + 1, keep, child_wrapper);
                path.pop();
                largest_child = largest_child.max(child);
                size = size.saturating_add(child);
            }
        }
        Tag::Compound(map) => {
            for (key, value) in map {
                path.push(SizedStep::Key(key));
                let child = sized(enc, value, path, parts, depth + 1, keep, 0);
                path.pop();
                largest_child = largest_child.max(child);
                size = size.saturating_add(child);
            }
        }
        _ => {}
    }
    // A root scalar has no children to name, so it is its own largest part.
    let root_scalar = depth == 0 && !matches!(tag, Tag::List(_) | Tag::Compound(_));
    if (depth > 0 || root_scalar)
        && largest_child.saturating_mul(10) < size.saturating_mul(9)
    {
        parts.push((path.clone(), size));
        prune(parts, keep);
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::{Limits, NamedTag, write_named, write_network};

    fn big() -> Tag {
        Tag::compound([
            ("small", Tag::Int(1)),
            (
                "recipes",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("a:b".into()))]),
                    Tag::compound([("data", Tag::ByteArray(vec![0; 5000]))]),
                ]),
            ),
        ])
    }

    #[test]
    fn path_at_names_the_tag_holding_the_failing_byte() {
        let bytes = write_network(&big(), Limits::default()).unwrap();
        // The middle of the byte array.
        let inside = bytes.len() - 2500;
        assert_eq!(path_at(&bytes, inside), "recipes[1].data");
        assert_eq!(path_at(&bytes, 0), "<root>");
        // A truncated value still gives where the bytes ended.
        assert_eq!(
            path_at(&bytes[..bytes.len() - 3000], inside),
            "recipes[1].data"
        );
    }

    #[test]
    fn path_at_named_walks_past_the_root_name_unread() {
        let bytes = write_named(&NamedTag::new("root", big()), Limits::default()).unwrap();
        let inside = bytes.len() - 2500;
        assert_eq!(path_at_named(&bytes, inside), "recipes[1].data");
        // An offset in the root name itself is the root.
        assert_eq!(path_at_named(&bytes, 2), "<root>");
        // `read_named` skips a root name that is not modified UTF-8
        // (reads it as empty) instead of refusing it, so the walk must
        // still reach the failing tag past such a name.
        let mut bad_name = bytes.clone();
        bad_name[3] = 0xff;
        bad_name[4] = 0xff;
        assert_eq!(path_at_named(&bad_name, inside), "recipes[1].data");
        // The lone End root carries no name.
        assert_eq!(path_at_named(&[0], 1), "<root>");
    }

    #[test]
    fn largest_parts_show_what_fills_a_tag() {
        let parts = largest_parts(&big(), 5);
        assert_eq!(parts[0], ("recipes[1].data".to_owned(), 5004));
        assert!(parts.iter().all(|(path, _)| path != "recipes"), "{parts:?}");
        // A root scalar is itself the largest part, not an empty report.
        assert_eq!(
            largest_parts(&Tag::ByteArray(vec![0; 5000]), 5),
            [("<root>".to_owned(), 5004)]
        );
    }

    #[test]
    fn path_at_stops_on_a_non_empty_end_element_list() {
        // The reader refuses this header at once; the walker must too, instead of
        // looping `i32::MAX` times over zero-byte End payloads. (This test hangs
        // if the bail before the loop goes.)
        let crafted = [9, 0, 0x7f, 0xff, 0xff, 0xff];
        assert_eq!(path_at(&crafted, 6), "<root>");
        // A valid empty End list still walks whole.
        assert_eq!(path_at(&[9, 0, 0, 0, 0, 0], 6), "<root>");
    }

    #[test]
    fn path_at_skips_a_mixed_list_synthetic_wrapper() {
        // A heterogeneous list writes every element in a synthetic compound under
        // the empty key, which the reader strips: the logical path has no `""`.
        let mixed = Tag::compound([(
            "items",
            Tag::List(vec![
                Tag::Int(1),
                Tag::compound([("big", Tag::ByteArray(vec![0; 5000]))]),
            ]),
        )]);
        let bytes = write_network(&mixed, Limits::default()).unwrap();
        assert_eq!(path_at(&bytes, bytes.len() - 2500), "items[1].big");
    }

    #[test]
    fn path_at_keeps_an_empty_key_beside_other_keys() {
        // Only a sole-`""` compound is a synthetic wrapper the reader strips.
        // A real list element holding `""` beside another key keeps it in the
        // path, whether `""` comes first or last on the wire: proving no
        // entry follows `""` (its value is followed by the compound's End)
        // does not prove none precedes it, so a last `""` is not a wrapper.
        for element in [
            Tag::compound([
                ("", Tag::ByteArray(vec![0; 5000])),
                ("other", Tag::Int(1)),
            ]),
            Tag::compound([
                ("other", Tag::Int(1)),
                ("", Tag::ByteArray(vec![0; 5000])),
            ]),
            Tag::compound([
                ("other", Tag::Int(1)),
                ("another", Tag::Int(2)),
                ("", Tag::ByteArray(vec![0; 5000])),
            ]),
        ] {
            let tag = Tag::compound([("items", Tag::List(vec![element]))]);
            let bytes = write_network(&tag, Limits::default()).unwrap();
            assert_eq!(path_at(&bytes, bytes.len() - 2500), "items[0].\"\"");
        }
    }

    #[test]
    fn path_at_walks_deeply_nested_mixed_lists_without_rescanning() {
        // Each level is a mixed list whose compound element the writer wraps
        // in a synthetic sole-`""` compound. Proving each wrapper sole used
        // to rescan the whole subtree, and each scan rescanned its nested
        // wrappers: exponential in depth, so this depth hung. (This test
        // hangs if the scan memo goes.) The depth is near the readers' own
        // limit: scans nested inside scans would also stack a subtree walk
        // per level and overflow the stack here.
        fn nest(depth: usize) -> Tag {
            if depth == 0 {
                Tag::compound([("big", Tag::ByteArray(vec![0; 5000]))])
            } else {
                Tag::List(vec![
                    Tag::Int(1),
                    Tag::compound([("x", nest(depth - 1))]),
                ])
            }
        }
        let depth = 160;
        let bytes = write_network(&nest(depth), Limits::default()).unwrap();
        let mut expected = String::new();
        for _ in 0..depth {
            expected.push_str("[1].x");
        }
        expected.push_str(".big");
        assert_eq!(path_at(&bytes, bytes.len() - 2500), expected);
    }

    #[test]
    fn sole_entry_scan_memoizes_the_wrapper_candidates_it_passes() {
        // A scan walks every inner mixed-list wrapper candidate whole at
        // the depth the main walk will query it from, so it must memoize
        // those ends too: recording only the candidate the scan was
        // started for left the main walk rescanning the remaining subtree
        // at every nesting level (quadratic in depth). Each mixed list
        // below wraps its Int element in a synthetic sole-`""` compound,
        // so scanning the outer list passes two inner candidates.
        let tag = Tag::compound([(
            "",
            Tag::List(vec![
                Tag::Int(1),
                Tag::compound([(
                    "x",
                    Tag::List(vec![
                        Tag::Int(2),
                        Tag::compound([("y", Tag::Int(3))]),
                    ]),
                )]),
            ]),
        )]);
        let bytes = write_network(&tag, Limits::default()).unwrap();
        // Root compound, then the list entry: type, empty name, payload.
        let walk = Walk {
            bytes: &bytes,
            pos: 4,
            target: usize::MAX,
            path: Vec::new(),
            scans: std::rc::Rc::default(),
            scanning: false,
        };
        assert!(walk.sole_entry(9, 0));
        // The list itself plus the two wrapped-Int candidates inside it.
        assert!(
            walk.scans.borrow().len() >= 3,
            "scan memoized only {:?}",
            walk.scans.borrow().keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn largest_parts_honours_a_request_past_the_prune_floor() {
        // More reportable parts than the prune threshold, and a request past
        // the old fixed prune floor of 64: pruning must keep at least the
        // requested count, not short-change the caller. The parts are
        // distinct sizes (`k{i}` holds `i` array bytes, part size `4 + i`),
        // not all equal: a count-only check on equal parts would still pass
        // if a prune kept the wrong 150, so pin exactly which parts survive
        // the repeated prunes (4107 parts against a `4 * 150` threshold),
        // largest first.
        let tag = Tag::compound((0..4107).map(|i| {
            (
                JavaString(format!("k{i}").encode_utf16().collect()),
                Tag::ByteArray(vec![0; i]),
            )
        }));
        let expected: Vec<(String, usize)> = (3957..=4106)
            .rev()
            .map(|i| (format!("k{i}"), 4 + i))
            .collect();
        assert_eq!(largest_parts(&tag, 150), expected);
        // Asking for every part, or more than exist, reports all 4107
        // (the root compound itself is not a part), never a pruned subset
        // and never a padded count.
        let all = largest_parts(&tag, 4107);
        assert_eq!(all.len(), 4107);
        assert_eq!(all.first(), Some(&("k4106".to_owned(), 4110)));
        assert_eq!(all.last(), Some(&("k0".to_owned(), 4)));
        assert_eq!(largest_parts(&tag, 5000).len(), 4107);
    }

    #[test]
    fn path_at_stops_on_an_unknown_list_element_type() {
        // The reader refuses the header itself, empty or not, so the path
        // is the list, never a `[0]` that does not exist.
        assert_eq!(path_at(&[9, 13, 0, 0, 0, 0], 6), "<root>");
        let bytes = [
            10, 9, 0, 5, b'i', b't', b'e', b'm', b's', 13, 0, 0, 0, 1, 0, 0,
        ];
        assert_eq!(path_at(&bytes, bytes.len()), "items");
    }

    #[test]
    fn path_at_stops_at_a_list_header_that_cannot_fit() {
        // `list_fits`: 100 Long elements need 800 bytes; the reader refuses
        // the header, so the path is the list, never a `[0]` inside it.
        let bytes = [
            10, 9, 0, 1, b'x', 4, 0, 0, 0, 100, 0, 0, 0, 0, 0, 0, 0, 1, 0,
        ];
        assert_eq!(path_at(&bytes, bytes.len()), "x");
        // A header that fits still walks into its elements. The last
        // byte is the root compound's End, so the element's last byte
        // is `len() - 2`, not `len() - 1`.
        let tag = Tag::compound([("x", Tag::List(vec![Tag::Long(1)]))]);
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(
            bytes,
            [10, 9, 0, 1, b'x', 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0]
        );
        assert_eq!(path_at(&bytes, bytes.len() - 2), "x[0]");
    }

    #[test]
    fn path_at_root_end_is_not_the_last_list_element() {
        // Regression: `len() - 1` here is the root compound's End
        // terminator, which belongs to the root, not to `x[0]`; only
        // the Long element's own bytes (first at 10, last at
        // `len() - 2`) name `x[0]`, and the list header names `x`.
        let tag = Tag::compound([("x", Tag::List(vec![Tag::Long(1)]))]);
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(path_at(&bytes, bytes.len() - 1), "<root>");
        assert_eq!(path_at(&bytes, bytes.len() - 2), "x[0]");
        assert_eq!(path_at(&bytes, 10), "x[0]");
        assert_eq!(path_at(&bytes, 9), "x");
    }

    #[test]
    fn path_at_decodes_modified_utf8_keys_and_stops_on_invalid_strings() {
        // A NUL and a supplementary character in a key are modified UTF-8
        // (`c0 80`, surrogate pair), not UTF-8: the path names the real key.
        let tag = Tag::Compound(
            [(
                JavaString(vec![b'a' as u16, 0, 0xd83d, 0xde00]),
                Tag::ByteArray(vec![0; 5000]),
            )]
            .into_iter()
            .collect(),
        );
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(path_at(&bytes, bytes.len() - 2500), "\"a\\0\u{1f600}\"");
        // A string value that is not modified UTF-8 is where the reader
        // stopped; the walk must not lossy-decode past it to `b`.
        let bytes = [
            10, 8, 0, 1, b'a', 0, 1, 0xff, 8, 0, 1, b'b', 0, 1, b'x', 0,
        ];
        assert_eq!(path_at(&bytes, bytes.len()), "a");
    }

    #[test]
    fn path_at_stops_at_the_readers_container_depth_limit() {
        // Root compound, then nested sole `""` compounds: the container at
        // depth 512 is refused, so the path holds its 512 keys and no more,
        // however much deeper the bytes nest.
        let mut bytes = vec![10];
        for _ in 0..600 {
            bytes.extend_from_slice(&[10, 0, 0]);
        }
        bytes.extend_from_slice(&[0; 600]);
        assert_eq!(path_at(&bytes, bytes.len()).matches("\"\"").count(), 512);
    }

    #[test]
    fn largest_parts_reports_a_value_buried_past_the_reporting_depth() {
        // Every ancestor holds ~100% in its only child, so none is listed;
        // the subtree at the reporting boundary must stand in for the buried
        // value instead of the report coming back empty.
        let mut tag = Tag::ByteArray(vec![0; 5000]);
        for _ in 0..100 {
            tag = Tag::List(vec![tag]);
        }
        // 35 list headers below the boundary, plus the array payload.
        assert_eq!(
            largest_parts(&tag, 3),
            [("[0]".repeat(65), 35 * 5 + 5004)]
        );
    }

    #[test]
    fn largest_parts_measures_deep_trees_without_recursing() {
        let mut tag = Tag::Int(1);
        for _ in 0..10_000 {
            tag = Tag::List(vec![tag]);
        }
        // `ManuallyDrop`: dropping a tree this deep recurses in `Tag` itself,
        // which is the caller's tree, not this diagnostic's walk.
        let tag = std::mem::ManuallyDrop::new(tag);
        assert!(largest_parts(&tag, 3).len() <= 3);
        assert!(largest_parts(&tag, 0).is_empty());
    }

    #[test]
    fn bedrock_path_at_names_the_tag_in_both_roots() {
        for network in [false, true] {
            let bytes = if network {
                big().to_bedrock_network_bytes("", Limits::default()).unwrap()
            } else {
                big().to_bedrock_bytes("", Limits::default()).unwrap()
            };
            // The middle of the byte array; root name is `<root>`.
            assert_eq!(
                if network {
                    path_at_bedrock_network(&bytes, bytes.len() - 2500)
                } else {
                    path_at_bedrock_named(&bytes, bytes.len() - 2500)
                },
                "recipes[1].data"
            );
            assert_eq!(path_at_bedrock_named(&bytes, 1), "<root>");
            assert_eq!(path_at_bedrock_network(&[0], 1), "<root>");
        }
    }

    #[test]
    fn bedrock_largest_parts_use_bedrock_sizes() {
        // Fixed LE count vs zigzag-varint count (5000 -> 10000, 2 bytes).
        let array = Tag::ByteArray(vec![0; 5000]);
        assert_eq!(largest_parts_bedrock(&array, 5), [("<root>".into(), 5004)]);
        assert_eq!(
            largest_parts_bedrock_network(&array, 5),
            [("<root>".into(), 5002)]
        );
        // Network ints are zigzag varints: 0/-1 take 1 byte, i32::MAX takes 5,
        // plus the 1-byte count prefix for 3 elements (zigzag 6).
        let ints = Tag::IntArray(vec![0, -1, i32::MAX]);
        assert_eq!(
            largest_parts_bedrock_network(&ints, 5),
            [("<root>".into(), 1 + 1 + 1 + 5)]
        );
        assert_eq!(largest_parts_bedrock(&ints, 5), [("<root>".into(), 16)]);
        // The buried array still wins at its own path in both roots.
        assert_eq!(largest_parts_bedrock(&big(), 5)[0].0, "recipes[1].data");
        assert_eq!(
            largest_parts_bedrock_network(&big(), 5)[0],
            ("recipes[1].data".into(), 5002)
        );
    }

    #[test]
    fn bedrock_largest_parts_count_string_prefixes_per_root() {
        // Named root: fixed u16 length. Network root: unsigned-varint
        // length (100 fits one byte), so the same string sizes 1 less.
        let text = Tag::String("x".repeat(100).into());
        assert_eq!(largest_parts_bedrock(&text, 5), [("<root>".into(), 102)]);
        assert_eq!(
            largest_parts_bedrock_network(&text, 5),
            [("<root>".into(), 101)]
        );
    }

    #[test]
    fn bedrock_path_at_stops_where_the_reader_stops() {
        // Duplicate compound key: refused before its payload, path is the key.
        // Root compound "", then "a"=Int(1) twice (fixed LE).
        let dup = [
            10, 0, 0, 3, 1, 0, b'a', 1, 0, 0, 0, 3, 1, 0, b'a', 2, 0, 0, 0, 0,
        ];
        assert_eq!(path_at_bedrock_named(&dup, dup.len()), "a");
        // Invalid UTF-8 string value: no lossy walk past it to `b`.
        let bad = [
            10, 0, 0, 8, 1, 0, b'a', 1, 0, 0xff, 8, 1, 0, b'b', 1, 0, b'x', 0,
        ];
        assert_eq!(path_at_bedrock_named(&bad, bad.len()), "a");
        // Network: negative list count (zigzag -1 = 1) and an overflowing
        // varint count both stop at the list, naming no `[0]`.
        let neg = [10, 0, 9, 1, b'x', 9, 1, 1, 0];
        assert_eq!(path_at_bedrock_network(&neg, neg.len()), "x");
        let over = [10, 0, 9, 1, b'x', 9, 1, 0xff, 0xff, 0xff, 0xff, 0x7f, 0];
        assert_eq!(path_at_bedrock_network(&over, over.len()), "x");
        // Non-empty End list / unknown element type stop at the list.
        let end_list = [10, 0, 0, 9, 1, 0, b'x', 0, 1, 0, 0, 0, 0];
        assert_eq!(path_at_bedrock_named(&end_list, end_list.len()), "x");
    }

    #[test]
    fn path_at_stops_at_an_unreadable_compound_key() {
        // A key that is not valid in the root's encoding is where the
        // reader stopped; it cannot be named, so the path is the
        // compound holding it, never a later sibling walked past it.
        // Java: root compound, a String entry whose key is 0xff.
        let java = [10, 8, 0, 1, 0xff, 0, 1, b'x', 0];
        assert_eq!(path_at(&java, java.len()), "<root>");
        // Bedrock named: root compound "", same entry, LE lengths.
        let bedrock = [10, 0, 0, 8, 1, 0, 0xff, 1, 0, b'x', 0];
        assert_eq!(path_at_bedrock_named(&bedrock, bedrock.len()), "<root>");
        // A Bedrock root name is validated too (unlike the Java file
        // root's, skipped unread): an invalid one stops at the root.
        let root_name = [10, 1, 0, 0xff, 0];
        assert_eq!(
            path_at_bedrock_named(&root_name, root_name.len()),
            "<root>"
        );
    }

    #[test]
    fn largest_parts_counts_java_mixed_list_wrappers() {
        // The Java writer wraps every non-compound element of a mixed
        // list in a synthetic sole-`""` compound (4 bytes), and a
        // sole-`""` compound element even of an all-compound list; the
        // parts and totals must carry those bytes, not size the list
        // as if it were Bedrock-homogeneous.
        let mixed = Tag::List(vec![Tag::Int(1), Tag::ByteArray(vec![0; 5000])]);
        assert_eq!(
            largest_parts(&mixed, 5),
            [("[1]".into(), 5008), ("[0]".into(), 8)]
        );
        let bytes = write_network(&mixed, Limits::default()).unwrap();
        assert_eq!(bytes.len() - 1, 5 + 8 + 5008);
        // Ten sole-`""` compounds: each element is 5 (compound) + 104
        // (array) + 4 (wrapper), so the list part is 5 + 10 * 113.
        let sole = Tag::compound([(
            "x",
            Tag::List(
                (0..10)
                    .map(|_| Tag::compound([("", Tag::ByteArray(vec![0; 100]))]))
                    .collect(),
            ),
        )]);
        assert_eq!(largest_parts(&sole, 5)[0], ("x".into(), 5 + 10 * 113));
        // Bedrock never wraps: the same mixed list sizes unwrapped.
        assert_eq!(
            largest_parts_bedrock(&mixed, 5),
            [("[1]".into(), 5004), ("[0]".into(), 4)]
        );
    }

    #[test]
    fn largest_parts_renders_only_the_retained_paths() {
        // Sizing keeps paths as borrowed steps and renders only the
        // retained top `n`: past the prune threshold, the winners'
        // quoted-key and index paths must still come out exact.
        let mut entries: Vec<(JavaString, Tag)> = (0..5000)
            .map(|i| {
                (
                    JavaString(format!("k{i}").encode_utf16().collect()),
                    Tag::Int(i),
                )
            })
            .collect();
        entries.push((
            JavaString("a b".encode_utf16().collect()),
            Tag::ByteArray(vec![0; 5000]),
        ));
        entries.push((
            JavaString("list".encode_utf16().collect()),
            Tag::List(vec![Tag::ByteArray(vec![0; 4000])]),
        ));
        let tag = Tag::compound(entries);
        assert_eq!(
            largest_parts(&tag, 2),
            [
                ("\"a b\"".to_owned(), 5004),
                ("list[0]".to_owned(), 4004),
            ]
        );
    }

    #[test]
    fn largest_parts_names_an_empty_root_container() {
        // A root container yields to its children; with none (or only
        // zero-size End values) the report must still name its header
        // bytes instead of coming back empty.
        assert_eq!(
            largest_parts(&Tag::compound([] as [(&str, Tag); 0]), 5),
            [("<root>".into(), 1)]
        );
        assert_eq!(largest_parts(&Tag::List(vec![]), 5), [("<root>".into(), 5)]);
        assert_eq!(
            largest_parts_bedrock_network(&Tag::List(vec![]), 5),
            [("<root>".into(), 2)]
        );
        assert_eq!(
            largest_parts(&Tag::compound([("a", Tag::End)]), 5),
            [("<root>".into(), 5)]
        );
        // A root End has no payload bytes to name.
        assert!(largest_parts(&Tag::End, 5).is_empty());
    }

    #[test]
    fn path_at_steps_over_a_fixed_scalar_list_to_a_later_sibling() {
        // A whole fixed-size list before the target is skipped in one
        // step; the sibling past it and an element inside it must
        // still be named exactly as the per-element walk named them.
        let tag = Tag::compound([
            ("x", Tag::List((0..1000).map(|i| Tag::Long(i)).collect())),
            ("y", Tag::ByteArray(vec![0; 5000])),
        ]);
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(path_at(&bytes, bytes.len() - 2500), "y");
        // Root, `x` entry header (type+name), list header, then the
        // 500th Long's first byte.
        assert_eq!(path_at(&bytes, 1 + 4 + 5 + 500 * 8), "x[500]");
        for network in [false, true] {
            let bytes = if network {
                tag.to_bedrock_network_bytes("", Limits::default()).unwrap()
            } else {
                tag.to_bedrock_bytes("", Limits::default()).unwrap()
            };
            let path = if network {
                path_at_bedrock_network(&bytes, bytes.len() - 2500)
            } else {
                path_at_bedrock_named(&bytes, bytes.len() - 2500)
            };
            assert_eq!(path, "y", "network={network}");
        }
        // Bedrock-network Short/Float/Double lists are fixed-size too
        // (only Int/Long are varints there): same sibling naming.
        let tag = Tag::compound([
            ("x", Tag::List((0..1000).map(|i| Tag::Short(i as i16)).collect())),
            ("y", Tag::ByteArray(vec![0; 5000])),
        ]);
        let bytes = tag.to_bedrock_network_bytes("", Limits::default()).unwrap();
        assert_eq!(path_at_bedrock_network(&bytes, bytes.len() - 2500), "y");
    }

    #[test]
    fn largest_parts_sizes_fixed_arrays_by_multiplication() {
        // Java / Bedrock-named IntArray and LongArray: count prefix
        // plus 4/8 bytes per element, however large the array.
        let ints = Tag::IntArray(vec![7; 100_000]);
        assert_eq!(largest_parts(&ints, 5), [("<root>".into(), 4 + 400_000)]);
        assert_eq!(
            largest_parts_bedrock(&ints, 5),
            [("<root>".into(), 4 + 400_000)]
        );
        let longs = Tag::LongArray(vec![7; 100_000]);
        assert_eq!(largest_parts(&longs, 5), [("<root>".into(), 4 + 800_000)]);
        assert_eq!(
            largest_parts_bedrock(&longs, 5),
            [("<root>".into(), 4 + 800_000)]
        );
        // Bedrock-network still sums per-element varints (7 zigzags
        // to 14, one byte; the count 100_000 zigzags to 200_000,
        // three bytes).
        assert_eq!(
            largest_parts_bedrock_network(&ints, 5),
            [("<root>".into(), 3 + 100_000)]
        );
        assert_eq!(
            largest_parts_bedrock_network(&longs, 5),
            [("<root>".into(), 3 + 100_000)]
        );
    }
}
