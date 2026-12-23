//! `Util.parseAndValidateUntrustedUri`: `new URI(uri)` (java.net.URI's
//! RFC 2396 parser), then a scheme of `http` or `https`. The messages are
//! `URISyntaxException.getMessage`: `reason at index N: input`, or
//! `reason: input` for the protocol checks.
//!
//! Bedrock wiring (single owner of untrusted-URI validation on this
//! path): `component::untrusted_uri` calls `parse_untrusted_uri` for a
//! click event's `open_url`; `component::decode` therefore refuses a
//! component whose URL vanilla refuses, so `component::bedrock_plain_text`
//! returns such a component verbatim instead of flattening it, and the
//! Bedrock command engine in `src/commands.rs` (`/tellraw`, `/titleraw`,
//! `/title`, scoreboard/team/bossbar names) emits that text. No local
//! scheme-only check remains on this path.
//!
//! Visibility audit (grep of `src/` + `crates/`, 2026-12-17): this
//! module exposes no `pub` surface to demote — `lib.rs` declares it
//! `mod uri;` (private) and its sole item is
//! `pub(crate) fn parse_untrusted_uri`, the narrowest visibility its
//! one production caller (`component::untrusted_uri`, reached from
//! `src/commands.rs` via `component::bedrock_plain_text` ->
//! `component::decode`) allows. Nothing here is vendored-only or
//! caller-less, so no demotion applies; do not widen to `pub`.

/// java.net.URI's character classes, as ASCII bit masks folded into
/// one shared table: `scan` tests every character, and a table lookup
/// beats both the linear `str::contains` searches over the
/// mark/reserved/punctuation sets and a variable `u128` shift per
/// character. Each class owns one bit of every ASCII entry.
const fn mask(chars: &[u8]) -> u128 {
    let mut mask = 0u128;
    let mut i = 0;
    while i < chars.len() {
        mask |= 1u128 << chars[i];
        i += 1;
    }
    mask
}
const fn alphanum_mask() -> u128 {
    let mut mask = 0u128;
    let mut c = b'0';
    while c <= b'9' {
        mask |= 1u128 << c;
        c += 1;
    }
    let mut c = b'a';
    while c <= b'z' {
        mask |= 1u128 << c;
        c += 1;
    }
    let mut c = b'A';
    while c <= b'Z' {
        mask |= 1u128 << c;
        c += 1;
    }
    mask
}
const ALPHANUM: u128 = alphanum_mask();
const MARK: u128 = mask(b"-_.!~*'()");
const RESERVED: u128 = mask(b";/?:@&=+$,[]");
/// The `unreserved` set (alphanumerics and the marks).
const UNRESERVED: u128 = ALPHANUM | MARK;
#[derive(Clone, Copy)]
struct Class {
    /// This class's bit in `CLASS_TABLE`.
    bit: u8,
    /// `L_ESCAPED`: `%XX` and the non-ASCII "other" characters.
    escaped: bool,
}
/// Only `URIC` (opaque part, query, fragment) carries the full
/// `reserved` set: java.net.URI's `L_PATH`/`L_REG_NAME`/`L_SERVER` are
/// `unreserved | escaped` plus their own punctuation, so `[`/`]`/`?`
/// must not leak into path, authority or user info through inheritance.
const URIC_MASK: u128 = UNRESERVED | RESERVED;
const PATH_MASK: u128 = UNRESERVED | mask(b":@&=+$,;/");
const SCHEME_MASK: u128 = ALPHANUM | mask(b"+-.");
const REG_NAME_MASK: u128 = UNRESERVED | mask(b"$,;:@&=+");
/// `%` is a plain server character here: escape pairs are only
/// validated by the registry (`REG_NAME`) scan in `authority`, so a
/// malformed escape never masks the server parser's own error.
const SERVER_MASK: u128 = UNRESERVED | mask(b";:&=+$,.@[]%");
/// `parseUserInfo`'s class: like `SERVER`, but no brackets (or `@`).
const USER_INFO_MASK: u128 = UNRESERVED | mask(b";:&=+$,");
/// The class masks in bit order: entry `c` of `CLASS_TABLE` has bit
/// `i` set exactly when ASCII `c` belongs to `CLASS_MASKS[i]`.
const CLASS_MASKS: [u128; 6] = [
    URIC_MASK,
    PATH_MASK,
    SCHEME_MASK,
    REG_NAME_MASK,
    SERVER_MASK,
    USER_INFO_MASK,
];
const CLASS_TABLE: [u8; 128] = {
    let mut table = [0u8; 128];
    let mut c = 0;
    while c < 128 {
        let mut i = 0;
        while i < CLASS_MASKS.len() {
            if (CLASS_MASKS[i] >> c) & 1 != 0 {
                table[c] |= 1 << i;
            }
            i += 1;
        }
        c += 1;
    }
    table
};
const URIC: Class = Class {
    bit: 1 << 0,
    escaped: true,
};
const PATH: Class = Class {
    bit: 1 << 1,
    escaped: true,
};
const SCHEME: Class = Class {
    bit: 1 << 2,
    escaped: false,
};
const REG_NAME: Class = Class {
    bit: 1 << 3,
    escaped: true,
};
const SERVER: Class = Class {
    bit: 1 << 4,
    escaped: true,
};
const USER_INFO: Class = Class {
    bit: 1 << 5,
    escaped: true,
};

