use crate::languages::shared::glyphs;

pub fn is_nonconnector(ch: char) -> bool {
    matches!(
        ch,
        '\u{0627}'
            | '\u{0622}'
            | '\u{0623}'
            | '\u{0625}'
            | '\u{0624}'
            | '\u{062f}'
            | '\u{0630}'
            | '\u{0631}'
            | '\u{0632}'
            | '\u{0698}'
            | '\u{0648}'
            | '\u{0629}'
            | '\u{0649}'
    )
}

pub fn is_alef(ch: char) -> bool {
    matches!(ch, '\u{0627}' | '\u{0623}' | '\u{0625}' | '\u{0622}')
}

pub fn connects_before(prev: Option<char>) -> bool {
    match prev {
        Some(p) => glyphs::forms(p).is_some() && !is_nonconnector(p),
        None => false,
    }
}

pub fn connects_after(curr: char, next: Option<char>) -> bool {
    !is_nonconnector(curr)
        && matches!(next, Some(n) if glyphs::forms(n).is_some())
}

pub fn select_form(before: bool, after: bool) -> usize {
    if before {
        if after {
            2
        } else {
            3
        }
    } else if after {
        1
    } else {
        0
    }
}
