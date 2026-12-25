pub const SECTION: char = '\u{00a7}';

pub fn leading_color_len(chars: &[char]) -> usize {
    let mut i = 0;
    while i + 1 < chars.len() && chars[i] == SECTION {
        i += 2;
    }
    i
}

pub fn split_color_prefix(text: &str) -> (String, String) {
    let chars: Vec<char> = text.chars().collect();
    let k = leading_color_len(&chars);
    (
        chars[..k].iter().collect(),
        chars[k..].iter().collect(),
    )
}
