pub const PERSIAN_LETTERS: [char; 6] = [
    '\u{067e}',
    '\u{0686}',
    '\u{0698}',
    '\u{06a9}',
    '\u{06af}',
    '\u{06cc}',
];

pub fn is_persian_letter(ch: char) -> bool {
    PERSIAN_LETTERS.contains(&ch)
}

pub fn is_zwnj(ch: char) -> bool {
    ch == '\u{200c}'
}

pub fn is_persian_char(ch: char) -> bool {
    is_persian_letter(ch) || is_zwnj(ch) || crate::languages::fa::digits::is_persian_digit(ch)
}
