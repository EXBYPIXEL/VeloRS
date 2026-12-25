pub mod latin;
pub mod messages;

pub use latin::{has_latin, is_latin_alnum};

pub fn process(text: &str) -> String {
    text.to_string()
}
