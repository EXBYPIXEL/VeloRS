#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    En,
    Ar,
    Fa,
}

pub fn detect(text: &str) -> Language {
    let mut arabic = false;
    for ch in text.chars() {
        if crate::languages::fa::letters::is_persian_char(ch) {
            return Language::Fa;
        }
        if crate::languages::ar::letters::is_arabic_script(ch) {
            arabic = true;
        }
    }
    if arabic {
        Language::Ar
    } else {
        Language::En
    }
}
