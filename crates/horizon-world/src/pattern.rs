//! A small regular-expression subset for `pack.mcmeta` filter blocks (Java
//! `Pattern.asPredicate()` semantics: an unanchored search). Supports
//! literals, `.`, classes `[a-z_]`/`[^..]`, escapes, `* + ?` and counted
//! `{n}`/`{n,}`/`{n,m}` quantifiers, `^`/`$` and top-level alternation
//! with `|`. Groups, backreferences, lookaround, possessive quantifiers and
//! other unsupported Java constructs fail to compile (`None`) rather than
//! silently matching as literals; `pack_filter` then loads that pack
//! unfiltered, exactly as it does for a pattern Java itself rejects.
//!
//! Bedrock harmonization: this is the Java data-pack `pack.mcmeta` filter
//! surface, not a Bedrock behavior-pack format. The sole caller is
//! `pack_filter::PackFilter`; no production loader currently feeds it a
//! non-empty filter list (loot/worldgen callers pass `&[]` / only tests call
//! `hide_lower`), so wiring a real pack loader remains integrator work and
//! this module must not be counted fully live until then.
//! `horizon-client-core` re-exports this module, but nothing calls
//! `Pattern` through that path. A pattern with over 1024 atoms in one
//! alternative, or a class nested over 32 deep, also fails to compile:
//! the matcher and the class parser recurse per atom/nesting level, so an
//! unbounded `pack.mcmeta` pattern could overflow the stack instead of
//! loading unfiltered like any other unsupported pattern.

#[derive(Clone, Debug)]
enum Atom {
    Any,
    Lit(char),
    Class(Vec<(char, char)>, bool),
    Start,
    End,
    AbsoluteEnd,
}
#[derive(Clone, Debug)]
struct Item {
    atom: Atom,
    min: usize,
    max: usize,
}
#[derive(Clone, Debug)]
pub struct Pattern(Vec<Vec<Item>>);

/// Recursion bounds for `run` (one frame per atom) and `parse_class`
/// (one frame per nested class); see the module header.
const MAX_ITEMS_PER_ALTERNATIVE: usize = 1024;
const MAX_CLASS_NESTING: usize = 32;