/// The input's chars, indexed as java.net.URI indexes them. A typical
/// URI fits the stack buffer, so validating one allocates nothing;
/// only a longer input spills to the heap.
enum Chars {
    Stack { buf: [char; 96], len: usize },
    Heap(Vec<char>),
}

impl Chars {
    fn collect(input: &str) -> Self {
        // The common case is pure ASCII: widening bytes skips the
        // UTF-8 decoder entirely (`is_ascii` is a vectorised scan).
        if input.is_ascii() {
            let bytes = input.as_bytes();
            if bytes.len() > 96 {
                return Self::Heap(bytes.iter().map(|&b| b as char).collect());
            }
            let mut buf = ['\0'; 96];
            for (dst, &b) in buf.iter_mut().zip(bytes) {
                *dst = b as char;
            }
            return Self::Stack {
                buf,
                len: bytes.len(),
            };
        }
        let mut buf = ['\0'; 96];
        let mut len = 0;
        let mut iter = input.chars();
        for c in &mut iter {
            if len == buf.len() {
                let mut heap = Vec::with_capacity(input.len());
                heap.extend_from_slice(&buf);
                heap.push(c);
                heap.extend(iter);
                return Self::Heap(heap);
            }
            buf[len] = c;
            len += 1;
        }
        Self::Stack { buf, len }
    }
}

impl std::ops::Deref for Chars {
    type Target = [char];

    fn deref(&self) -> &[char] {
        match self {
            Self::Stack { buf, len } => &buf[..*len],
            Self::Heap(chars) => chars,
        }
    }
}

struct Parser<'a> {
    input: &'a str,
    chars: Chars,
}

