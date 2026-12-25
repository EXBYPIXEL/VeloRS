pub fn is_latin_alnum(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

pub fn has_latin(text: &str) -> bool {
    text.chars().any(is_latin_alnum)
}