fn predefined(c: char) -> Option<Vec<(char, char)>> {
    Some(match c {
        'd' => vec![('0', '9')],
        'w' => vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')],
        's' => vec![('\t', '\r'), (' ', ' ')],
        // Java `\h` / `\v`: horizontal / vertical whitespace.
        'h' => vec![
            (' ', ' '),
            ('\t', '\t'),
            ('\u{a0}', '\u{a0}'),
            ('\u{1680}', '\u{1680}'),
            ('\u{180e}', '\u{180e}'),
            ('\u{2000}', '\u{200a}'),
            ('\u{202f}', '\u{202f}'),
            ('\u{205f}', '\u{205f}'),
            ('\u{3000}', '\u{3000}'),
        ],
        'v' => vec![
            ('\n', '\n'),
            ('\u{b}', '\r'),
            ('\u{85}', '\u{85}'),
            ('\u{2028}', '\u{2029}'),
        ],
        _ => return None,
    })
}
fn escaped_char(c: char, in_class: bool) -> Option<char> {
    Some(match c {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'f' => '\u{c}',
        'a' => '\u{7}',
        'e' => '\u{1b}',
        // Inside a class `\b` is backspace; outside it is the word
        // boundary, which this subset rejects rather than fakes.
        'b' if in_class => '\u{8}',
        // Java reserves a backslash before any alphabetic char that is
        // not a known construct (non-ASCII letters included), and a
        // digit would be a backreference; only punctuation/symbols may
        // be quoted literally.
        c if !c.is_alphanumeric() => c,
        _ => return None,
    })
}
/// The char of an escape whose letter is at `chars[*i]`, leaving `*i` on
/// its last char: `\xhh`, `\x{h...h}`, `\uhhhh`, octal `\0n`/`\0nn`/
/// `\0mnn`, control `\cX`, or a simple escaped char.
fn escape_char(chars: &[char], i: &mut usize, in_class: bool) -> Option<char> {
    match chars[*i] {
        'x' if chars.get(*i + 1) == Some(&'{') => {
            *i += 1;
            let mut value = 0u32;
            let mut digits = 0;
            while let Some(d) = chars.get(*i + 1).and_then(|c| c.to_digit(16)) {
                value = value.checked_mul(16)?.checked_add(d)?;
                digits += 1;
                *i += 1;
            }
            if digits == 0 || chars.get(*i + 1) != Some(&'}') {
                return None;
            }
            *i += 1;
            char::from_u32(value)
        }
        'x' => char::from_u32(hex_value(chars, i, 2)?),
        'u' => unicode_escape(chars, i),
        '0' => {
            let octal = |j: usize| chars.get(j).and_then(|c| c.to_digit(8));
            let (value, last) = match (octal(*i + 1), octal(*i + 2), octal(*i + 3)) {
                // `\0mnn` only when m <= 3, else `\0nn` plus a literal.
                (Some(m @ 0..=3), Some(n), Some(o)) => (m * 64 + n * 8 + o, *i + 3),
                (Some(m), Some(n), _) => (m * 8 + n, *i + 2),
                (Some(m), _, _) => (m, *i + 1),
                // Java has no bare `\0`: at least one octal digit must
                // follow, so `\0` / `\08` fail to compile.
                _ => return None,
            };
            *i = last;
            char::from_u32(value)
        }
        'c' => {
            *i += 1;
            let c = *chars.get(*i)?;
            // Java XORs the following char with 0x40 as-is, without
            // uppercasing it first: `\cA` is U+0001 but `\ca` is `!`.
            char::from_u32(u32::from(c) ^ 0x40)
        }
        c => escaped_char(c, in_class),
    }
}
/// Complement of a predefined class's ranges over all chars, so a
/// complement element inside a class (`[\D]`, `[1\W]`) unions exactly
/// the chars Java matches there. Endpoints landing in the surrogate
/// block (which no `char` holds) are pulled to its edge; a gap spanning
/// the whole block stays one range, matching the chars on both sides.
/// Sort a class's ranges and merge overlapping/adjacent ones, so
/// `one` can binary-search them instead of scanning every range for
/// every character (a nested/complement-heavy class can carry
/// hundreds). `Pattern::new` runs this on every class atom, which is
/// the invariant `one` relies on; the matched set is unchanged.
fn normalize_ranges(ranges: &mut Vec<(char, char)>) {
    if ranges.len() < 2 {
        return;
    }
    ranges.sort_unstable();
    let mut merged: Vec<(char, char)> = Vec::with_capacity(ranges.len());
    for (lo, hi) in ranges.drain(..) {
        match merged.last_mut() {
            Some((_, prev_hi)) if lo as u32 <= *prev_hi as u32 + 1 => {
                if hi > *prev_hi {
                    *prev_hi = hi;
                }
            }
            _ => merged.push((lo, hi)),
        }
    }
    *ranges = merged;
}
fn complement_ranges(ranges: &[(char, char)]) -> Vec<(char, char)> {
    let mut sorted: Vec<(u32, u32)> =
        ranges.iter().map(|(lo, hi)| (*lo as u32, *hi as u32)).collect();
    sorted.sort_unstable();
    let mut out = Vec::new();
    let mut push_gap = |mut lo: u32, mut hi: u32| {
        if (0xD800..=0xDFFF).contains(&lo) {
            lo = 0xE000;
        }
        if (0xD800..=0xDFFF).contains(&hi) {
            hi = 0xD7FF;
        }
        if lo <= hi {
            out.push((char::from_u32(lo).unwrap(), char::from_u32(hi).unwrap()));
        }
    };
    let mut next = 0u32;
    for (lo, hi) in sorted {
        if lo > next {
            push_gap(next, lo - 1);
        }
        next = next.max(hi + 1);
    }
    if next <= 0x10_FFFF {
        push_gap(next, 0x10_FFFF);
    }
    out
}
/// One `[...]` class starting at `chars[*i]`, leaving `*i` on its `]`.
/// Positive nested classes union (`[a-z[A-Z]]`, as Java); a negated
/// nested class or `&&` intersection is rejected, never misread.
fn parse_class(chars: &[char], i: &mut usize, depth: usize) -> Option<Atom> {
    if depth > MAX_CLASS_NESTING {
        return None;
    }
    *i += 1;
    let negate = chars.get(*i) == Some(&'^');
    if negate {
        *i += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    loop {
        let c = *chars.get(*i)?;
        if c == '&' && chars.get(*i + 1) == Some(&'&') {
            return None;
        }
        if c == ']' && !first {
            return Some(Atom::Class(ranges, negate));
        }
        first = false;
        if c == '[' {
            let Atom::Class(inner, inner_negate) = parse_class(chars, i, depth + 1)? else {
                return None;
            };
            if inner_negate {
                return None;
            }
            ranges.extend(inner);
            *i += 1;
            // A class is not a range endpoint (`[[a]-z]` is illegal Java).
            if chars.get(*i) == Some(&'-')
                && chars.get(*i + 1).is_some_and(|e| *e != ']')
            {
                return None;
            }
            continue;
        }
        // One class element: a predefined class (`[\d\s]`, complement
        // `[\D]` included) or a single (possibly escaped) char.
        let lo = if c == '\\' {
            *i += 1;
            match *chars.get(*i)? {
                e @ ('d' | 'w' | 's' | 'h' | 'v' | 'D' | 'W' | 'S' | 'H' | 'V') => {
                    let base = predefined(e.to_ascii_lowercase())?;
                    if e.is_ascii_uppercase() {
                        ranges.extend(complement_ranges(&base));
                    } else {
                        ranges.extend(base);
                    }
                    *i += 1;
                    if chars.get(*i) == Some(&'-')
                        && chars.get(*i + 1).is_some_and(|e| *e != ']')
                    {
                        // `[\d-z]`: Java rejects a class as a range end.
                        return None;
                    }
                    continue;
                }
                _ => escape_char(chars, i, true)?,
            }
        } else {
            c
        };
        if chars.get(*i + 1) == Some(&'-')
            && chars.get(*i + 2).is_some_and(|e| *e != ']')
        {
            *i += 2;
            // A nested class is not a range endpoint either
            // (`[+-[a]]` must not silently become the range `+`..`[`);
            // an escaped `\[` remains a literal endpoint.
            if chars[*i] == '[' {
                return None;
            }
            let hi = if chars[*i] == '\\' {
                *i += 1;
                escape_char(chars, i, true)?
            } else {
                chars[*i]
            };
            if lo > hi {
                return None;
            }
            ranges.push((lo, hi));
            *i += 1;
        } else {
            ranges.push((lo, lo));
            *i += 1;
        }
    }
}
fn hex_value(chars: &[char], i: &mut usize, digits: usize) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..digits {
        *i += 1;
        value = value * 16 + chars.get(*i)?.to_digit(16)?;
    }
    Some(value)
}
/// A `\uhhhh` escape, leaving `*i` on its last hex digit. Java also
/// spells a supplementary character as two consecutive escapes of its
/// surrogate pair (`\uD840\uDD1F` for U+2011F, the documented equivalent
/// of `\x{2011F}`), so a high surrogate immediately followed by a
/// `\uDC00`-`\uDFFF` escape combines into that one character. A lone
/// surrogate stays `None`: it cannot occur in a Rust `&str` text, so the
/// pattern fails to compile like any other unsupported construct.
fn unicode_escape(chars: &[char], i: &mut usize) -> Option<char> {
    let value = hex_value(chars, i, 4)?;
    if !(0xD800..0xDC00).contains(&value) {
        return char::from_u32(value);
    }
    if chars.get(*i + 1) != Some(&'\\') || chars.get(*i + 2) != Some(&'u') {
        return None;
    }
    let mut low = 0u32;
    for k in 3..=6 {
        low = low * 16 + chars.get(*i + k)?.to_digit(16)?;
    }
    if !(0xDC00..0xE000).contains(&low) {
        return None;
    }
    *i += 6;
    char::from_u32(0x10000 + ((value - 0xD800) << 10) + (low - 0xDC00))
}

