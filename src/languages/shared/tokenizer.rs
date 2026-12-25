use crate::languages::shared::color;

const OPENERS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

fn closer_for(ch: char) -> Option<char> {
    for (opener, closer) in OPENERS {
        if ch == opener {
            return Some(closer);
        }
    }
    None
}

fn is_bracket_char(ch: char) -> bool {
    matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>')
}

pub fn tokenize(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n {
        let start = i;
        while chars[i] == color::SECTION && i + 1 < n {
            i += 2;
        }
        if i >= n {
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        let ch = chars[i];
        if let Some(closer) = closer_for(ch) {
            let mut j = i + 1;
            while j < n && chars[j] != closer {
                j += 1;
            }
            if j < n {
                tokens.push(chars[start..=j].iter().collect());
                i = j + 1;
                continue;
            }
        }
        if ch.is_whitespace() {
            while i < n && chars[i].is_whitespace() {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
            continue;
        }
        while i < n && !chars[i].is_whitespace() && !is_bracket_char(chars[i]) {
            i += 1;
        }
        if i == start {
            i += 1;
        }
        tokens.push(chars[start..i].iter().collect());
    }
    tokens
}
