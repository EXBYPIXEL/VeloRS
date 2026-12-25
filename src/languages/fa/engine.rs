use crate::languages::fa::digits;
use crate::languages::shared::reshaper;
use crate::languages::shared::reverser;

pub fn process(text: &str) -> String {
    reverser::reverse(&reshaper::reshape(text))
}

pub fn process_digits(text: &str) -> String {
    process(&digits::to_persian_digits(text))
}