impl Pattern {
    pub fn new(src: &str) -> Option<Pattern> {
        let mut alternatives = vec![Vec::new()];
        let chars: Vec<char> = src.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            // `\Q...\E` literal quoting: every char is a literal; a
            // quantifier after `\E` binds to the last quoted char.
            if chars[i] == '\\' && chars.get(i + 1) == Some(&'Q') {
                i += 2;
                let mut quoted = Vec::new();
                while i < chars.len()
                    && !(chars[i] == '\\' && chars.get(i + 1) == Some(&'E'))
                {
                    quoted.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 2;
                }
                let Some((last, head)) = quoted.split_last() else {
                    continue;
                };
                for c in head {
                    alternatives.last_mut()?.push(Item {
                        atom: Atom::Lit(*c),
                        min: 1,
                        max: 1,
                    });
                }
                let (min, max) = quantifier(&chars, &mut i)?;
                alternatives.last_mut()?.push(Item {
                    atom: Atom::Lit(*last),
                    min,
                    max,
                });
                continue;
            }
            let atom = match chars[i] {
                '|' => {
                    alternatives.push(Vec::new());
                    i += 1;
                    continue;
                }
                '.' => Atom::Any,
                '^' => Atom::Start,
                '$' => Atom::End,
                // Dangling quantifiers are a Java compile error, not literals.
                '*' | '+' | '?' => return None,
                '\\' => {
                    i += 1;
                    match *chars.get(i)? {
                        'A' => Atom::Start,
                        'z' => Atom::AbsoluteEnd,
                        'Z' => Atom::End,
                        c @ ('d' | 'w' | 's' | 'h' | 'v') => {
                            Atom::Class(predefined(c)?, false)
                        }
                        c @ ('D' | 'W' | 'S' | 'H' | 'V') => {
                            Atom::Class(predefined(c.to_ascii_lowercase())?, true)
                        }
                        _ => Atom::Lit(escape_char(&chars, &mut i, false)?),
                    }
                }
                '[' => parse_class(&chars, &mut i, 0)?,
                // An unmatched `}` is a literal in Java (only `{` is
                // illegal repetition), so it falls through to `Lit`.
                '(' | ')' | '{' => return None,
                c => Atom::Lit(c),
            };
            i += 1;
            let (min, max) = quantifier(&chars, &mut i)?;
            alternatives.last_mut()?.push(Item { atom, min, max });
        }
        if alternatives
            .iter()
            .any(|alt| alt.len() > MAX_ITEMS_PER_ALTERNATIVE)
        {
            return None;
        }
        for item in alternatives.iter_mut().flatten() {
            if let Atom::Class(ranges, _) = &mut item.atom {
                normalize_ranges(ranges);
            }
        }
        Some(Pattern(alternatives))
    }
    pub fn is_match(&self, text: &str) -> bool {
        let text: Vec<char> = text.chars().collect();
        self.0.iter().any(|alt| {
            // Memoized failures keep `.*.*.*b`-style patterns polynomial
            // instead of exponential on long pack paths.
            let mut failed = std::collections::HashSet::new();
            // A mandatory `^`/`\A` anywhere in the alternative can only
            // hold at position 0, and everything before it consumes at
            // least zero chars, so no start past 0 can ever match; skip
            // those starts (and their memo entries) entirely. An optional
            // anchor (`^?`, `\A{0}`) restricts nothing.
            let last_start = if alt
                .iter()
                .any(|item| matches!(item.atom, Atom::Start) && item.min >= 1)
            {
                0
            } else {
                text.len()
            };
            (0..=last_start).any(|start| run(alt, 0, &text, start, &mut failed))
        })
    }
}

