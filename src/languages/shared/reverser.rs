use crate::languages::ar::letters::is_arabic_script;
use crate::languages::en::latin::has_latin;
use crate::languages::shared::color;
use crate::languages::shared::tokenizer;

const SYMBOL_SET: [char; 4] = ['>', '<', '[', ']'];

pub fn is_chat_punctuation(ch: char) -> bool {
    matches!(ch, '!'..='/' | ':'..='@' | '['..='`' | '{'..='~')
        || matches!(
            ch,
            '\u{00ab}'
                | '\u{00bb}'
                | '\u{060c}'
                | '\u{061b}'
                | '\u{061f}'
                | '\u{2013}'
                | '\u{2014}'
                | '\u{2018}'
                | '\u{2019}'
                | '\u{201c}'
                | '\u{201d}'
                | '\u{2022}'
                | '\u{2026}'
        )
}

fn has_arabic(text: &str) -> bool {
    text.chars().any(is_arabic_script)
}

fn is_symbol_core(core: &str) -> bool {
    !core.is_empty() && core.chars().all(|c| SYMBOL_SET.contains(&c))
}

fn is_pure_number(core: &str) -> bool {
    !core.is_empty() && core.chars().all(|c| c.is_numeric())
}

fn move_trailing_punctuation(core: &str) -> String {
    let chars: Vec<char> = core.chars().collect();
    let mut k = chars.len();
    while k > 0 && is_chat_punctuation(chars[k - 1]) {
        k -= 1;
    }
    let mut out: String = chars[k..].iter().collect();
    out.extend(chars[..k].iter());
    out
}

fn split_leading_symbols(text: &str) -> (String, String) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() && SYMBOL_SET.contains(&chars[i]) {
        i += 1;
    }
    if i == 0 {
        return (String::new(), text.to_string());
    }
    let mut j = i;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    (chars[..j].iter().collect(), chars[j..].iter().collect())
}

fn bracket_parts(raw: &str, core: &str) -> Option<(char, char, String)> {
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i + 1 < chars.len() && chars[i] == color::SECTION {
        i += 2;
    }
    if i >= chars.len() {
        return None;
    }
    let opener = chars[i];
    let closer = match opener {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => return None,
    };
    let core_chars: Vec<char> = core.chars().collect();
    if core_chars.len() < 2
        || core_chars[0] != opener
        || core_chars[core_chars.len() - 1] != closer
    {
        return None;
    }
    Some((
        opener,
        closer,
        core_chars[1..core_chars.len() - 1].iter().collect(),
    ))
}

fn is_whitespace_token(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|c| c.is_whitespace())
}

fn is_full_bracket_group(token: &str) -> bool {
    let chars: Vec<char> = token.chars().collect();
    chars.len() >= 2
        && matches!(chars[0], '(' | '[' | '{' | '<')
        && matches!(chars[chars.len() - 1], ')' | ']' | '}' | '>')
}

fn merge_latin_runs(tokens: Vec<String>) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    let n = tokens.len();
    let mut i = 0;
    while i < n {
        let token = &tokens[i];
        if is_whitespace_token(token) || is_full_bracket_group(token) {
            merged.push(token.clone());
            i += 1;
            continue;
        }
        let (_, core) = color::split_color_prefix(token);
        if has_latin(&core) {
            let mut buf = token.clone();
            let mut j = i + 1;
            while j + 1 < n {
                if !is_whitespace_token(&tokens[j]) {
                    break;
                }
                let (_, next_core) = color::split_color_prefix(&tokens[j + 1]);
                if !has_latin(&next_core) {
                    break;
                }
                buf.push_str(&tokens[j]);
                buf.push_str(&tokens[j + 1]);
                j += 2;
            }
            merged.push(buf);
            i = j;
            continue;
        }
        merged.push(token.clone());
        i += 1;
    }
    merged
}

struct TokenObj {
    raw: String,
    core: String,
    applied: String,
}

pub fn reverse(text: &str) -> String {
    let (leading_color, rest) = color::split_color_prefix(text);
    let (leading_symbol, rest) = split_leading_symbols(&rest);
    if !has_arabic(&rest) {
        return format!("{}{}{}", leading_color, leading_symbol, rest);
    }
    let merged = merge_latin_runs(tokenizer::tokenize(&rest));
    let mut last_prefix = leading_color.clone();
    let mut objs: Vec<TokenObj> = Vec::with_capacity(merged.len());
    for token in &merged {
        if is_whitespace_token(token) {
            objs.push(TokenObj {
                raw: token.clone(),
                core: token.clone(),
                applied: String::new(),
            });
            continue;
        }
        let (prefix, core) = color::split_color_prefix(token);
        let applied = if !prefix.is_empty() {
            last_prefix = prefix.clone();
            prefix
        } else {
            last_prefix.clone()
        };
        objs.push(TokenObj {
            raw: token.clone(),
            core,
            applied,
        });
    }
    objs.reverse();
    let mut out = String::new();
    for obj in &objs {
        if is_whitespace_token(&obj.raw) {
            out.push_str(&obj.raw);
            continue;
        }
        if let Some((opener, closer, inner)) = bracket_parts(&obj.raw, &obj.core) {
            out.push_str(&obj.applied);
            out.push(opener);
            out.push_str(&reverse(&inner));
            out.push(closer);
            continue;
        }
        if is_symbol_core(&obj.core) {
            out.push_str(&obj.applied);
            out.push_str(&obj.core);
            continue;
        }
        if !has_arabic(&obj.core) && has_latin(&obj.core) {
            out.push_str(&obj.applied);
            out.push_str(&move_trailing_punctuation(&obj.core));
            continue;
        }
        if has_arabic(&obj.core) && !is_pure_number(&obj.core) {
            out.push_str(&obj.applied);
            for ch in obj.core.chars().rev() {
                out.push(ch);
            }
            continue;
        }
        out.push_str(&obj.applied);
        out.push_str(&obj.core);
    }
    format!("{}{}", leading_symbol, out)
}
