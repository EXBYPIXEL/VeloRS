pub fn is_arabic_script(ch: char) -> bool {
    matches!(ch, '\u{0600}'..='\u{06ff}')
        || matches!(ch, '\u{0750}'..='\u{077f}')
        || matches!(ch, '\u{08a0}'..='\u{08ff}')
        || matches!(ch, '\u{fb50}'..='\u{fdff}')
        || matches!(ch, '\u{fe70}'..='\u{feff}')
}

pub fn is_arabic_letter(ch: char) -> bool {
    matches!(ch, '\u{0621}'..='\u{063a}')
        || matches!(ch, '\u{0641}'..='\u{064a}')
        || matches!(ch, '\u{066e}'..='\u{06d3}')
}

pub fn is_arabic_indic_digit(ch: char) -> bool {
    matches!(ch, '\u{0660}'..='\u{0669}')
}

pub fn is_tatweel(ch: char) -> bool {
    ch == '\u{0640}'
}

pub fn is_diacritic(ch: char) -> bool {
    matches!(ch, '\u{064b}'..='\u{0652}')
        || ch == '\u{0670}'
        || matches!(ch, '\u{06d6}'..='\u{06ed}')
}