/// The quantifier at `chars[*i]` (already past the atom), if any. A lazy
/// suffix (`*?`, `+?`, `??`, `{n,m}?`) matches the same language under a
/// find predicate, so it is accepted and ignored; a possessive suffix
/// (`*+` etc.) changes the language and is rejected.
fn quantifier(chars: &[char], i: &mut usize) -> Option<(usize, usize)> {
    let (min, max) = match chars.get(*i) {
        Some('*') => (0, usize::MAX),
        Some('+') => (1, usize::MAX),
        Some('?') => (0, 1),
        Some('{') => {
            let mut j = *i + 1;
            let mut lo = String::new();
            while chars.get(j).is_some_and(|c| c.is_ascii_digit()) {
                lo.push(chars[j]);
                j += 1;
            }
            if lo.is_empty() {
                return None;
            }
            let min: usize = lo.parse().ok()?;
            let max = match chars.get(j) {
                Some('}') => min,
                Some(',') => {
                    j += 1;
                    let mut hi = String::new();
                    while chars.get(j).is_some_and(|c| c.is_ascii_digit()) {
                        hi.push(chars[j]);
                        j += 1;
                    }
                    if hi.is_empty() {
                        usize::MAX
                    } else {
                        hi.parse().ok()?
                    }
                }
                _ => return None,
            };
            if chars.get(j) != Some(&'}') || min > max {
                return None;
            }
            *i = j;
            (min, max)
        }
        _ => return Some((1, 1)),
    };
    *i += 1;
    match chars.get(*i) {
        Some('?') => *i += 1,
        Some('+') => return None,
        _ => {}
    }
    Some((min, max))
}
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
fn one(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Any => !is_line_terminator(c),
        Atom::Lit(l) => *l == c,
        // Ranges are sorted and merged by `normalize_ranges` in
        // `Pattern::new`, so the only range that can hold `c` is the
        // last one starting at or before it.
        Atom::Class(r, negate) => {
            let idx = r.partition_point(|(lo, _)| *lo <= c);
            (idx > 0 && c <= r[idx - 1].1) != *negate
        }
        Atom::Start | Atom::End | Atom::AbsoluteEnd => false,
    }
}
fn run(
    items: &[Item],
    idx: usize,
    text: &[char],
    at: usize,
    failed: &mut std::collections::HashSet<(usize, usize)>,
) -> bool {
    if failed.contains(&(idx, at)) {
        return false;
    }
    let matched = run_inner(items, idx, text, at, failed);
    if !matched {
        failed.insert((idx, at));
    }
    matched
}
fn run_inner(
    items: &[Item],
    idx: usize,
    text: &[char],
    at: usize,
    failed: &mut std::collections::HashSet<(usize, usize)>,
) -> bool {
    let Some(item) = items.get(idx) else {
        return true;
    };
    // A quantified anchor (`^?`, `$*`, `\\A{0}`) is legal Java: zero
    // repetitions skip it, and repeating a zero-width assertion is
    // idempotent, so only `min == 0` vs `min >= 1` matters.
    let anchor = match item.atom {
        Atom::Start => Some(at == 0),
        // Java `$`/`\Z`: at the end, or before a final line terminator.
        // A final `\r\n` is one terminator, so there is no match between
        // its `\r` and `\n`.
        Atom::End => Some(
            at == text.len()
                || (at + 2 == text.len() && text[at] == '\r' && text[at + 1] == '\n')
                || (at + 1 == text.len()
                    && is_line_terminator(text[at])
                    && !(text[at] == '\n' && at > 0 && text[at - 1] == '\r')),
        ),
        Atom::AbsoluteEnd => Some(at == text.len()),
        _ => None,
    };
    if let Some(ok) = anchor {
        return (item.min == 0 || ok) && run(items, idx + 1, text, at, failed);
    }
    let mut count = 0;
    while count < item.max && at + count < text.len() && one(&item.atom, text[at + count]) {
        count += 1;
    }
    (item.min..=count).rev().any(|n| run(items, idx + 1, text, at + n, failed))
}

