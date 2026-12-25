pub fn is_persian_digit(ch: char) -> bool {
    matches!(ch, '\u{06f0}'..='\u{06f9}')
}

pub fn digit_value(ch: char) -> Option<u32> {
    if is_persian_digit(ch) {
        return Some(ch as u32 - '\u{06f0}' as u32);
    }
    if crate::languages::ar::letters::is_arabic_indic_digit(ch) {
        return Some(ch as u32 - '\u{0660}' as u32);
    }
    ch.to_digit(10)
}

pub fn to_persian_digits(text: &str) -> String {
    text.chars()
        .map(|ch| match digit_value(ch) {
            Some(v) if v < 10 => char::from_u32('\u{06f0}' as u32 + v).unwrap_or(ch),
            _ => ch,
        })
        .collect()
}