impl Parser<'_> {
    /// `URISyntaxException(input, reason, index)`. Java's index counts UTF-16
    /// units; the inputs that reach it are almost always ASCII.
    fn fail(&self, reason: &str, p: usize) -> String {
        let index: usize = self.chars[..p].iter().map(|c| c.len_utf16()).sum();
        format!("{reason} at index {index}: {}", self.input)
    }
    /// `fail` for the `Illegal character in ...` reasons, formatted in
    /// one allocation instead of building the reason first.
    fn fail_illegal(&self, what: &str, p: usize) -> String {
        let index: usize = self.chars[..p].iter().map(|c| c.len_utf16()).sum();
        format!("Illegal character in {what} at index {index}: {}", self.input)
    }
    fn at(&self, p: usize, c: char) -> bool {
        self.chars.get(p) == Some(&c)
    }
    /// `scan(start, end, chars)`: the first stop character, else `end`.
    fn find(&self, start: usize, end: usize, is_stop: impl Fn(char) -> bool) -> usize {
        self.chars[start..end]
            .iter()
            .position(|&c| is_stop(c))
            .map_or(end, |d| start + d)
    }
    fn matches(c: char, class: Class) -> bool {
        let c = c as u32;
        c < 128 && CLASS_TABLE[c as usize] & class.bit != 0
    }
    /// `scan(start, n, lowMask, highMask)` with `scanEscape`.
    fn scan(&self, start: usize, end: usize, class: Class) -> Result<usize, String> {
        let chars = &self.chars[start..end];
        let mut p = 0;
        while p < chars.len() {
            let c = chars[p];
            if Self::matches(c, class) {
                p += 1;
                continue;
            }
            if class.escaped {
                if c == '%' {
                    let hex = |q: usize| q < chars.len() && chars[q].is_ascii_hexdigit();
                    if hex(p + 1) && hex(p + 2) {
                        p += 3;
                        continue;
                    }
                    return Err(self.fail("Malformed escape pair", start + p));
                }
                // `scanEscape` allows only `c > 128` (so U+0080 itself
                // is illegal). Single owner: `Character.isSpaceChar` /
                // `isISOControl` in horizon-core.
                if c as u32 > 128
                    && !horizon_core::java_character::char_is_space_char(c)
                    && !horizon_core::java_character::char_is_iso_control(c)
                {
                    p += 1;
                    continue;
                }
            }
            break;
        }
        Ok(start + p)
    }
    fn check(&self, start: usize, end: usize, class: Class, what: &str) -> Result<(), String> {
        let p = self.scan(start, end, class)?;
        if p < end {
            return Err(self.fail_illegal(what, p));
        }
        Ok(())
    }
    /// `check` fused with the delimiter search that used to bound it
    /// (`find` then `check` scanned the segment twice): validate from
    /// `start` until a delimiter or the end, returning the delimiter's
    /// index. The first illegal character / malformed escape is the
    /// same one the two passes reported. No per-character delimiter
    /// test is needed in the scan: at every call site the delimiter
    /// (`#`, or `?`/`#` for the path) belongs to no scanned class, is
    /// not `%`, a hex digit or non-ASCII, so the class scan stops at
    /// it anyway and an escape pair cannot legally cross it; the
    /// delimiter is only recognised at the stopping point below.
    fn check_until(
        &self,
        start: usize,
        class: Class,
        what: &str,
        is_delim: impl Fn(char) -> bool,
    ) -> Result<usize, String> {
        let n = self.chars.len();
        let p = self.scan(start, n, class)?;
        if p < n && !is_delim(self.chars[p]) {
            return Err(self.fail_illegal(what, p));
        }
        Ok(p)
    }
    /// Returns the scheme's end index (it always starts at 0), so the
    /// caller compares it in place instead of collecting a `String`.
    fn parse(&self) -> Result<Option<usize>, String> {
        let n = self.chars.len();
        // scan(0, n, "/?#", ":"): a scheme ends at the first `:` before any
        // of `/?#`.
        let mut colon = None;
        for (p, &c) in self.chars.iter().enumerate() {
            match c {
                ':' => {
                    colon = Some(p);
                    break;
                }
                '/' | '?' | '#' => break,
                _ => {}
            }
        }
        let mut scheme = None;
        let mut p = match colon {
            Some(0) => return Err(self.fail("Expected scheme name", 0)),
            Some(c) => {
                if !self.chars[0].is_ascii_alphabetic() {
                    return Err(self.fail("Illegal character in scheme name", 0));
                }
                self.check(1, c, SCHEME, "scheme name")?;
                scheme = Some(c);
                let p = c + 1;
                if self.at(p, '/') {
                    self.hierarchical(p)?
                } else {
                    let q = self.check_until(p, URIC, "opaque part", |c| c == '#')?;
                    if q <= p {
                        return Err(self.fail("Expected scheme-specific part", p));
                    }
                    q
                }
            }
            None => self.hierarchical(0)?,
        };
        if self.at(p, '#') {
            self.check(p + 1, n, URIC, "fragment")?;
            p = n;
        }
        if p < n {
            // java.net.URI: `fail("end of URI", p)`, not "Expected ...".
            return Err(self.fail("end of URI", p));
        }
        Ok(scheme)
    }
    fn hierarchical(&self, start: usize) -> Result<usize, String> {
        let n = self.chars.len();
        let mut p = start;
        if self.at(p, '/') && self.at(p + 1, '/') {
            p += 2;
            let q = self.find(p, n, |c| matches!(c, '/' | '?' | '#'));
            if q > p {
                p = self.authority(p, q)?;
            } else if q >= n {
                return Err(self.fail("Expected authority", p));
            }
        }
        p = self.check_until(p, PATH, "path", |c| matches!(c, '?' | '#'))?;
        if self.at(p, '?') {
            p = self.check_until(p + 1, URIC, "query", |c| c == '#')?;
        }
        Ok(p)
    }
    /// `parseAuthority`, in java.net.URI's order: try a server-based
    /// authority first (`parseServer`: user info, IPv6/IPv4/hostname, port);
    /// on failure fall back to a registry-based authority (any `reg_name`,
    /// so e.g. an overflowing port or a numeric last label still parses,
    /// with no host). The registry fallback failing too reports the server
    /// error when every character was a server character, else
    /// `Illegal character in authority` at `qreg`, where the registry
    /// scan stopped (JDK 25 `parseAuthority`: `serverChars ? q : qreg`,
    /// not the authority's start). A malformed escape pair found by the
    /// registry scan is reported ahead of the server error.
    fn authority(&self, p: usize, n: usize) -> Result<usize, String> {
        // The server-character scan only decides which error the
        // registry fallback reports, so it runs only once the server
        // parse has failed; the common authority never pays for it.
        // (It cannot error itself: `%` is a server character, so its
        // escape validation is unreachable.)
        let server_err = match self.server(p, n) {
            Ok(()) => return Ok(n),
            Err(e) => e,
        };
        let server_end = self.scan(p, n, SERVER)?;
        let server_chars = server_end == n;
        if self.at(p, ']') {
            // A leading `]` makes java.net.URI validate the escape pairs
            // in the server-character prefix ahead of the server error.
            let mut q = p;
            while q < server_end {
                if self.chars[q] == '%' {
                    let hex = |r: usize| r < server_end && self.chars[r].is_ascii_hexdigit();
                    if !(hex(q + 1) && hex(q + 2)) {
                        return Err(self.fail("Malformed escape pair", q));
                    }
                    q += 3;
                } else {
                    q += 1;
                }
            }
        }
        let qreg = self.scan(p, n, REG_NAME)?;
        if qreg == n {
            return Ok(n);
        }
        if server_chars {
            return Err(server_err);
        }
        Err(self.fail("Illegal character in authority", qreg))
    }
    /// `parseIPv4Address` (non-strict): a dotted quad of byte-valued digit
    /// runs (leading zeroes allowed), followed by `:` or the authority end.
    fn ipv4(&self, start: usize, n: usize) -> Option<usize> {
        let m = self.find(start, n, |c| !(c.is_ascii_digit() || c == '.'));
        if m <= start {
            return None;
        }
        let mut p = start;
        for part in 0..4 {
            let mut value: u32 = 0;
            let digits = p;
            while p < m && self.chars[p].is_ascii_digit() {
                if value <= 255 {
                    value = value * 10 + self.chars[p] as u32 - '0' as u32;
                }
                p += 1;
            }
            // java.net.URI's `scanByte` is `Integer.parseInt` plus a
            // byte check: leading zeroes are unlimited (`0001` is a
            // legal element), only the value must fit a byte.
            if p == digits || value > 255 {
                return None;
            }
            if part < 3 {
                if !self.at(p, '.') || p >= m {
                    return None;
                }
                p += 1;
            }
        }
        if p < m || (p < n && !self.at(p, ':')) {
            return None;
        }
        Some(p)
    }
    /// `parseHostname`: dot-separated labels, the last starting with a
    /// letter unless it is the only label.
    fn hostname(&self, start: usize, n: usize) -> Result<usize, String> {
        let mut p = start;
        let mut last = None;
        loop {
            let q = self.find(p, n, |c| !c.is_ascii_alphanumeric());
            if q <= p {
                break;
            }
            last = Some(p);
            p = q;
            let q = self.find(p, n, |c| !(c.is_ascii_alphanumeric() || c == '-'));
            if q > p {
                if self.chars[q - 1] == '-' {
                    return Err(self.fail("Illegal character in hostname", q - 1));
                }
                p = q;
            }
            if !self.at(p, '.') {
                break;
            }
            p += 1;
            if p >= n {
                break;
            }
        }
        if p < n && !self.at(p, ':') {
            return Err(self.fail("Illegal character in hostname", p));
        }
        let Some(last) = last else {
            return Err(self.fail("Expected hostname", start));
        };
        if last > start && !self.chars[last].is_ascii_alphabetic() {
            return Err(self.fail("Illegal character in hostname", last));
        }
        Ok(p)
    }
    /// `parseServer`: optional user info, then an IPv6 literal, an IPv4
    /// address or a hostname, then an optional port.
    fn server(&self, start: usize, n: usize) -> Result<(), String> {
        let mut p = start;
        let at = self.find(p, n, |c| c == '@');
        if at < n {
            self.check(p, at, USER_INFO, "user info")?;
            p = at + 1;
        }
        if !self.at(p, '[') {
            p = match self.ipv4(p, n) {
                Some(q) => q,
                None => self.hostname(p, n)?,
            };
            return self.port(p, n);
        }
        p += 1;
        let close = self.find(p, n, |c| c == ']');
        if close >= n {
            return Err(self.fail("Expected closing bracket for IPv6 address", n));
        }
        // An IPv6 literal may carry a `%scope` after the address; the address
        // is parsed (and refused) before the scope is looked at. Both are
        // slices of `chars`: collecting them allocated per literal.
        let pct = self.find(p, close, |c| c == '%');
        let has_pct = pct < close;
        let address_end = if has_pct { pct } else { close };
        if address_end == p && has_pct {
            return Err(self.fail("Malformed IPv6 address", p));
        }
        self.ipv6(p, &self.chars[p..address_end])?;
        if has_pct {
            let scope = &self.chars[pct + 1..close];
            // `scope id expected` carries no index in java.net.URI.
            if scope.is_empty() {
                return Err(format!("scope id expected: {}", self.input));
            }
            for (i, c) in scope.iter().enumerate() {
                if !(c.is_ascii_alphanumeric() || *c == '.' || *c == '_') {
                    return Err(self.fail("Illegal character in scope id", pct + 1 + i));
                }
            }
        }
        self.port(close + 1, n)
    }

    /// `parseIPv6Reference`: hex groups of 1-4 digits, at most one `::`
    /// compression, and an optional dotted-quad tail whose elements are
    /// byte-valued digit runs (leading zeroes unlimited, so
    /// `::ffff:0001.2.3.4` parses -- unlike Rust's `Ipv6Addr`). The
    /// failure reasons are java.net.URI's own, at its own indexes: an
    /// empty literal expects the closing bracket, a second `::` or a
    /// non-hex group after `::` expects hex digits or an IPv4 address, a
    /// missing group after a single `:` expects digits, an over-long
    /// hex run is too long, a bad quad is a malformed (or expected)
    /// IPv4 address, and the byte-count failures are too long / too
    /// short / malformed (a `::` that would compress nothing).
    fn ipv6(&self, start: usize, a: &[char]) -> Result<(), String> {
        let n = a.len();
        let malformed = |off: usize| self.fail("Malformed IPv6 address", start + off);
        if n == 0 {
            return Err(self.fail("Expected closing bracket for IPv6 address", start));
        }
        let mut bytes = 0usize;
        let mut compressed = false;
        let mut i = 0usize;
        // The group right after a `::` reports a missing/non-hex group
        // differently from one after a single `:`.
        let mut after_compression = false;
        if a[0] == ':' {
            if n < 2 || a[1] != ':' {
                return Err(malformed(0));
            }
            compressed = true;
            after_compression = true;
            i = 2;
            if i == n {
                return Ok(());
            }
        }
        loop {
            let group = i;
            while i < n && a[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i < n && a[i] == '.' {
                if i == group {
                    if group == 0 {
                        return Err(malformed(0));
                    }
                    if after_compression {
                        // A leading dot after `::` is a malformed IPv4
                        // tail only when the rest is digits and dots;
                        // any other junk is not an IPv4 address at all
                        // (`[::.ff]`, `[::.1.2.3.4x]`).
                        if a[group..]
                            .iter()
                            .any(|c| !(c.is_ascii_digit() || *c == '.'))
                        {
                            return Err(self.fail(
                                "Expected hex digits or IPv4 address",
                                start + group,
                            ));
                        }
                        return Err(self.fail("Malformed IPv4 address", start + group));
                    }
                    return Err(self.fail(
                        "Expected digits for an IPv6 address",
                        start + group,
                    ));
                }
                // Dotted-quad tail: only after a hex group or `::`, never
                // as the whole address.
                if bytes == 0 && !compressed {
                    return Err(malformed(group));
                }
                // `scanIPv4Address(strict)`: the whole tail must be
                // digits and dots before any element is checked, so a
                // hex letter, a following group or any other junk makes
                // the tail not-an-IPv4-address at its start, ahead of
                // element value/emptiness errors.
                if a[group..]
                    .iter()
                    .any(|c| !(c.is_ascii_digit() || *c == '.'))
                {
                    return Err(self.fail(
                        if compressed {
                            "Expected hex digits or IPv4 address"
                        } else {
                            "Expected IPv4 address"
                        },
                        start + group,
                    ));
                }
                let mut elem = group;
                for part in 0..4 {
                    let digits = elem;
                    let mut value: u32 = 0;
                    // `scanByte` is `Integer.parseInt` plus a byte check,
                    // and the strict tail scan does not catch its
                    // `NumberFormatException`: an element past `i32::MAX`
                    // escapes `new URI` (and `parseAndValidateUntrustedUri`,
                    // which only catches `URISyntaxException`) instead of
                    // reporting a malformed IPv4 address. Bedrock
                    // harmonization: surface that exception's message as
                    // the error, so the caller still refuses the component
                    // rather than crashing. The index is the digit at
                    // which the accumulated value first overflows.
                    let mut parsed: i64 = 0;
                    let mut overflow_at = None;
                    while elem < n && a[elem].is_ascii_digit() {
                        let digit = a[elem] as u32 - '0' as u32;
                        if value <= 255 {
                            value = value * 10 + digit;
                        }
                        if overflow_at.is_none() {
                            parsed = parsed * 10 + i64::from(digit);
                            if parsed > i64::from(i32::MAX) {
                                overflow_at = Some(elem - digits);
                            }
                        }
                        elem += 1;
                    }
                    if let Some(index) = overflow_at {
                        let element: String = a[digits..elem].iter().collect();
                        return Err(format!("Error at index {index} in: \"{element}\""));
                    }
                    if elem == digits {
                        // Empty element, or a non-digit where a digit
                        // belongs (a letter makes the whole tail
                        // not-an-IPv4-address at its start).
                        if elem < n && a[elem] != '.' && a[elem] != ':' {
                            return Err(self.fail(
                                "Expected hex digits or IPv4 address",
                                start + group,
                            ));
                        }
                        return Err(self.fail("Malformed IPv4 address", start + digits));
                    }
                    if value > 255 {
                        return Err(self.fail("Malformed IPv4 address", start + digits));
                    }
                    if part < 3 {
                        if elem >= n {
                            return Err(self.fail("Malformed IPv4 address", start + elem));
                        }
                        if a[elem] != '.' {
                            return Err(self.fail(
                                "Expected hex digits or IPv4 address",
                                start + group,
                            ));
                        }
                        elem += 1;
                    }
                }
                // Only a further dotted segment can follow here (any
                // other junk was refused above): malformed at the dot.
                if elem < n {
                    return Err(self.fail("Malformed IPv4 address", start + elem));
                }
                bytes += 4;
                break;
            }
            if i == group {
                if group == 0 {
                    return Err(malformed(0));
                }
                if after_compression {
                    return Err(self.fail(
                        "Expected hex digits or IPv4 address",
                        start + group,
                    ));
                }
                return Err(self.fail(
                    "Expected digits for an IPv6 address",
                    start + group,
                ));
            }
            if i - group > 4 {
                return Err(self.fail(
                    "IPv6 hexadecimal digit sequence too long",
                    start + group,
                ));
            }
            bytes += 2;
            after_compression = false;
            if i == n {
                break;
            }
            if a[i] != ':' {
                return Err(malformed(0));
            }
            if i + 1 < n && a[i + 1] == ':' {
                if compressed {
                    return Err(self.fail(
                        "Expected hex digits or IPv4 address",
                        start + i + 1,
                    ));
                }
                compressed = true;
                after_compression = true;
                i += 2;
                if i == n {
                    break;
                }
                continue;
            }
            i += 1;
        }
        if bytes > 16 {
            return Err(self.fail("IPv6 address too long", start));
        }
        if !compressed && bytes < 16 {
            return Err(self.fail("IPv6 address too short", start));
        }
        if compressed && bytes == 16 {
            return Err(malformed(0));
        }
        Ok(())
    }
    /// `parseServer`'s port tail: nothing, or `:` then digits fitting an
    /// `int` (an empty port is allowed). java.net.URI `checkChars`es the
    /// whole tail as digits before `Integer.parseInt`, so a non-digit is
    /// `Illegal character in port number` even after an overflowing digit
    /// run; only an all-digit overflow is a malformed port.
    fn port(&self, mut p: usize, n: usize) -> Result<(), String> {
        if p >= n {
            return Ok(());
        }
        if !self.at(p, ':') {
            return Err(self.fail("Expected port number", p));
        }
        p += 1;
        let start = p;
        let mut port: i64 = 0;
        let mut overflow = false;
        while p < n && self.chars[p].is_ascii_digit() {
            if !overflow {
                port = port * 10 + i64::from(self.chars[p] as u32 - '0' as u32);
                overflow = port > i64::from(i32::MAX);
            }
            p += 1;
        }
        if p < n {
            return Err(self.fail("Illegal character in port number", p));
        }
        if overflow {
            return Err(self.fail("Malformed port number", start));
        }
        Ok(())
    }
}