#[cfg(test)]
mod tests {
    use super::Pattern;
    fn m(p: &str, t: &str) -> bool {
        Pattern::new(p).unwrap().is_match(t)
    }
    #[test]
    fn java_find_semantics() {
        assert!(m("stone", "minecraft/stone_bricks"));
        assert!(!m("^stone$", "stone_bricks"));
        assert!(m("^textures/.*\\.png$", "textures/block/a.png"));
        assert!(!m("^textures/.*\\.png$", "textures/block/a_png"));
        assert!(m("[a-c]+z", "xxabcz"));
        assert!(!m("^[^a]+$", "bab"));
        assert!(m("dirt|grass", "grass_block"));
        assert!(m(".*", ""));
        assert!(Pattern::new("(a)").is_none());
        // Java: an unmatched `}` is a literal (and quantifiable), while
        // a bare `{` is illegal repetition.
        assert!(m("^a}$", "a}"));
        assert!(!m("^a}$", "a"));
        assert!(m("^}{2}$", "}}"));
        assert!(Pattern::new("{").is_none());
    }
    #[test]
    fn counted_lazy_and_predefined_classes() {
        assert!(m("^a{2,3}$", "aa"));
        assert!(!m("^a{2,3}$", "aaaa"));
        assert!(m("^a{2,}$", "aaaa"));
        assert!(m("^a{2}$", "aa"));
        assert!(m("^a*?b$", "aab"));
        assert!(Pattern::new("^a*+b$").is_none());
        assert!(Pattern::new("^a{3,2}$").is_none());
        assert!(Pattern::new("*a").is_none());
        assert!(m(r"^\s\S\d\D\w\W$", " x1a_!"));
        assert!(m(r"^[\d\s]+$", "1 2"));
        assert!(m(r"^[\--0]+$", "-.0"));
        assert!(Pattern::new("[z-a]").is_none());
        assert!(Pattern::new(r"\bfoo").is_none());
    }
    #[test]
    fn anchors_dot_and_quoting_follow_java() {
        assert!(m("a$", "a\n"));
        assert!(!m(r"a\z", "a\n"));
        assert!(m(r"\Aabc\Z", "abc\r\n"));
        // A final CRLF is a single line terminator: `$`/`\Z` match before
        // the `\r`, never between `\r` and `\n`.
        assert!(m("$\r\n", "\r\n"));
        assert!(!m(r"\r$\n", "\r\n"));
        assert!(!m(r"\r\Z\n", "\r\n"));
        assert!(m("a$\n", "a\n"));
        assert!(!m("^.$", "\r"));
        assert!(m(r"^\Qa.b\E$", "a.b"));
        assert!(!m(r"^\Qa.b\E$", "axb"));
        assert!(m(r"^\x41\u0042$", "AB"));
        assert!(!m("^.*.*.*b$", &"a".repeat(200)));
    }
    #[test]
    fn quantified_anchors_and_java_escapes() {
        assert!(m("^?b", "ab"));
        assert!(m("a$?b", "ab"));
        assert!(!m("a$+b", "ab"));
        assert!(m(r"\A{0}b", "ab"));
        assert!(m(r"^\0101\x{42}\cC$", "AB\u{3}"));
        // Java `\cX` is case-sensitive (a plain XOR with 0x40), so
        // `\ca` is `!`, not the U+0001 that `\cA` gives.
        assert!(m(r"^\cA$", "\u{1}"));
        assert!(m(r"^\ca$", "!"));
        assert!(!m(r"^\ca$", "\u{1}"));
        assert!(m(r"^[\ca]$", "!"));
        assert!(m(r"^\c[$", "\u{1b}"));
        assert!(m(r"^\0777$", "?7"));
        assert!(m(r"^[\b]$", "\u{8}"));
        assert!(m(r"^\h\v$", " \n"));
        assert!(m(r"^\H\V$", "ab"));
        assert!(Pattern::new(r"\x{}").is_none());
        assert!(Pattern::new(r"\x{110000}").is_none());
        // Java octal escapes need a digit after the `0`; a bare `\0`
        // is a compile error, not a NUL literal.
        assert!(Pattern::new(r"\0").is_none());
        assert!(Pattern::new(r"\08").is_none());
        assert!(Pattern::new(r"[\0]").is_none());
        assert!(m(r"^\00$", "\0"));
        // A backslash before an unknown alphabetic char is reserved in
        // Java, non-ASCII letters included; quoting punctuation or a
        // symbol stays a literal.
        assert!(Pattern::new(r"\é").is_none());
        assert!(Pattern::new(r"[\é]").is_none());
        assert!(m(r"^\_+$", "__"));
    }
    #[test]
    fn unicode_surrogate_pair_escapes_match_supplementary_char() {
        // Java: `\uD840\uDD1F` is the surrogate-pair spelling of
        // U+2011F, equivalent to `\x{2011F}`; it must compile and match
        // that one character, not fail and load the pack unfiltered.
        assert!(m(r"^\uD840\uDD1F$", "\u{2011F}"));
        assert!(!m(r"^\uD840\uDD1F$", "\u{2011E}"));
        assert!(m(r"^\uD840\uDD1F+$", "\u{2011F}\u{2011F}"));
        assert!(m(r"^[\uD840\uDD1F-\uD840\uDD20]$", "\u{20120}"));
        assert!(!m(r"^[\uD840\uDD1F-\uD840\uDD20]$", "\u{20121}"));
        // A lone surrogate cannot occur in the text, so it still fails.
        assert!(Pattern::new(r"\uD840x").is_none());
        assert!(Pattern::new(r"\uDD1F").is_none());
    }
    #[test]
    fn nested_classes_union_not_misread() {
        assert!(m("^[a-z[A-Z]]+$", "aZ"));
        assert!(!m("^[a-z[A-Z]]+$", "a["));
        assert!(m("^[[a][b]]$", "b"));
        assert!(Pattern::new("[a-z&&[^e]]").is_none());
        assert!(Pattern::new("[[^a]b]").is_none());
        assert!(Pattern::new(r"[\d-z]").is_none());
        // A nested class as the high end of a range is likewise not a
        // range endpoint; it must not silently widen to `+`..`[`.
        assert!(Pattern::new("[+-[a]]").is_none());
        assert!(m(r"^[+-\[]$", "Z"));
        assert!(!m(r"^[+-\[]$", "a"));
        assert!(m(r"^[\d-]+$", "1-"));
        assert!(m("^[]a]+$", "]a"));
    }
    #[test]
    fn complement_predefined_classes_inside_class() {
        // Java: `[\D]` etc. are valid class elements unioning the
        // complement; rejecting them loaded the pack unfiltered.
        assert!(m(r"^[\D]+$", "ab_"));
        assert!(!m(r"^[\D]+$", "a1"));
        assert!(m(r"^[\D]$", "\n"));
        assert!(m(r"^[\D]$", "\u{2011F}"));
        assert!(m(r"^[1\D]$", "1"));
        assert!(m(r"^[1\D]$", "a"));
        assert!(!m(r"^[1\D]$", "2"));
        assert!(m(r"^[\W]+$", "! "));
        assert!(!m(r"^[\W]$", "_"));
        assert!(m(r"^[\S]+$", "ab"));
        assert!(!m(r"^[\S]+$", "a b"));
        assert!(m(r"^[^\D]+$", "12"));
        assert!(!m(r"^[^\D]+$", "1a"));
        assert!(m(r"^[\H]$", "a"));
        assert!(!m(r"^[\H]$", " "));
        assert!(m(r"^[\V]$", "a"));
        assert!(!m(r"^[\V]$", "\n"));
        // A trailing `-` stays a literal; a complement is still not a
        // range endpoint.
        assert!(m(r"^[\D-]+$", "a-"));
        assert!(!m(r"^[\D-]+$", "1"));
        assert!(Pattern::new(r"[\D-z]").is_none());
    }
    #[test]
    fn mandatory_start_anchor_only_matches_at_zero() {
        // The start-0 shortcut in `is_match` must not change results:
        // a mandatory anchor anywhere pins the match to position 0,
        // while an optional one still matches later in the text.
        assert!(m("^b", "ba"));
        assert!(!m("^b", "ab"));
        assert!(!m(r"\Ab", "ab"));
        assert!(!m("a^b", "ab"));
        assert!(m("x?^b", "b"));
        assert!(!m("x?^b", "xb"));
        assert!(m("^?b", "ab"));
        assert!(m(r"\A{0}b", "ab"));
        // The restriction is per alternative, not per pattern.
        assert!(m("z|^a", "za"));
        assert!(m("z|^a", "ab"));
        assert!(!m("z|^a", "ba"));
    }
    #[test]
    fn class_ranges_normalized_for_binary_search() {
        // Unsorted, overlapping and adjacent ranges (and the unsorted
        // `\w` table) must match exactly the same set after
        // `normalize_ranges` sorts/merges them for binary search,
        // negated classes included.
        for c in ['a', 'b', 'c', 'm', 'q', 'x', 'y', 'z'] {
            assert!(m("^[zqma-cx-z]$", &c.to_string()), "{}", c);
            assert!(!m("^[^zqma-cx-z]$", &c.to_string()), "{}", c);
        }
        for c in ['d', 'n', 'w', '0', '_'] {
            assert!(!m("^[zqma-cx-z]$", &c.to_string()), "{}", c);
            assert!(m("^[^zqma-cx-z]$", &c.to_string()), "{}", c);
        }
        assert!(m(r"^\w+$", "Az_09"));
        assert!(!m(r"^\w$", "-"));
        // A wide class still matches its first/last ranges and the
        // gaps between them.
        let mut cls = String::from("^[");
        for k in 0..400u32 {
            cls.push(char::from_u32(0x100 + k * 4).unwrap());
            cls.push('-');
            cls.push(char::from_u32(0x100 + k * 4 + 1).unwrap());
        }
        cls.push_str("]$");
        assert!(m(&cls, "\u{100}"));
        assert!(m(&cls, &char::from_u32(0x100 + 399 * 4 + 1).unwrap().to_string()));
        assert!(!m(&cls, "\u{102}"));
        assert!(!m(&cls, "\u{99}"));
    }
    #[test]
    fn oversized_patterns_fail_to_compile_not_overflow() {
        assert!(Pattern::new(&"a".repeat(1024)).is_some());
        assert!(Pattern::new(&"a".repeat(1025)).is_none());
        // The cap is per alternative, so a long alternation still compiles.
        assert!(Pattern::new(&"a|".repeat(2048)).is_some());
        let deep = format!("{}a{}", "[".repeat(40), "]".repeat(40));
        assert!(Pattern::new(&deep).is_none());
    }
}
