pub mod ar;
pub mod config;
pub mod en;
pub mod fa;
pub mod shared;

#[cfg(test)]
mod tests;

pub use config::{detect, Language};

pub const SIGN_LINE_WIDTH: usize = 14;
pub const SIGN_LINE_COUNT: usize = 4;

pub fn process_chat(message: &str) -> String {
    match detect(message) {
        Language::En => en::process(message),
        Language::Ar => ar::process(message),
        Language::Fa => fa::process(message),
    }
}

pub fn process_sign_line(line: &str) -> String {
    process_chat(line)
}

pub fn process_sign_text(lines: &[String; SIGN_LINE_COUNT]) -> [String; SIGN_LINE_COUNT] {
    let mut wrapped: Vec<String> = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= SIGN_LINE_WIDTH {
            wrapped.push(line.clone());
        } else {
            for chunk in chars.chunks(SIGN_LINE_WIDTH) {
                wrapped.push(chunk.iter().collect());
            }
        }
    }
    wrapped.truncate(SIGN_LINE_COUNT);
    let mut out = [
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    ];
    for (slot, line) in out.iter_mut().zip(wrapped.iter()) {
        *slot = process_chat(line);
    }
    out
}