/// `Util.parseAndValidateUntrustedUri` as `ExtraCodecs.UNTRUSTED_URI` reports
/// it: `Err` holds the exception's message.
pub(crate) fn parse_untrusted_uri(uri: &str) -> Result<(), String> {
    let parser = Parser {
        input: uri,
        chars: Chars::collect(uri),
    };
    // ALLOWED_UNTRUSTED_LINK_PROTOCOLS, scheme.toLowerCase(Locale.ROOT):
    // the scheme is `chars[..end]`, compared in place (it is ASCII-only,
    // so ASCII case folding is the ROOT-locale result).
    let scheme_is = |end: usize, name: &str| {
        end == name.len()
            && parser.chars[..end]
                .iter()
                .zip(name.bytes())
                .all(|(c, n)| c.eq_ignore_ascii_case(&(n as char)))
    };
    match parser.parse()? {
        None => Err(format!("Missing protocol in URI: {uri}: {uri}")),
        Some(end) if scheme_is(end, "https") || scheme_is(end, "http") => Ok(()),
        Some(_) => Err(format!("Unsupported protocol in URI: {uri}: {uri}")),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_untrusted_uri;

    #[test]
    fn brackets_only_belong_to_an_ipv6_authority() {
        // `[`/`]` are reserved: legal in query/fragment (URIC), illegal in
        // path, registry authority and user info. A bracketed authority
        // must reach the server parser instead of passing as a reg_name.
        assert!(parse_untrusted_uri("https://a.b/p?q=[x]#f[y]").is_ok());
        assert!(parse_untrusted_uri("http://user@[::1]:8080/p").is_ok());
        assert_eq!(
            parse_untrusted_uri("http://a.b/p[x]"),
            Err("Illegal character in path at index 12: http://a.b/p[x]".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://u[v]@[::1]/"),
            Err("Illegal character in user info at index 8: http://u[v]@[::1]/".into())
        );
        assert!(parse_untrusted_uri("http://a]b/").is_err());
        assert!(parse_untrusted_uri("http://a[b]/").is_err());
    }

    #[test]
    fn server_authority_then_registry_fallback() {
        // Server-based authorities parse through user info / IPv4 /
        // hostname / port; ones the server parser refuses but `reg_name`
        // accepts (overflowing or non-numeric port, numeric last label,
        // second `@`, underscore) still parse as registry-based, exactly
        // as java.net.URI falls back.
        assert!(parse_untrusted_uri("http://user@1.2.3.4:8080/p").is_ok());
        assert!(parse_untrusted_uri("http://a-b.c-d:/p").is_ok());
        assert!(parse_untrusted_uri("http://a.b:9999999999/").is_ok());
        assert!(parse_untrusted_uri("http://a.b:12a3/").is_ok());
        assert!(parse_untrusted_uri("http://1.2.3/").is_ok());
        assert!(parse_untrusted_uri("http://a@b@c/").is_ok());
        assert!(parse_untrusted_uri("http://a_b/").is_ok());
        // When the registry fallback fails too and every character was a
        // server character, the server parser's error is the one reported;
        // a non-server character reports the authority at the registry
        // scan's stopping point instead.
        assert_eq!(
            parse_untrusted_uri("http://a]b/"),
            Err("Illegal character in hostname at index 8: http://a]b/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://a-.b]/"),
            Err("Illegal character in hostname at index 8: http://a-.b]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://1.2.3.4x]/"),
            Err("Illegal character in hostname at index 15: http://1.2.3.4x]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://a b"),
            Err("Illegal character in authority at index 8: http://a b".into())
        );
        // `parseAuthority` scans the registry name (and, for a leading
        // `]`, the server characters) with escapes enabled before the
        // server error is reported, so a malformed escape pair wins over
        // the hostname error it follows.
        assert_eq!(
            parse_untrusted_uri("http://a-.b%zz/"),
            Err("Malformed escape pair at index 11: http://a-.b%zz/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://]%zz/"),
            Err("Malformed escape pair at index 8: http://]%zz/".into())
        );
        // The port tail is digit-checked before it is parsed as an
        // `int`: a non-digit after an overflowing run is the illegal
        // character, not a malformed port.
        assert_eq!(
            parse_untrusted_uri("http://[::1]:9999999999x/"),
            Err("Illegal character in port number at index 23: http://[::1]:9999999999x/".into())
        );
    }

    #[test]
    fn ipv6_reference_follows_java_not_rust() {
        // Dotted-quad tail: leading zeroes (unlimited) parse, as
        // java.net.URI's non-strict IPv4 does; Rust's Ipv6Addr would
        // refuse these.
        assert!(parse_untrusted_uri("http://[::ffff:01.2.3.4]/").is_ok());
        assert!(parse_untrusted_uri("http://[::ffff:0001.2.3.4]/").is_ok());
        assert!(parse_untrusted_uri("http://[1:2:3:4:5:6:1.2.3.4]/").is_ok());
        assert!(parse_untrusted_uri("http://[::1.2.3.4]/").is_ok());
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:000256.2.3.4]/"),
            Err("Malformed IPv4 address at index 15: http://[::ffff:000256.2.3.4]/".into())
        );
        // java.net.URI's own IPv6 failure reasons and indexes.
        assert_eq!(
            parse_untrusted_uri("http://[]/"),
            Err("Expected closing bracket for IPv6 address at index 8: http://[]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[1::2::3]/"),
            Err("Expected hex digits or IPv4 address at index 13: http://[1::2::3]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[12345::]/"),
            Err("IPv6 hexadecimal digit sequence too long at index 8: http://[12345::]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[1:g]/"),
            Err("Expected digits for an IPv6 address at index 10: http://[1:g]/".into())
        );
        // Byte-count failures carry java.net.URI's own reasons.
        assert_eq!(
            parse_untrusted_uri("http://[1:2:3]/"),
            Err("IPv6 address too short at index 8: http://[1:2:3]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[1:2:3:4:5:6:7:8:9]/"),
            Err("IPv6 address too long at index 8: http://[1:2:3:4:5:6:7:8:9]/".into())
        );
        // A `::` that would compress nothing, a second `::`, an empty
        // group and an over-long hex group are malformed.
        for url in [
            "http://[1::2:3:4:5:6:7:8]/",
            "http://[1::2::3]/",
            "http://[:1:2:3:4:5:6:7]/",
            "http://[12345::]/",
            "http://[1.2.3.4::]/",
        ] {
            assert!(parse_untrusted_uri(url).is_err(), "{url}");
        }
    }

    #[test]
    fn scheme_and_protocol_checks() {
        assert!(parse_untrusted_uri("HTTPS://a.b/").is_ok());
        assert!(parse_untrusted_uri("file:///etc/passwd").is_err());
        assert!(parse_untrusted_uri("a.b").is_err());
        assert!(parse_untrusted_uri("http://a b").is_err());
        // `scanEscape` allows only `c > 128`: U+0080 is illegal in a
        // path, a visible non-ASCII letter is not.
        assert_eq!(
            parse_untrusted_uri("http://a.b/\u{80}"),
            Err("Illegal character in path at index 11: http://a.b/\u{80}".into())
        );
        assert!(parse_untrusted_uri("http://a.b/\u{e9}").is_ok());
        // `scanByte` has no three-digit limit: `0001` is a legal IPv4
        // element. A trailing `]` after the quad makes the non-strict
        // IPv4 scan fail over to the hostname scan, which refuses the
        // `]` itself.
        assert!(parse_untrusted_uri("http://0001.2.3.4/").is_ok());
        assert_eq!(
            parse_untrusted_uri("http://0001.2.3.4]/"),
            Err("Illegal character in hostname at index 17: http://0001.2.3.4]/".into())
        );
        // A strict dotted-quad tail with any non-digit/dot junk is
        // not an IPv4 address at all, ahead of element errors, and a
        // compressed tail names hex digits too.
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:256.2.3.4x]/"),
            Err(
                "Expected hex digits or IPv4 address at index 15: http://[::ffff:256.2.3.4x]/"
                    .into()
            )
        );
        // A leading dot after `::`: digits/dots only is a malformed
        // IPv4 tail, any other junk is not an IPv4 address at all.
        assert_eq!(
            parse_untrusted_uri("http://[::.1.2.3.4]/"),
            Err("Malformed IPv4 address at index 10: http://[::.1.2.3.4]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[::.ff]/"),
            Err("Expected hex digits or IPv4 address at index 10: http://[::.ff]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[1:2::3:4:5:6:1.2.3.4:5]/"),
            Err(
                "Expected hex digits or IPv4 address at index 21: http://[1:2::3:4:5:6:1.2.3.4:5]/"
                    .into()
            )
        );
    }

    #[test]
    fn ipv6_tail_element_past_i32_is_number_format_not_malformed_ipv4() {
        // `scanByte`'s `Integer.parseInt` overflow escapes `new URI` as a
        // `NumberFormatException` (the strict tail scan catches only
        // `URISyntaxException`); its message names the digit at which the
        // value first overflows, in any element, leading zeroes included.
        // A merely-too-big byte that still fits an `int` stays a malformed
        // IPv4 address, and junk after the tail is refused before any
        // element is scanned, so no overflow is reported there.
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:9999999999.2.3.4]/"),
            Err("Error at index 9 in: \"9999999999\"".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[1:2:3:4:5:6:1.2.3.2147483648]/"),
            Err("Error at index 9 in: \"2147483648\"".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:0002147483648.2.3.4]/"),
            Err("Error at index 12 in: \"0002147483648\"".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:999999999.2.3.4]/"),
            Err("Malformed IPv4 address at index 15: http://[::ffff:999999999.2.3.4]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[::ffff:9999999999.2.3.4x]/"),
            Err(
                "Expected hex digits or IPv4 address at index 15: http://[::ffff:9999999999.2.3.4x]/"
                    .into()
            )
        );
        // The non-strict authority IPv4 scan catches the same overflow and
        // falls back to a registry authority, so this still parses.
        assert!(parse_untrusted_uri("http://9999999999.2.3.4/").is_ok());
    }

    #[test]
    fn illegal_authority_index_is_the_registry_scan_stop() {
        // JDK 25 `parseAuthority` fails with `serverChars ? q : qreg`:
        // when a non-server character keeps the server parser from being
        // attempted at all, the index is where the registry (`reg_name`)
        // scan stopped, which may be before the non-server character
        // itself (a `]` the registry scan cannot pass) and is only the
        // authority's start when the scan stops immediately.
        assert_eq!(
            parse_untrusted_uri("http://ab c"),
            Err("Illegal character in authority at index 9: http://ab c".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://a%20b c"),
            Err("Illegal character in authority at index 12: http://a%20b c".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://a]b c"),
            Err("Illegal character in authority at index 8: http://a]b c".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://]a b"),
            Err("Illegal character in authority at index 7: http://]a b".into())
        );
    }

    #[test]
    fn ipv6_scope_id_and_scheme_compare_in_place() {
        // Regression for the allocation-free scheme/scope handling: the
        // scheme is compared in place (case-insensitively, exact length)
        // and an IPv6 `%scope` is sliced, not collected, under
        // java.net.URI's scope-id rules (alphanumerics, `.`, `_` only;
        // the address is refused before the scope is looked at).
        assert!(parse_untrusted_uri("HtTpS://a.b/").is_ok());
        assert!(parse_untrusted_uri("http://[fe80::1%eth0]/").is_ok());
        assert!(parse_untrusted_uri("http://[fe80::1%en0.1_2]:8080/").is_ok());
        assert_eq!(
            parse_untrusted_uri("http://[fe80::1%eth-0]/"),
            Err("Illegal character in scope id at index 19: http://[fe80::1%eth-0]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[::1%]/"),
            Err("scope id expected: http://[::1%]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("http://[%eth0]/"),
            Err("Malformed IPv6 address at index 8: http://[%eth0]/".into())
        );
        assert_eq!(
            parse_untrusted_uri("httpsx://a.b/"),
            Err("Unsupported protocol in URI: httpsx://a.b/: httpsx://a.b/".into())
        );
    }

    #[test]
    fn mask_classes_and_stack_char_storage() {
        // The bit-mask classes keep each set's punctuation: marks and
        // the path punctuation parse in a path, the scheme punctuation
        // parses (then fails the protocol check, not the scheme scan),
        // and a reserved-only character stays out of the path.
        assert!(parse_untrusted_uri("https://a.b/-_.!~*'()/:@&=+$,;/").is_ok());
        assert_eq!(
            parse_untrusted_uri("ht+tp-.://a.b/"),
            Err("Unsupported protocol in URI: ht+tp-.://a.b/: ht+tp-.://a.b/".into())
        );
        assert!(parse_untrusted_uri("https://a.b/p[x]").is_err());
        // Chars sit on the stack up to the buffer, then spill to the
        // heap; both sides of the boundary (and an error past it, with
        // its index) behave the same.
        for total in [96, 97, 300] {
            let uri = format!("https://a.b/{}", "a".repeat(total - 12));
            assert_eq!(uri.len(), total);
            assert!(parse_untrusted_uri(&uri).is_ok(), "{uri}");
        }
        let uri = format!("https://a.b/{} x", "a".repeat(200));
        assert_eq!(
            parse_untrusted_uri(&uri),
            Err(format!("Illegal character in path at index 212: {uri}"))
        );
        let uri = format!("https://a.b/{}", "\u{e9}".repeat(200));
        assert!(parse_untrusted_uri(&uri).is_ok());
    }

    #[test]
    fn fused_delimiter_scan_keeps_error_order() {
        // Path/query/opaque validation is fused with its delimiter
        // search: an escape pair still cannot cross `?`/`#`, the
        // first illegal character before the delimiter is the one
        // reported, and an empty opaque part still expects its part.
        assert!(parse_untrusted_uri("https://a.b/%41?x=%42#%43").is_ok());
        assert!(parse_untrusted_uri("https://a.b/\u{e9}?x=\u{e9}#\u{e9}").is_ok());
        assert_eq!(
            parse_untrusted_uri("https://a.b/%2?x"),
            Err("Malformed escape pair at index 12: https://a.b/%2?x".into())
        );
        assert_eq!(
            parse_untrusted_uri("https://a.b/p?%2#x"),
            Err("Malformed escape pair at index 14: https://a.b/p?%2#x".into())
        );
        assert_eq!(
            parse_untrusted_uri("https://a.b/p[x]?y"),
            Err("Illegal character in path at index 13: https://a.b/p[x]?y".into())
        );
        assert_eq!(
            parse_untrusted_uri("https://a.b/p?x y#z"),
            Err("Illegal character in query at index 15: https://a.b/p?x y#z".into())
        );
        assert_eq!(
            parse_untrusted_uri("http:#x"),
            Err("Expected scheme-specific part at index 5: http:#x".into())
        );
        assert_eq!(
            parse_untrusted_uri("http:%zz#x"),
            Err("Malformed escape pair at index 5: http:%zz#x".into())
        );
    }
}
